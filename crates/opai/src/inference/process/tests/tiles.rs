//! What a chain reports about each step's tiles, computed or served from the store.

use super::*;
use crate::cache::StoredStep;
use crate::models::{Bias, Denoise, LightAdjustment, Strength};
use crate::pipeline::TileCount;

/// 600x400 at 256/16 is three columns by two rows.
const SIX: (u32, u32) = (600, 400);

/// A Stockholm denoise at full strength.
fn stockholm() -> Operation {
    Denoise::stockholm(FloatPrecision::Fp32, Strength::clamped(1.0))
}

/// A Paris light adjustment, which has no guard.
fn paris() -> Operation {
    LightAdjustment::paris(FloatPrecision::Fp32, Bias::new(0.5).expect("a bias in range"))
}

/// A backend on which every Stockholm tile blows up.
fn diverging() -> Fake {
    Fake { diverges: Some("dn_stockholm"), ..Fake::new() }
}

/// What is stored under the step `chain` ends on, opened as a step, or `None`.
fn stored(cache: &Memo, source: &Picture, chain: &[Operation]) -> Option<StoredStep> {
    settled();
    let key = identity_after(source.identity(), chain, ChannelDepth::Eight);

    RunCache::open_step(cache.get_bytes(&key).expect("the store reads back")?)
}

#[tokio::test]
async fn a_chain_reports_each_steps_tiles_in_apply_order() {
    // Listed light adjustment first, which is not the order the chain runs in: a denoise comes first. The report
    // follows the order the chain ran in, whatever order the caller listed it in.
    let backend = diverging();
    let source = picture(SIX.0, SIX.1);
    let listed = [paris(), stockholm()];
    assert_eq!(&*in_apply_order(&listed), [stockholm(), paris()], "the apply order this test relies on changed");

    let enhanced = cached_enhancement(&backend, None, &source, &listed, OutputDepth::Eight)
        .await
        .expect("a chain over a photograph");

    assert_eq!(enhanced.tiles, vec![Some(TileCount { run: 6, kept: 6 }), None]);
}

#[tokio::test]
async fn an_empty_chain_reports_no_steps() {
    let enhanced = cached_enhancement(&Fake::new(), None, &picture(SIX.0, SIX.1), &[], OutputDepth::Eight)
        .await
        .expect("an empty chain");

    assert!(enhanced.tiles.is_empty(), "{:?}", enhanced.tiles);
}

#[tokio::test]
async fn a_skipped_step_served_from_the_store_reports_what_its_run_reported() {
    // The denoise kept every tile and was stored; the chain extended by an upscale is served the denoise, with its
    // counts, and runs only the upscale.
    let backend = diverging();
    let cache = store();
    let source = picture(SIX.0, SIX.1);

    let first = cached_enhancement(&backend, Some(&cache), &source, &[stockholm()], OutputDepth::Eight)
        .await
        .expect("a denoise over a photograph");
    assert_eq!(first.tiles, vec![Some(TileCount { run: 6, kept: 6 })]);

    let before = backend.log().ran.len();
    let second = cached_enhancement(&backend, Some(&cache), &source, &[stockholm(), kyoto(2.0)], OutputDepth::Eight)
        .await
        .expect("the chain extended by an upscale");

    assert_eq!(second.tiles, vec![Some(TileCount { run: 6, kept: 6 }), None]);
    assert!(
        backend.log().ran[before..].iter().all(|artifact| artifact.starts_with("up_kyoto")),
        "a step other than the upscale ran: {:?}",
        &backend.log().ran[before..]
    );

    // And a chain served entirely from the store reports the same, decoding nothing but its last step.
    let ran = backend.log().ran.len();
    let third = cached_enhancement(&backend, Some(&cache), &source, &[stockholm(), kyoto(2.0)], OutputDepth::Eight)
        .await
        .expect("the same chain again");

    assert_eq!(backend.log().ran.len(), ran, "a stored chain ran a model");
    assert_eq!(third.tiles, second.tiles);
}

#[tokio::test]
async fn an_entry_from_before_steps_kept_their_counts_is_run_again_and_replaced() {
    let backend = diverging();
    let cache = store();
    let source = picture(SIX.0, SIX.1);
    let chain = [stockholm()];

    cached_enhancement(&backend, Some(&cache), &source, &chain, OutputDepth::Eight)
        .await
        .expect("a first run");
    assert!(stored(&cache, &source, &chain).is_some(), "the first run stored no step");

    // What an older build wrote: the bare picture, with no envelope ahead of it.
    let key = identity_after(source.identity(), &chain, ChannelDepth::Eight);
    let mut bare = Vec::new();
    rust_sak::image::encode_writer(&gradient(SIX.0, SIX.1), &mut bare, rust_sak::image::ImageFormat::Png, None)
        .expect("a picture encodes");
    cache.set_bytes(&key, &bare, ENTRY_TTL).expect("the store keeps it");

    let before = backend.log().ran.len();
    let again = cached_enhancement(&backend, Some(&cache), &source, &chain, OutputDepth::Eight)
        .await
        .expect("a second run");

    assert!(backend.log().ran.len() > before, "an entry without counts was served");
    assert_eq!(again.tiles, vec![Some(TileCount { run: 6, kept: 6 })]);

    let replaced = stored(&cache, &source, &chain).expect("the run replaced the old entry");
    assert_eq!(replaced.tiles, Some(TileCount { run: 6, kept: 6 }));
}
