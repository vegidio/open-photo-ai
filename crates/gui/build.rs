// `rust_i18n::i18n!` embeds `locales/*.yml` at compile time, but Cargo does not track those files, so an edit that
// touches only a catalogue would otherwise leave the old strings in the binary.
fn main() {
    println!("cargo:rerun-if-changed=locales");
}
