use gpui_kit as gpui;
use gpui_kit::{TestAppContext, VisualTestContext};

use crate::images::backend::SuggestError;
use crate::images::{test_admit, test_record};

/// Lets a notice slide in, and answers whether the Autopilot one is drawn.
fn notice(cx: &mut VisualTestContext) -> bool {
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.debug_bounds("autopilot-failed-notice").is_some()
}

fn answered(answer: Result<opai::Suggestions, SuggestError>, cx: &mut TestAppContext) -> bool {
    let (scripted, cx) = super::test_frame(cx);
    scripted.hold_suggestions();
    test_admit(vec![test_record("/photos/a.jpg", 4000, 3000)], cx);

    scripted.answer_suggest(answer);
    cx.run_until_parked();
    notice(cx)
}

#[gpui::test]
fn a_failed_analysis_raises_its_notice(cx: &mut TestAppContext) {
    assert!(answered(Err(SuggestError::Failed("unreadable".into())), cx));
}

#[gpui::test]
fn a_stopped_analysis_raises_nothing(cx: &mut TestAppContext) {
    assert!(!answered(Err(SuggestError::Stopped), cx));
}
