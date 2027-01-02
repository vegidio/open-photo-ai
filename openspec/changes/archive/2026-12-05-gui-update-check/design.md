## Context

The behaviour is specified in `openspec/specs/gui-shell/spec.md`, "The navbar offers an update when a newer release
is published". The reference implementation is `crates/gui_tauri/src/update.rs` (the check) and
`crates/gui_tauri/frontend/features/navbar/Navbar.tsx` (the button).

Current state of `gui` that shapes the approach:

- `runtime.rs` owns a tokio runtime as a GPUI global. Work goes on it through `runtime::handle(cx)?.spawn(..)`, and
  the `JoinHandle` is awaited from a GPUI task. `images/backend.rs` and `setup/mod.rs` already work this way.
- `app.rs` draws the navbar as a **cached view**. The shell redraws every frame while the particle background
  animates, and reuses the navbar's last drawing unless the navbar was notified. A test counts `Navbar::renders` to
  hold that guarantee.
- `about.rs` holds `Link`, a closed enum of the external pages the GUI may open (`Repository`, `Website`), each opened
  with `cx.open_url`.

## Goals / Non-Goals

**Goals:**
- Same behaviour as `gui-shell` requires and the same look as `gui_tauri`'s button: default (primary) variant, size
  `sm`, `ml-1` after the version, Tailwind's `animate-pulse`.
- The pulse never makes the navbar, or anything around it, redraw on every frame.

**Non-Goals:**
- Analytics for the button (`gui_tauri`'s `update_opened`). `gui` has no analytics yet.
- Downloading or installing updates. The button only opens the releases page, as before.
- Packaging and release work. Those are later slices (see Slices).

## Decisions

### D1. The check lives in `gui`, not in `opai`

`cli` does not check for updates, and the Go/Wails reference kept its check next to its GUI services. Under the
project's rule ("if both `gui` and `cli` would need it, it belongs in `opai`"), the check belongs in `gui`. It is only
a few lines of wiring, because `rust-sak` does the work.

### D2. `rust_sak::github::is_outdated_release`, unchanged

At tag 26.12.0, `rust-sak`'s `github` feature fetches GitHub's "latest release", which already excludes drafts and
pre-releases. It compares the release's `tag_name` with the running version using lenient semver, and returns
`Result<bool, GithubError>`. That covers every clause of the requirement except two, which are this crate's job:
treating an error as `false` and logging it. `rust-sak` needs no extension, and no new crate is added. The tag stays
26.12.0, the one every manifest pins.

### D3. Checked once at launch, held in a global entity

A new module, `update.rs`, defines an `UpdateCheck` entity with the states `Unknown | Outdated | Current`, registered
as a global. Launch spawns the request on the tokio runtime, and a GPUI task awaits it and sets the state once:

```
 launch --> runtime.spawn(is_outdated_release(OWNER, REPO, opai::version()))
               |
   GPUI task awaits JoinHandle --> answered(result) --> UpdateCheck = Outdated | Current
               |                        |
               |                  Err --> tracing::warn!(repo, error) --> Current
   no runtime --> warn!, Current
```

**Why at launch and not when the navbar mounts:** the requirement says "once per launch". Starting the check from
`gui`'s launch path makes "once" true by construction, whereas a mount hook depends on the navbar never being
recreated. `gui_tauri` needed a frontend cache (`ipc/app.ts`) to guard against remounts; this design doesn't. The
check isn't retried. Like the reference, a failure is returned as an answer of "no" (`answered`, a pure function
with unit tests) rather than as an error, because the window has nothing to show for a failure.

**Alternative considered:** a field on `Navbar`. That would tie the check to the view's lifetime, and tests could no
longer set the state without making a network request.

### D4. The button is its own view, drawn by the shell over the navbar

The pulse is a repeating `with_animation` on opacity. It follows Tailwind's `pulse` keyframes: 1 → 0.5 at 50% → 1,
over 2s, with `cubic-bezier(0.4, 0, 0.6, 1)` easing applied to each half, repeating forever. An animation asks for a
frame and redraws the view that drew it, and GPUI (`Window::mark_view_dirty`) marks **every ancestor** of a redrawn
view dirty as well. So a button inside `Navbar`, even as a child view of its own, redraws the navbar every frame. That
breaks the cached view guarantee its `renders` test holds. A timer that notifies only the button fails the same way,
because a notify goes through the same ancestor walk. GPUI's scene-level animations (moved on the GPU, with no
redraw) cover only monochrome sprites (icons), not a filled button with text.

So the button (`UpdateButton`) is a child of the **shell**, absolutely positioned over the navbar's right end (`pr-3`
from the edge, centred in the 48px strip, occluding so a press never reaches the navbar behind it). The shell already
redraws every frame while the particle field animates, and reuses the cached navbar. The navbar keeps an empty slot
(`ml-1`, `h-8`) in the row where `gui_tauri` draws the button, so the version, About and Settings move left exactly as
they do in the reference. The slot is as wide as the button: the button measures itself with a `canvas` and writes
its width to a shared entity, which the navbar observes. The navbar is therefore redrawn only when the width changes:
when the button first lays out, and when the language changes. The button and the slot are drawn only when
`UpdateCheck` is `Outdated`, so in the common case nothing animates. Tests check that the button lies exactly over
the slot, and that the navbar's render count stays put while the pulse runs.

