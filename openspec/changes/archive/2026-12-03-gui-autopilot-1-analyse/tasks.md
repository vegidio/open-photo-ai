## 1. The list and the backend seam (`gui`)

- [x] 1.1 Keep emptied lists and answer `has_list` in `enhancements/mod.rs` (design D3):
      - `remove` no longer deletes the map entry when the list becomes empty;
      - add `has_list(path)`;
      - add `add_all(path, entries) -> bool`, which inserts by apply rank, skips a family already present, and creates
        the entry even for an empty `entries`.

      Verify: unit tests show that:
      - removing the last entry leaves `has_list` true and `get` empty;
      - `prune` drops an emptied list when its image closes;
      - `add_all` of nothing creates a list and answers changed, and a second `add_all` of nothing answers unchanged;
      - `add_all` keeps a hand-added family as it is and adds the others in apply order.

      Run the existing `enhancements` and `row` tests unchanged.
- [x] 1.2 Add `Backend::suggest`, `SuggestRequest` and `SuggestError` to `images/backend.rs` (design D7).
      `Native::suggest` loads through `load_verified` and calls `opai.suggest` with the families, provider and token.
      It maps errors this way:
      - `Cancelled` and `Shutdown`, or an answer after the token was cancelled, become `Stopped`;
      - everything else becomes `Failed(reason)`.

      Add the scripted double's `AskedSuggest` (path, families, token, answer) with `suggest_count`, `last_suggest` and
      `answer_suggest`.

      Verify: a unit test of the error mapping, in the style of the existing `outcome` tests, and the crate building
      with the double.

## 2. The analysis (`gui`)

- [x] 2.1 Add the `autopilot` module (design D1). It holds:
      - the global `Autopilot` entity, with `analysing`, `declined` and `seen`;
      - `init`, which observes `Files`, `Enhancements`, the settings and the setup;
      - the ordered trigger, steps 0–6;
      - the close prune, which drops in-flight entries for paths no longer open;
      - the switch-off stop, which drops every entry;
      - `is_analysing(path, cx)`.

      Verify: GPUI tests with the scripted backend show that:
      - opening one photograph with Autopilot on asks for one analysis;
      - opening five asks only for the current one, and moving to another asks for that one;
      - Autopilot off asks for nothing, and switching it on over the photograph asks;
      - nothing is asked before setup is ready;
      - moving off and back during an analysis asks for nothing new;
      - closing a photograph cancels only its own token;
      - switching off cancels every token.
- [x] 2.2 Ask with the allowed families and apply the answer (design D2 and D4):
      - the families are `APPLY_ORDER` minus `autopilot_excluded`, read when asking;
      - each suggestion becomes an entry through `new_enhancement`, and an upscale gets `.with_scale(scale)`;
      - `add_all` writes the entries, and the in-flight entry is removed in the same update;
      - an answer is applied only while its generation is current;
      - `incomplete` is logged with `tracing::warn!`.

      Verify: GPUI tests show that:
      - an excluded colorization is not among the families asked for;
      - excluding everything asks with no families and leaves an empty list;
      - colorization plus `Upscale { 4x }` yields colorization on the default model, followed by an upscale at 4x on
        the default upscale model;
      - a hand-added upscale at 2x survives and only one upscale is listed;
      - an answer for a photograph the user moved off lands on it and leaves the current one unchanged;
      - an answer that needs nothing, then moving away and back, asks for nothing again;
      - emptying the list asks for nothing again;
      - closing and reopening asks again;
      - an answer that arrives after switch-off then switch-on is dropped, and only the new one applies;
      - an incomplete answer applies its suggestions with no notice.
- [x] 2.3 Record the faces after a face-recovery suggestion (design D4). When the applied entries include face
      recovery, call `backend.detect(path, identity, provider)` and `faces::record` the answer. A failure records
      nothing and is logged.

      Verify: GPUI tests show that:
      - a `FaceRecovery` suggestion asks for exactly one detection and records its faces;
      - the face recovery's row reads its face count;
      - a failed detection records nothing and raises no notice;
      - an answer without face recovery asks for no detection;
      - a detection that answers after its photograph closed records nothing.
- [x] 2.4 Handle failures and the decline (design D5). Emit `AutopilotEvent::Failed` for `Failed` and set `declined`
      when the path is still current. `Stopped` says nothing.

      Verify: GPUI tests show that:
      - a failure emits one event, leaves no list, and does not ask again while the photograph stays current;
      - moving away and back asks again;
      - switching Autopilot off and on over it asks again;
      - a stopped analysis emits nothing and writes nothing.

## 3. The window (`gui`)

- [x] 3.1 Add the analysing row, `autopilot::row`, and draw it in `sidebar.rs` in place of the list while the current
      photograph is being analysed (design D6, screens 04 and 04b). It has:
      - padding 12/16/12/40 with a 16px gap, and a 16px top margin;
      - a 22px ring with a 2px `border` edge, its top in `success_bright` and its right in `activity`, turning every
        1s (`animate-spin`);
      - *Analysing image...* in 14px bold `primary`;
      - a status role.

      Build it on GPUI-Kit in the config's order, and record which component and primitive were tried. *Add
      enhancement* stays available, and the progress chip is untouched.

      Verify: GPUI tests show that:
      - the row is drawn and the list is not while the current photograph is being analysed;
      - moving to another photograph shows that one's list with no row;
      - the row is replaced by the suggested list when the answer lands;
      - a hand-added entry is hidden during the analysis and shown after it;
      - no progress chip is shown during an analysis.
- [x] 3.2 Initialise `autopilot` in `app.rs` and subscribe to `AutopilotEvent::Failed`, raising
      `notify_failure("autopilot-failed-notice", t!("errors.autopilotFailed"))` as `announce` does for runs.

      Verify: a GPUI test shows a failed analysis raising exactly one notice with that selector, and a stopped one
      raising none.
- [x] 3.3 Add `sidebar.analysing` and `errors.autopilotFailed` to all fourteen `crates/gui/locales/*.yml`, copied from
      `gui_tauri`'s `sidebar.analysing` and `errors.autopilotFailed` in each language.

      Verify: the `i18n.rs` completeness tests pass for every locale.

## 4. Verification

- [x] 4.1 Run `cargo fmt --all`, `cargo clippy -p gui --all-targets -- -D warnings` and `cargo test -p gui`, and verify
      all are clean and green.
- [x] 4.2 Check the change side by side in the running apps, one at a time and never together. Run `gui_tauri`, open
      `fixtures/test.dat` with Autopilot on, and screenshot the analysing row with the drawer open (screen 04) and
      collapsed (screen 04b), then the list that follows; then quit it. Run `crates/gui` and take the same three
      screenshots.

      Verify:
      - the row's spacing, ring and colours match;
      - the suggested enhancements and their info lines match on CPU and on CoreML;
      - switching Autopilot off mid-analysis clears the row in both apps.
