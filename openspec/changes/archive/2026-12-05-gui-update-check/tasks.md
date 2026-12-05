## 1. Links

- [x] 1.1 Move `Link` and `open(link, cx)` out of `crates/gui/src/about.rs` into a new `crates/gui/src/links.rs`. Add `Releases` (`https://github.com/vegidio/open-photo-ai/releases`, built from the repository address) and the `OWNER`/`REPO` constants it shares with the check. Rename `Link::ALL` to `Link::ABOUT`. Verify that the About dialog's existing tests still pass, and that a new test pins the `Releases` URL and checks that `ABOUT` excludes `Releases`.

- [x] 1.2 Open links with `open::that` on the background executor, installed at launch by `links::install`, and log a page that won't open with a `warn!` naming its address, since GPUI's `open_url` reports no failure. Make `about.rs`'s `Releases` arms `unreachable!`. Verify with tests that an opener that refuses is logged and that the navbar's button stays shown.

## 2. The check

- [x] 2.1 Add the `github` feature to `gui`'s `rust-sak` dependency (tag 26.12.0, the same as every other manifest). Verify that `cargo tree -p gui -e features -i rust-sak` shows `github`, and that `Cargo.lock` still has a single `rust-sak` entry.
- [x] 2.2 Create `crates/gui/src/update.rs` with the global `UpdateCheck` entity (`Unknown | Outdated | Current`) and the pure `answered(result) -> bool`, which logs a `warn!` naming `vegidio/open-photo-ai` and the error when the check fails. Verify with unit tests, ported from `gui_tauri/src/update.rs`: an answer passes through unchanged, a failure becomes `false` and is logged, and being up to date logs nothing.
- [x] 2.3 Start the check once from `gui`'s launch path. Spawn `is_outdated_release(OWNER, REPO, opai::version())` on the tokio runtime, await it from a GPUI task, and set `UpdateCheck` once. A missing runtime counts as `Current` and is logged. Verify with a test that launch issues at most one check, and by running `just run gui` and confirming the log shows no warning while online.

- [x] 2.4 Split the runtime half of `start` into `ask_on`. Verify on a real tokio runtime, with a stand-in check, that an answer passes through, and that a failed or panicked check is `false` and logged.

## 3. The button

- [x] 3.1 Create `UpdateButton`, a separate view. It uses the default variant, size `sm`, `ml-1` (on the navbar's slot, see 3.2), a repeating opacity pulse (1 → 0.5 → 1, 2s, `cubic-bezier(0.4, 0, 0.6, 1)`), and debug selector `navbar-update`. Pressing it calls `links::open(Link::Releases)`. In `navbar.rs`, draw it after the version only when `UpdateCheck` is `Outdated`, and notify the navbar when the check's state changes. Verify with GPUI tests: the button appears for `Outdated`, and is absent for `Unknown` and `Current`.
- [x] 3.2 Verify that the pulse does not make the cached navbar redraw. Add a GPUI test with `UpdateCheck = Outdated`: after several animation frames, `Navbar::renders` is unchanged. The test first failed with the button inside the navbar, because GPUI marks every ancestor of a redrawn view dirty, so the timer fallback would fail too. Per design D4 the button is now drawn by the shell over an empty, width-matched slot in the navbar. Verify that the render-count test passes and that a test checks the button lies over the slot.
- [x] 3.3 Add `navbar.updateAvailable` to all 14 `crates/gui/locales/*.yml`, worded as each language's `gui_tauri` catalogue words it (catalogues read only). Verify that the locale-completeness test passes.

## 4. Verification

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy -p gui --all-targets -- -D warnings` and `cargo test -p gui`. Verify that all three pass.
- [x] 4.2 Compare side by side with `gui_tauri`, one app at a time, never both running. The workspace version (26.10.0) is older than the latest release (26.11.0), so both apps show the button without any change. Take screenshots of each navbar with the button visible, and compare position, colours, size and pulse. Confirm that pressing it opens the releases page in the browser. Verify by attaching both screenshots to the change.