**Alternatives considered:**
- Putting the animation in the navbar, or in a child view of it, and accepting the redraws. Rejected, because it
  spends the guarantee the particle-field work relies on. Implementation showed a child view redraws the navbar too.
- A timer that notifies only the button (the original fallback). Rejected for the same reason: notifying a view marks
  its ancestors dirty.

### D5. `Link` moves to `links.rs` and gains `Releases`

The set of addresses stays closed, so neither the navbar nor the dialog can open an arbitrary URL. `Link` and
`open(link, cx)` move out of `about.rs` into a new `links.rs`, mirroring `gui_tauri`'s `src/links.rs`. The new
`Releases` variant opens `https://github.com/vegidio/open-photo-ai/releases`, built from the repository's address.
The About dialog's list is renamed from `Link::ALL` to `Link::ABOUT` (`[Repository, Website]`), because `Releases`
is not one of the dialog's links. `OWNER` and `REPO` for the check live next to `Releases` and share the
repository's address, so the two cannot point at different repositories.

`links::open` opens the page with the `open` crate's `open::that`, not GPUI's `cx.open_url`. The spec requires a page
that cannot be opened to be logged, and GPUI's `open_url` reports nothing back: on macOS it drops `NSWorkspace`'s
answer, and on Linux and Windows it only writes to the `log` crate. `links::install` registers the opener at launch.
`open::that` waits for the system's opener to answer, so it runs on GPUI's background executor, and a failure is a
`warn!` that names the address. Where no opener is installed, as on GPUI's test platform, `open` falls back to
`cx.open_url`, which the test platform records. `open` 5.4.4 was already in the lock file, through GPUI's Linux and
Windows platforms. This also gives the About dialog's links the failure log that `gui_tauri` has.

### D6. i18n

`navbar.updateAvailable` is added to all 14 `crates/gui/locales/*.yml`, with each language's wording read from
`gui_tauri`'s catalogues (read only, not edited). The existing locale-completeness test enforces the full set.

## Slices

This is slice 1 of the series that ships the GPUI-Kit GUI in place of `gui_tauri`:

| # | Change | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `gui-update-check` | The "Update Available" navbar button | — | **current** |
| 2 | `gui-package-1-bundles` | `just package gui`: a hand-rolled `OpenPhotoAI.app` (Info.plist with `io.vinicius.opai`, the version, `icon.icns` + `Assets.car`, `LSMinimumSystemVersion` 15.0, ad-hoc signed), `.deb` + `.rpm` via `cargo-deb` / `cargo-generate-rpm` with Vulkan/xkbcommon/Wayland/fontconfig dependencies, and a Windows `.exe` whose icon, VERSIONINFO and manifest are embedded by `build.rs`. Icons are copied into `crates/gui`, and the leftover metadata is cleaned up (description, "Vinicius Egidio" as company/maintainer, `.desktop` categories). It states the supported OS versions. | — | pending |
| 3 | `gui-package-2-release` | `build.yml` releases the GPUI GUI as `opai-gui_<os>_<arch>.*` instead of `opai-gui_tauri_*`, with the GPUI Linux build dependencies. `gui_tauri` remains buildable locally. | 2 | pending |

Slice 1 is independent of 2 and 3. It comes first because the GUI that replaces `gui_tauri` in slice 3 has to carry
this behaviour.

## Risks / Trade-offs

- [GitHub's unauthenticated rate limit (60 requests per hour per IP) is shared with anything else on the network] →
  One request per launch. A rate-limit error is just a failed check: no button, and a warning in the log.
- [A slow or hanging request] → It runs on tokio and nothing waits for it. `rust-sak`'s `fetch` client applies its own
  timeout and retries. The button appears whenever, or if ever, the answer arrives.
- [The button is laid over the navbar rather than inside it, so the two can drift apart] → The slot takes the button's
  measured width, and a test checks that the button covers the slot exactly. For one frame after the button first
  appears, the slot is still 0px wide and the button overlaps the version, until the measured width reaches the navbar.
- [Releases are compared by `tag_name`, so a tag that isn't a version, such as `runtime/1.30.0`, would fail to
  parse] → Those dependency tags are published as pre-releases or non-latest releases, so GitHub's "latest" is
  always an app release. If one were ever marked latest, the parse error is logged and no button is shown.

- [A browser that won't open the page is only logged] → That's what the spec asks for. The window stays as it was,
  and the button stays shown. A test checks this with an opener that refuses.

## Validation

Validated on macOS (arm64) during implementation. Windows and Linux are untested here. The code has no
platform-specific branches (`open_url` is GPUI's per-platform call, already used by the About dialog), so slice 3's
CI build is where they get exercised.
