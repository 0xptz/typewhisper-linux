# Candidates for single pull requests, November 2026

Defects found by reading upstream `main` at `f49764d` (2026-11-30), each small enough for one pull request. Nothing here was built or run: every entry comes from reading the code, and each says what was not verified. Line numbers are those of `f49764d`.

"In the stack" means the branches `pr/01-dbus-proxy` to `pr/11-docs`; "on `fix-existing-bugs`" means the local branch with the bug fixes that are not in the stack yet. An entry fixed in either is listed only so that it is not filed twice.

Confidence: **high** = the mechanism is plain in the code; **medium** = the mechanism is plain, the trigger depends on behaviour of a desktop or service that was not checked; **low** = plausible, needs a reproduction first.

## Done so far

Fourteen entries are implemented, each as one commit on a branch of its own from upstream `main` (`f49764d` then, rebased on `7c52d44` since), with the pull request title as the commit subject. The descriptions are in `/home/free/typewhisper-linux-pr-notes/fixes/<name>.md` and pass `tools/ci/check_pr_description.py`, except where a screenshot is still missing. None is pushed or opened.

Checked for each Rust branch on x86_64, with the workspace crates rebuilt: `cargo fmt`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings`, `cargo test` for the same three crates, and `tools/i18n/update-translations.py --check`. Not built: the plugin crates and the Flatpak. None was run as an app.

| Entry | Branch | Title | Lines | Open |
| --- | --- | --- | --- | --- |
| 3.1 | `fix/mic-failure` | (bug) End a dictation when its microphone fails instead of showing Recording until the stop | +52 −3 | try with a microphone that is unplugged |
| 3.2 | `fix/preroll-forget` | (bug) Forget a pre-roll failure only after a dictation that recorded audio | +3 −1 | |
| 8.1 | `fix/unpack-disk-error` | (bug) Say that the plugin could not be saved when the disk fills up while it is unpacked | +51 −2 | |
| 7.1 | `fix/rate-limit-detail` | (bug) Show the server's reason for a 429 or 403 instead of only Wait and try again | +65 −27 | |
| 2.2 | `fix/resume-empty-list` | (bug) Set up the hotkeys again when Resume has no stored list to bind | +28 −8 | the status menu's Resume is now on in that case and shows the desktop's dialog |
| 2.5 | `fix/focus-search-limit` | (bug) Keep the focus search within its object limit on a wide level | +2 | |
| 5.1 | `fix/copy-last-indicator` | (bug) Keep the recording indicator when Copy Last Transcription fails during a dictation | +30 −2 | |
| 5.3 | `fix/paste-last-restart` | (bug) Refuse Paste Last Transcription while the app restarts | +5 | |
| 9.1 | `fix/one-model-found` | (bug) Say 1 model found when a server lists a single model | +29 −9 | English dark-mode screenshot; the check fails without it |
| 9.2 | `fix/german-terms` | (bug) German: use one word for each interface element | +15 −15 | "Desktop" and "Arbeitsumgebung" left as they are |
| 10.1 | `fix/po-visible` | (bug) Count translation changes in po/ as visible in the PR description check | +17 −4 | the maintainer may not want the stricter check |
| 6.2 | `fix/error-null` | (bug) Take a null error in a plugin's answer as success | +27 −1 | not covered on `fix-existing-bugs` (asked 2026-11-30); expect a conflict in `tw-plugin-host` |
| 6.6 | `fix/reap-plugin` | (bug) Reap the plugin when its watchdog thread cannot be started | +10 −1 | not covered on `fix-existing-bugs` (asked 2026-11-30); expect a conflict in `tw-plugin-host` |
| 10.2 | `fix/release-pipefail` | (chore) Stop a plugin release at once when the tag does not match the manifest | +4 | the workflow was not run |

### Second batch

Nineteen more, done the same way on 2026-11-30 from upstream `main` at `7c52d44` (#53). Checked like the first batch; the three cloud plugin fixes with clippy and tests for `tw-openai-transcription`, `tw-openai-compatible`, `tw-plugin-groq` and `tw-plugin-openai-compatible`, and `fix/partial-downloads` with clippy and tests for `tw-plugin-whisper-cpp` (with `WHISPER_DONT_GENERATE_BINDINGS=1`, `GGML_NATIVE=OFF`) and `tw-plugin-parakeet`. The diffs were written by helpers that could not compile and were then formatted, linted and tested here; only some were read line by line afterwards.

| Entry | Branch | Title | Lines | Open |
| --- | --- | --- | --- | --- |
| 2.3 | `fix/a11y-own-pid` | (bug) Recognize TypeWhisper's own windows on the accessibility bus inside Flatpak | +15 −4 |  |
| 3.3 | `fix/preroll-start-time` | (bug) Give a microphone kept open time to start before the watchdog calls it stalled | +35 −5 | measure with a real Bluetooth headset |
| 5.2 | `fix/short-press` | (bug) Judge a recording that is too short by the time the key was held | +32 −4 | a tap under 250 ms with pre-roll on now gives "No speech detected" |
| 4.3 | `fix/sound-stream-ended` | (bug) End a sound's thread when its stream fails while it is written | +5 −1 | will conflict with `b82b46b` of the other session in `sound.rs` |
| 4.4 | `fix/resume-at-quit` | (bug) Resume paused players at quit when a resume is already under way | +90 −40 | the largest of the batch (+90 −40 in `media.rs`); read it before filing |
| 4.6 | `fix/journal-no-cwd` | (bug) Keep the ducking journal out of the working directory when there is no state folder | +19 −10 | `Ducker::start` takes an optional path now |
| 6.1 | `fix/partial-downloads` | (bug) Remove partial model files when a download fails | +120 −7 | built and tested for both plugins; no download was interrupted by hand |
| 7.2 | `fix/groq-detail` | (bug) Pass Groq's own error message to the app as the error detail | +40 −16 | the detail also comes with 401, 413 and 429 |
| 7.3 | `fix/no-text-error` | (bug) Report a 2xx answer without text from Groq as an error, not as No speech detected | +46 −9 |  |
| 7.5 | `fix/retry-422` | (bug) Retry without verbose_json on a 422 as on a 400 | +6 −2 | rests on FastAPI's usual answer, no server tried |
| 7.4 | `fix/delete-key` | (bug) Remove a deleted profile's API key also when the keyring was not open | +19 −4 | not tried against a keyring |
| 9.5 | `fix/markup-escape` | (bug) Escape plugin names in group descriptions that read markup | +10 −2 |  |
| 8.2 | `fix/restart-guard` | (bug) Refuse Restart while a plugin is downloaded, installed or removed | +77 | English dark-mode screenshot of the toast; the check fails without it |
| 8.3 | `fix/stale-date` | (bug) Show the real date of the plugin list when a reload fails without a cached copy | +31 −1 |  |
| 8.6 | `fix/version-suffix` | (chore) Do not panic at the start on an app version with a suffix | +28 −1 |  |
| 8.4 | `fix/unpack-hashed-file` | (chore) Unpack the file that was hashed, not whatever is at its path | +22 −12 | on top of `fix/unpack-disk-error`, file after it |
| 9.4 | `fix/percent-format` | (bug) Show the model download's percent in the language's format | +41 −33 | the model download rounds down now, as the plugin download does |
| 10.3 | `fix/tools-readme` | (chore) Correct what tools/README.md and the GNOME VM script say about the dev tools | +20 −2 | will conflict with `1ac635e` of the other session |
| 10.4 | `fix/licenses-args` | (bug) Reject unknown arguments in update-crate-licenses.sh | +8 −2 | the script was not run, only `bash -n` |

The first fourteen branches were rebased on `7c52d44` afterwards, without conflicts; their catalogs still pass the check, and they were not built again, as #53 changed four lines of `main.rs` and no other program code.

Left out for good reason: 1.1 and 1.2 are in `pr/12-portal-paste`, 1.3 in `pr/22-ptyxis`, 2.1 in `pr/16-portal-hotkeys` and 6.5 in `pr/18-parakeet-threads`, all from the other session's series (see upstream-prs-2026-11.md). 4.1, 4.2, 7.6, 8.5, 9.3 and 10.5 need the maintainer's word first. 4.5, 6.4 and 10.6 rest on assumptions that were not checked. 6.3 lies in the other session's rework of the plugin host. 3.4 is disputed between two readings. 2.4 and 2.6 are in files the other session was working on.

## Who works where

Agreed on 2026-11-30 with the session that works in `/home/free/typewhisper-linux` on `fix-existing-bugs`:

- **That session:** the plugin host and protocol, `realtime.rs`, `kwin_script.rs`, `tray.rs`, `shell_bridge.rs`, `insert.rs`, `settings.rs`, `terminals.rs`, `app/microphone.rs`, and at present the Esc route and the repeat filter (`hotkeys.rs`, `shortcuts.rs`, parts of `app.rs`, `pages/advanced.rs`, `docs/x11-2026-11.md`), then `sounds.rs`. Two passes of it may touch any file: one for path joins, `unwrap` on outside input and overflows in `crates/`, `plugins/` and `tools/`, and one for measured performance, likely in `x11.rs`, `insert.rs`, `app.rs` and the plugins.
- **This work:** `audio.rs`, `accessibility.rs`, `catalog/download.rs`, `cloud.rs`, `server_profiles.rs`, `tools/ci`, `.github/workflows`, the German wording in `po/de.po`, and the fix branches listed above.
- Neither starts anything in the other's files without asking first. `po/` is regenerated for each branch, never merged by hand.
- That session does not work on `resume_list` and `can_pause` (2.2) or on the portal restart (2.1), and has not touched `copy_last_transcription`, `paste_last_transcription`, `stop_recording` or `report_levels` on purpose; the same files change on both sides, so conflicts are expected when the work meets.
- Entries 1.1, 1.2 and 1.3 (`insert.rs` and `terminals.rs`) were handed to that session on 2026-11-30 and are its to fix. It has also bounded Parakeet's thread count already (`fe8c340`, entry 6.5), added path checks to `tw-platform/src/sound.rs` (`b82b46b`), timing lines to `stop_recording` (`63dbd66`), changes to `tools/README.md` and the probes (`1ac635e`), and a `dbus-daemon` line to the Rust job of `ci.yml` (`011dbc7`), which stays with it. Branches here that touch those files are rebased on its work when the two meet.
- Its commits after `c547289`, and the settings follow-up that exists here as `bb8301a` on `backup/pre-rebase-2026-11-30`, go into `pr/09` and `pr/10` only once it reports the series done.

## Order of pull requests

Only one pull request of a first-time contributor may be open (`.github/workflows/pr-guard.yml`); after the first merge the author is a contributor and the limit is gone. `pr/01-dbus-proxy` is pushed and comes first.

1. `pr/01-dbus-proxy`, alone, until it is merged.
2. Then the small fixes, a few at a time, as they are quick to review and independent of the stack and of each other: `fix/release-pipefail`, `fix/unpack-disk-error`, `fix/rate-limit-detail`, `fix/copy-last-indicator`, `fix/paste-last-restart`, `fix/preroll-forget`, `fix/focus-search-limit`, `fix/reap-plugin`, `fix/error-null`.
3. `pr/02-x11-paste-hotkeys` beside them, as the X11 path is what the maintainer invited, and `pr/03` to `pr/06` one after the other behind it.
4. `fix/mic-failure` after a run with a real microphone, `fix/one-model-found` with its screenshot, `fix/german-terms`, and `fix/resume-empty-list` and `fix/po-visible` with a sentence that asks whether the behaviour is wanted.
5. `pr/07-appimage` to `pr/10-settings`, then `pr/11` to `pr/22` from the other session's series, and `pr/23-docs` last.

The fixes that touch `app.rs`, `hotkeys.rs` or `po/` and the stack change the same files, so whichever is merged later is rebased: regenerate `po/` with `tools/po.sh`, never merge it by hand.

## Which to file first

Nine entries were read a second time against the code after the search and hold as written: 2.2, 3.1, 3.2, 6.1, 6.2, 7.1, 8.1, 9.1 and 10.2. That is still reading, not a reproduction.

Good first single pull requests: the mechanism is plain, the fix is small, and nothing in it depends on taste or on a design decision of the maintainer.

| Entry | Title | Size | Needs |
| --- | --- | --- | --- |
| 3.1 | (bug) End a dictation when its microphone fails instead of showing "Recording" until the stop | 20-25 lines | a run with a real microphone that is unplugged |
| 6.1 | (bug) Remove partial model files when a download fails | 15-25 lines per plugin | nothing |
| 8.1 | (bug) Say "could not be saved" when the disk fills up while a plugin is unpacked | 15-25 lines | nothing |
| 10.2 | (bug) Stop a plugin release at once when the tag does not match the manifest | 2-4 lines | nothing |
| 7.1 | (bug) Show the server's reason for a 429 or 403 instead of "Wait and try again" | about 10 lines | nothing; no new text |
| 2.2 | (bug) Resume binds an empty list when the stored hotkey list is gone | 5-10 lines | nothing |
| 5.1 | (bug) Keep the recording indicator when Copy Last Transcription fails during a dictation | about 10 lines | nothing |
| 9.1 | (bug) Say "1 model found" when a server lists a single model | 6 lines and 5 catalog entries | an English dark-mode screenshot |
| 9.2 | (bug) German: one word for each interface element | about 20 `msgstr` lines | a note that only German changes |
| 10.1 | (bug) Count translation changes in po/ as visible in the PR description check | 5-8 lines | the maintainer's view; it makes the check stricter |
| 3.2, 5.3, 6.6, 2.5 | one-line to six-line fixes | 1-6 lines each | nothing |

Worth a reproduction on real hardware first, which the maintainer asked for (x86_64, real microphones, Bluetooth): 3.3 (a Bluetooth headset's start time against the pre-roll watchdog), 5.2 (a tap with pre-roll on), 2.1 (restart xdg-desktop-portal and press a hotkey), 2.3 (the PID the accessibility bus reports inside the Flatpak), 1.3 (the app ID of Ptyxis from Flathub).

Ask in an issue before writing code, as the present behaviour is written down as intended or the answer is a matter of choice: 4.1 and 4.2 (players kept for a later resume), 8.5 (icons cached for ever), 9.3 (Japanese terms), 10.5 (GNOME 50), 7.6 (a blank profile ID in a shared format).

Low value alone, good as a rider on another change to the same file: 6.5, 8.6, 10.4, 4.6.

The rule of one open pull request for a first-time contributor (`.github/workflows/pr-guard.yml`) holds for these too: until the first pull request of the stack is merged, none of them can be open beside it.

## 1. Inserting text through the portal (Wayland)

Files: `crates/tw-platform/src/insert.rs`, `data_control.rs`, `portal.rs`, `crates/typewhisper/src/paste_key.rs`, `terminals.rs`.

Already fixed on `fix-existing-bugs`, do not file again: the blocking `write_all` on the portal pipe from the GTK main thread (`insert.rs:520-523`, `:590-593`), a late transfer served with the old clipboard (`insert.rs:511-519`), overlapping copy/paste/approve sessions, and a failed key press that skips the restore (`insert.rs:542`, `:551`, `:330-331`).

### 1.1 (bug) Drop the remote-desktop token when a session started with it is refused

- **Where:** `crates/tw-platform/src/insert.rs:358-369` (early returns), `:384-391` (the only place the token file is touched), `:172-174` (`is_approved`).
- **What is wrong:** `start()` deletes the token only after `remote.start` succeeded with an incomplete grant. Every earlier failure leaves through `?` at `select_devices(...).await?.response()?` or `start(...).await?.response()?`, so the file stays, and `is_approved()` is just `self.token_file.exists()`. That contradicts the comment at 381-383 ("the app does not count it as approved"). The `let _ = write_private(&self.token_file, …)` at 386 also drops a write error, which leaves the old token in place.
- **Scenario:** the user revokes the grant (GNOME Settings or `flatpak permission-reset`). The next paste shows the dialog, the user cancels, the token file remains: Home and the access rows keep showing typing as approved, and every dictation opens the dialog again.
- **Fix:** when a token was sent and `select_devices` or `start` fails, remove the token file before returning, possibly only for `Cancelled` and invalid-argument answers so that a passing bus error does not cost a valid token; log the `write_private` error. About 10-15 lines.
- **Confidence:** medium. Not verified: that xdg-desktop-portal rejects a token that is no UUID, and that tokens rotate on every start as the comment says.
- **Visible change:** no.

### 1.2 (bug) Release Ctrl and Shift when a paste key event fails midway

- **Where:** `crates/tw-platform/src/insert.rs:622-654` (`press`).
- **What is wrong:** the loop returns on the first failed `notify_keyboard_keysym` or `notify_keyboard_keycode`; a Control or Shift that is already down is never released.
- **Scenario:** Ctrl goes down, the `v` event fails (portal hiccup, D-Bus timeout): the focused app has Control held on the virtual keyboard until the session closes.
- **Fix:** on an error, still send `Released` for the keys already pressed, ignoring their errors, then return the first error. About 10 lines. The X11 path in the stack already does this for XTEST.
- **Confidence:** low. Not verified whether Mutter and KWin release held virtual keys when the session closes; if both do, the window is the few milliseconds before `session.close()`.
- **Visible change:** no.

### 1.3 (bug) Recognize Ptyxis from Flathub as a terminal

- **Where:** `crates/typewhisper/src/terminals.rs:17-41` (`BUILT_IN`); the text at `:44-49` says Ptyxis is always included.
- **What is wrong:** the list has only `org.gnome.ptyxis`. The Flathub build is believed to use `app.devsuite.Ptyxis`, the development build `org.gnome.Ptyxis.Devel`.
- **Scenario:** Flathub Ptyxis is focused and AT-SPI gives no terminal role: Ctrl+V is sent and the shell gets a literal `^V`.
- **Fix:** add `app.devsuite.ptyxis` (and `org.gnome.ptyxis.devel`) in sorted place; the test at `:384-387` checks lower case and order. 2 lines and an assertion.
- **Confidence:** low to medium. The Flathub ID is from memory and must be checked first (`flatpak search ptyxis`). Ptyxis is VTE, so the AT-SPI role normally catches it; only the fallback is affected.
- **Visible change:** no.

### 1.4 (bug) Do not take a failed clipboard read for an empty clipboard on GNOME

- **Where:** `crates/tw-platform/src/insert.rs:420-429` (the fallback in `snapshot`).
- **What is wrong:** when no owner report arrives within `OWNER_WAIT` (300 ms), any error of `selection_read(session, "text/plain;charset=utf-8")` gives `Some(empty())`, and the restore then writes empty text over the clipboard. "No owner" is not told apart from a D-Bus timeout or a busy portal.
- **Scenario:** the clipboard holds an image, the owner report is late and the read fails for another reason: after a paste with "Preserve clipboard content" the image is gone, where restoring nothing would have been safe.
- **Fix:** give `Some(empty())` only for the error that means no owner and `None` otherwise, or wait `LATE_REPORT_WAIT` for a report first. About 10 lines.
- **Confidence:** low. Not verified which error Mutter and the portal return for an empty clipboard, and whether a late report happens in practice. The stack rewrites the rest of `snapshot` and keeps this branch.
- **Visible change:** no.

Read and found sound: `paste_key.rs` (`checked_sub`, `try_from`, a timeout and `NO_AUTO_START` on the call), the read limits and deadline in `data_control.rs`, `portal.rs`, the session being closed on every error path of `open`, `insert_checked` and `copy`, and `--talk-name=org.kde.keyboard` in the Flatpak manifest.

## 2. Hotkeys and the accessibility bus

Files: `crates/tw-platform/src/shortcuts.rs`, `accessibility.rs`, `crates/typewhisper/src/hotkeys.rs`, `pages/hotkeys.rs`, the hotkey parts of `app.rs`. None of the entries is fixed in the stack. The zbus and ashpd sources were not on disk and were not read.

### 2.1 (bug) Notice when the desktop portal restarts or closes the hotkey session

- **Where:** `crates/tw-platform/src/shortcuts.rs:202-225`, `:236-268`; `crates/typewhisper/src/app.rs:2826-2837` (`hear_hotkeys`), `:2766-2811` (`bind_hotkeys`).
- **What is wrong:** `session_signals` resolves the portal's unique name once (`get_name_owner(PORTAL_NAME)`) and builds the match rule with `.sender(owner.as_str())` for the interface `org.freedesktop.portal.GlobalShortcuts` only. `org.freedesktop.portal.Session.Closed` is never seen, `parse_signal` drops everything else, so the stream neither ends nor reports a loss, and `hear_hotkeys` does nothing when its loop ends.
- **Scenario:** xdg-desktop-portal restarts (a crash, a package update, `systemctl --user restart xdg-desktop-portal`) or the desktop closes the session. The new portal has another unique name and no signal matches again: `Hotkeys.open` stays true, the Hotkeys page and Home show the keys as set, and no hotkey works until the user pauses and resumes or restarts the app. During a bind, `binding` stays true and "Set Up" and Pause stay insensitive.
- **Fix:** add the bus's `NameOwnerChanged` for the portal name and `Session.Closed` on the session path to the stream and end it, or send a new `Signal::Closed`; in `hear_hotkeys`, drop the session and call `Hotkeys::failed(..)` or bind the stored list again. About 50-70 lines with a test for `parse_signal`.
- **Confidence:** medium. The mechanism is certain. Not verified: that the portal drops its sessions on a restart on GNOME and KDE, and what ashpd's pending `request.response()` does when the portal dies. Easy to try: restart the portal service and press a hotkey.
- **Visible change:** a notice may appear where none did; needs a screenshot if a text is added.

### 2.2 (bug) Resume binds an empty list when the stored hotkey list is gone

- **Where:** `crates/typewhisper/src/app.rs:429-437` (the button), `crates/typewhisper/src/hotkeys.rs:384-386` (`resume_list`), `:350-358` (`can_pause`).
- **What is wrong:** the notice's button binds `resume_list()` when paused, which is `self.stored.bound.clone()`. The status menu guards the case (`can_pause` wants `!self.stored.bound.is_empty()` when paused), the button does not.
- **Scenario:** "paused" is in the settings file, the list in `hotkeys.json` in the state folder. With `hotkeys.json` missing or unreadable and paused true, the app starts with `Notice::Paused` and a "Resume" button while the menu's entry is off. A click calls `ShortcutSession::bind(.., &[])`; on success an empty list is stored, and GNOME, which stores exactly the list a session binds, forgets every key.
- **Fix:** bind `setup_list()` when paused and `stored.bound` is empty, in `resume_list` or the handler, and one test. About 5-10 lines.
- **Confidence:** medium to high on the path. Not verified: what GNOME and KDE answer to an empty `BindShortcuts`. The stack makes it easier to reach: its `load_hotkeys` starts afresh on a broken file on purpose, and its `resume_list` still gives `stored.bound` with the portal.
- **Visible change:** no.

### 2.3 (bug) Recognize TypeWhisper's own windows on the accessibility bus inside Flatpak

- **Where:** `crates/tw-platform/src/accessibility.rs:176-183`, `:266-280`.
- **What is wrong:** `let own = std::process::id();` is compared with `GetConnectionUnixProcessID` from the host's accessibility bus. Inside Flatpak the app has its own PID namespace, so its PID is a small sandbox number and the bus reports the host's; `process_id(..) == Some(own)` never holds there.
- **Scenario:** in the Flatpak, a TypeWhisper window other than the main one is active, such as the review window with its text view. `app.rs:2057` asks only the main window's `is_active()`, so `focus()` gives `Focus::Field` for the app's own field, against the module's doc ("TypeWhisper's own window … gives no context"); formatting by app and the locked paste treat it as a foreign field.
- **Fix:** at `connect`, ask the same bus for the PID of the connection's own unique name, keep it in `FocusedField` and compare with that. About 10-15 lines.
- **Confidence:** medium. Not verified: that the bus reports host PIDs to the sandboxed app, which `bwrap --unshare-pid` and `SO_PEERCRED` suggest, and how much users see of it. Easy to check in the installed Flatpak with `busctl`.
- **Visible change:** no.

### 2.4 (chore) Say in the README that KDE Plasma takes Esc through KGlobalAccel

- **Where:** `README.md:50-52`.
- **What is wrong:** "Esc cancels a running dictation as on macOS: on GNOME through the GNOME Shell extension, on other desktops through a second portal session". Since #33, Plasma uses KGlobalAccel (`EscapeRoute::new` in `crates/typewhisper/src/hotkeys.rs:784-796`, `kglobalaccel.rs:1-14`), and `kglobalaccel.rs` says a second portal session deletes the other hotkeys on Plasma 6.0.5 to 6.7.3.
- **Scenario:** a packager reads `--talk-name=org.kde.kglobalaccel` as optional and drops it, which brings the route back that deletes hotkeys.
- **Fix:** name the three routes and the Flatpak permission. 3-4 lines. The stack keeps the sentence and adds X11 text beside it, so it conflicts a little with `pr/02`.
- **Confidence:** high.
- **Visible change:** no.

### 2.5 (bug) Keep the focus search within its object limit on a wide level

- **Where:** `crates/tw-platform/src/accessibility.rs:222-244`.
- **What is wrong:** `while !level.is_empty() && searched < SEARCH_LIMIT { searched += level.len(); … join_all(level.iter().map(…)) … }` tests the limit only between levels; one level and all its children are always asked in full. The doc says "Objects searched for the focus at most, so that a huge window cannot stall the insertion".
- **Scenario:** a window with tens of thousands of showing children on one level, such as a large flat list: that many `GetState` and `GetChildren` calls go out at once before every paste. The 500 ms `READ_TIMEOUT` drops the futures, the calls are on the bus already.
- **Fix:** `level.truncate(SEARCH_LIMIT - searched)` before counting. 2-3 lines.
- **Confidence:** high on the mechanism, low on how often apps expose such levels.
- **Visible change:** no.

### 2.6 (bug) Connect to the accessibility bus again after it failed or went away

- **Where:** `crates/typewhisper/src/app.rs:2755-2760` (`connect_focused_field`), called once at `:2706`; `crates/tw-platform/src/accessibility.rs:110-116`.
- **What is wrong:** the connection is made once at the start. An error is logged as "no accessibility bus" and `focused_field` stays `None` for the run; a connection that dies later is kept, and every `focus()` gives `Unknown`.
- **Scenario:** the app starts at login before the accessibility bus answers, or at-spi-bus-launcher restarts: formatting by app, terminal detection through AT-SPI and the locked paste's field check are off until a restart, with no sign of it.
- **Fix:** connect on the next paste when `focused_field` is `None` or the top call fails with a connection error. About 20-30 lines.
- **Confidence:** low to medium. `org.a11y.Bus` is started by the bus on demand, so the race at the start may not happen.
- **Visible change:** no.

Looked at and dropped: the hybrid tap or hold decision uses `Instant::now()` at processing time, not the signal's timestamp (no stall of the main loop was found that would matter); `RepeatFilter` after a lost `Deactivated` (no desktop known that loses it); `ResponseError::Other` taken as `Cancelled` (on purpose, by the comment); `KGlobalAccel::find` only at the start. `PressInterpreter`, `RepeatFilter`, `EscapeGrab`, `EscapeConfirmation` and the pause and rebind guards held against a press without a release, a release without a press, a cancel while held and a rebind while recording.

## 3. Audio capture

Files: `crates/tw-platform/src/audio.rs`, `gain.rs`, `crates/typewhisper/src/app/microphone.rs`, `app/preroll.rs`, `pages/microphone.rs`, the recording path of `app.rs`. All are the same in the stack.

### 3.1 (bug) End a dictation when its microphone fails instead of showing "Recording" until the stop

- **Where:** `crates/tw-platform/src/audio.rs:634-688` (`Recorder` exposes no failure), `:517-524` (`Capture::fail`), `crates/typewhisper/src/app.rs:3654-3666` (`report_levels`), `:3521-3553` (`start_recording`), `crates/typewhisper/src/app/preroll.rs:306`.
- **What is wrong:** the capture thread opens the stream, and a failure to open or read it finishes the `Take` with the error, which only `Recorder::stop` reports. Nothing on the main loop looks at it meanwhile: `start_recording` sets `Phase::Recording` and the indicator right after spawning the thread, `report_levels` only reads `meter.level()`, which is 0 after the end, and `Capture::failure()` is called only by the microphone test and the pre-roll watchdog. The comment at `preroll.rs:306`, "A recording that has the stream ends with its failure by itself", is not true.
- **Scenario:** the audio server cannot be reached (no socket in the sandbox, PipeWire restarting), the chosen source vanished, or pipewire-pulse restarts during a dictation. The indicator shows "Recording" with a flat waveform; the user speaks for a minute and learns at the stop that nothing was recorded. In toggle mode with the silence stop, the detector gets no samples, so the dictation never ends by itself.
- **Fix:** `Recorder::failure(&self) -> Option<String>`; in the 33 ms `report_levels` tick, a recording with a failure resets the interpreter as `silence_phase` does and calls `stop_recording`, whose existing path shows the error and keeps the recovery file. Correct the comment. About 20-25 lines and a unit test on `Capture`.
- **Confidence:** high on the mechanism. Not verified: what the Mac app does, and whether PipeWire moves or ends a stream whose device is unplugged; the unreachable and restarting server do not depend on that.
- **Visible change:** behaviour of the indicator, no new widget or text. A good one to check on real hardware (USB and Bluetooth microphones).

### 3.2 (bug) Forget a pre-roll failure only after a dictation that recorded audio

- **Where:** `crates/typewhisper/src/app.rs:3708-3711`, `crates/typewhisper/src/app/preroll.rs:361-365`.
- **What is wrong:** `if heard.is_ok() { preroll::recorded(&app); }`, but `heard` is `Result<Result<Vec<f32>, Heard>, CallError>`, so `is_ok()` also holds for `Ok(Err(Heard::TooShort))` and `Ok(Err(Heard::Silent))`, the results of a stream that delivered nothing. The doc of `recorded` says "A dictation recorded audio, which shows that the microphone works".
- **Scenario:** the pre-roll stream stalls four times and gives up as designed. The dictation's own stream gets nothing either ("No speech detected"), the back-off is reset all the same, and the whole open, fail and back-off cycle runs again after every dead dictation; with "Faster Bluetooth start" that switches the headset's profile each time.
- **Fix:** `if matches!(heard, Ok(Ok(_)))`. One line; a test needs the condition in a function of its own.
- **Confidence:** medium. The contradiction with the doc is certain, the effect is small.
- **Visible change:** no.

### 3.3 (bug) Give a microphone kept open time to start before the watchdog calls it stalled

- **Where:** `crates/typewhisper/src/app/preroll.rs:30-31`, `:300-310`, `crates/tw-platform/src/audio.rs:469-476`, `:737-739`.
- **What is wrong:** `stalled(STALL_LIMIT)` uses `quiet_for()`, which counts from `Capture::new`, before the connect, until the first chunk arrives. A stream that needs more than 1 s to its first chunk is failed at the next 2 s watchdog tick, and the watchdog's phase is not tied to the open.
- **Scenario:** a Bluetooth headset that takes about 2 s to switch to headset mode, the case "Faster Bluetooth start" is for: the stream is closed while it starts, reopened after 0.5 s, 2 s and 5 s, closed again each time and then left closed. The setting does nothing and the headset switches profiles four times.
- **Fix:** a longer limit (about 5 s) while no chunk has arrived, through `OpenMicrophone::delivered()` or a second limit for `stalled`. About 10 lines and a test.
- **Confidence:** low to medium. The arithmetic is certain; whether real headsets on PipeWire take more than 1 s was not measured, and the limits are said to mirror macOS. A measurement with a real Bluetooth headset decides it, which is the kind of feedback the maintainer asked for.
- **Visible change:** no.

### 3.4 (bug) Stop the level timer of a cancelled dictation when the next one starts

- **Where:** `crates/typewhisper/src/app.rs:3654-3666`.
- **What is wrong:** the timer ends only on `phase != Phase::Recording` and is not tied to its run. A cancel and a new start between two 33 ms ticks leave the old timer running; it keeps sending the old meter's level between the new one's, so the waveform flickers for the whole new dictation.
- **Fix:** pass the run to `report_levels` and also stop when `state.recorder` is another run. About 5 lines.
- **Confidence:** high on the mechanism, low on reaching it (Esc and the hotkey within 33 ms).
- **Visible change:** no.

Read and found sound: `Ring::push` and `take` (capacity 0, chunks larger than the ring), `Samples::push` across fragments, the order of `claim`, `deliver`, `fail` and `keep_reading`, the end of the capture thread, the 7-chunk tail, the gain (`blocks()` on empty input, limiter, clamps), the silence detector's frame arithmetic, and hot-plug (`Absences`, `Priority::apply`). The server delivers 16 kHz mono f32; no sample-rate or channel mistake was found.

## 4. Sounds, ducking and media pause

Files: `crates/tw-platform/src/ducking.rs`, `media.rs`, `sound.rs`, `crates/typewhisper/src/sounds.rs`, `app/feedback.rs`. No defect of high confidence was found; `ducking.rs` has about 750 lines of tests for crashes, lost connections, late streams and refusals. The stack changes only `load_journal` in `ducking.rs`, which none of the entries touches.

### 4.1 (bug) Forget paused players that could not be resumed instead of resuming them at a later recording or at quit

- **Where:** `crates/tw-platform/src/media.rs:263-279` (`serve`), `:287-299` (`resume_now`), `:135-136` (`plan`), `:335-358` (`resume`); the doc at `:26-30`.
- **What is wrong:** after `RESUME_ATTEMPTS` the players left over go back with `paused.keep(left)` and stay held without an end: all of them when `bus.players()` failed (340), those whose `Play` failed or timed out (350-354), and those listed as unreadable (`plan.later.push(held.clone())`, 136, without counting `waits`). The next `Command::Resume`, sent after every dictation even with media pause off (`feedback.rs:265`), or `resume_now` at quit, runs `plan` over them, and `plan` resumes whatever is `Paused && can_play`.
- **Scenario:** a player is paused for a dictation and does not answer `GetAll` within 500 ms three times, or its third `Play` gets no answer and takes effect. It stays held. Hours later the user pauses it; the next dictation ends, or TypeWhisper quits, and it starts to play. A held player that never answers also makes every dictation end with three listing rounds.
- **Fix:** drop what is left when the attempts are used up, or mark each `Held` with its recording and discard those of an earlier resume when a new `Pause` comes. About 10-20 lines; the test `players_the_bus_did_not_list_are_resumed_later` may rely on the carry-over.
- **Confidence:** medium. The behaviour is written down as the design ("Those still paused then are resumed with the next recording, or when the app quits", 28-29), so the maintainer may want it; ask in an issue first. How often real players exceed 3 × (600 ms + 500 ms) is not known.
- **Visible change:** no.

### 4.2 (bug) Count only players that did not answer in time as unreadable

- **Where:** `crates/tw-platform/src/media.rs:372-378`, `:383-400`.
- **What is wrong:** `Err(_) => listing.unreadable.push(name)` takes every error of `read_player` for "did not answer in time", which is what the doc of `Listing::unreadable` (56) says: a `GetNameOwner` that fails because the name just went, a `GetAll` answered with `UnknownInterface` or `UnknownObject`, and an answer that cannot be read all land there.
- **Scenario:** a held player keeps its bus name and removes its Player object after the pause. `plan` keeps it "to look at again" every time, which feeds 4.1.
- **Fix:** let `within` tell a timeout from an answered error and treat the latter as `Ok(None)`. About 10 lines.
- **Confidence:** medium. Which real players answer `GetAll` with an error while keeping the name is not known.
- **Visible change:** no.

### 4.3 (bug) End a sound's thread when its stream fails while it is written

- **Where:** `crates/tw-platform/src/sound.rs:254-269`.
- **What is wrong:** the write loop uses `stream.writable_size().unwrap_or(0)` and never asks `stream.get_state()`, as the drain loop at 278 does. When the stream fails after it was ready (the audio server restarted, the sink removed), the size is 0 and the loop calls `step` every 20 ms until `PLAY_TIMEOUT` (15 s), then says "the audio server did not answer in time". The same happens when what is left is smaller than a frame, which `from_wav`'s `as_chunks` allows for a cut data chunk.
- **Scenario:** PipeWire restarts while a sound plays: a `tw-sound` thread polls for 15 s per sound.
- **Fix:** return "the stream ended unexpectedly" when the stream is not ready, and stop when less than a frame is left. About 6 lines.
- **Confidence:** medium on the mechanism, low on what the user sees (an idle thread and a wrong log line).
- **Visible change:** no.

### 4.4 (bug) Resume players at quit when a resume is already under way

- **Where:** `crates/tw-platform/src/media.rs:272` (`resume(&bus, &paused.take()).await`) against `:287-291` (`resume_now`); the caller `crates/typewhisper/src/app/feedback.rs:270-277`.
- **What is wrong:** `serve` takes the held players out of `Paused` before it awaits the listing and the `Play` calls. `resume_now` at shutdown finds nothing and returns; the main loop stops, and the future under way may never send its `Play`. At the start, `pause_playing` adds to `Paused` only after `bus.players().await` (307-315), so a quit in that window resumes nothing while `Pause` calls may still go out.
- **Scenario:** TypeWhisper quits about 600 ms after a dictation ended while a player answers slowly: the player stays paused.
- **Fix:** keep the players in `Paused` while resuming and remove each after its `Play` succeeded. About 10 lines.
- **Confidence:** low to medium; the window is milliseconds, up to about 1 s with a slow player.
- **Visible change:** no.

### 4.5 (bug) Look for a theme sound's exact name in the whole theme before its shortened names

- **Where:** `crates/tw-platform/src/sound.rs:356-397` (`find`, `look`), the doc at `:331-338`.
- **What is wrong:** the loops go theme, place, folder, names, so a shortened name in an earlier folder wins over the exact name in an inherited theme or in `freedesktop`. libcanberra is believed to try the exact name in all folders of the theme chain first. The menu offers a sound by `theme_has` (the exact name anywhere in the chain) and `Library::clip` plays by `theme_sound`, so the two can differ.
- **Scenario:** a theme has `message.oga` and no `message-new-instant.oga` and inherits `freedesktop`, which has it: the menu offers "Message new instant" and the app plays the theme's `message.oga`.
- **Fix:** the names loop outside the places loop within a theme chain. About 10 lines and a test.
- **Confidence:** low. libcanberra's source was not read, and no shipped theme is known where it shows.
- **Visible change:** no.

### 4.6 (bug) Keep the ducking journal out of the working directory when the state folder is not there

- **Where:** `crates/typewhisper/src/app/feedback.rs:71-73`.
- **What is wrong:** `tw_platform::state_dir().map(|dir| dir.join(ducking::JOURNAL)).unwrap_or_else(|_| ducking::JOURNAL.into())` falls back to the relative path `ducking.json`, in whatever folder the app was started from. A later start elsewhere does not find it, so volumes a crash left low are not restored, and a file is left in `$HOME`, `/` or a project folder.
- **Fix:** log the error and run the ducker without a journal, which lowers nothing (the test `lowers_nothing_without_a_journal` holds that). About 8 lines. `pr/10-settings` does the same for the settings file ("without a config folder nothing is written into the working directory"), so this fits that series.
- **Confidence:** medium on the code, low on how often it happens.
- **Visible change:** no.

Noted and not an entry: upstream has no SIGTERM or SIGINT handler, so a `kill` during a recording leaves volumes low until the next start and players paused. `pr/05-signals` in the stack is that fix.

Read and found sound: every end of a recording calls `feedback::recording_ended`; overlapping dictations go through `Owner`; `ducking.rs` has no `unwrap` or index on PulseAudio data and guards the channel count; `media.rs` uses `try_from` and `ok()` on all D-Bus answers, a timeout on every call and the owner as identity, so a restarted player is not resumed; the slider's snapping in `pages/sound.rs`.

## 5. Dictation state machine, engines and recovery

Files: `crates/typewhisper/src/app.rs`, `engine_setup.rs` (without its tests), `formatting.rs`, `recovery.rs`, and the helpers they call. No panic, no `RefCell` borrowed twice, no phase skipped or entered twice and no recovery file deleted too early or left behind was found. None of the entries is fixed in the stack.

### 5.1 (bug) Keep the recording indicator when Copy Last Transcription fails during a dictation

- **Where:** `crates/typewhisper/src/app.rs:1982-2006` (`copy_last_transcription`), reached from `:1912` (hotkey) and `:1795` (menu); the mechanism in `:892-909`.
- **What is wrong:** `copy_last_transcription` does not look at the phase, and both failure paths call `app.dictation_failed(...)` (1991, 2002), which sets the indicator to `"error"` and starts a 3 s timer that sets it to `"idle"` unless `indicator_generation` changed. During a recording nothing else changes the generation; `level()` and `warning()` do not. `start_recording` avoids this for its own refusal (`:3500-3503`: "Error feedback would replace it and hide it before the text is inserted").
- **Scenario:** a recording runs, the user presses the Copy Last hotkey or menu entry, and the copy fails (the portal session refused or dismissed, a data-control error). The pill shows the error, its timer and waveform stop, and after 3 s it is gone while the recording goes on; the error sound plays into the recording. While transcribing, "Transcribing…" is replaced and hidden the same way.
- **Fix:** in both failure paths, only a toast when `state.phase != Phase::Idle || state.busy`, else `dictation_failed` as now. About 10 lines.
- **Confidence:** high on the mechanism, medium on how often `TextInserter::copy` fails.
- **Visible change:** behaviour of the indicator, no new widget or text.

### 5.2 (bug) Judge a recording that is too short by the time the key was held, not by pre-roll and tail

- **Where:** `crates/typewhisper/src/app.rs:78` (`MIN_SAMPLES`, 0.25 s, "Shorter recordings are treated as accidental presses"), `:3833`; the samples counted come from `crates/tw-platform/src/audio.rs:37` (`TAIL_CHUNKS = 6`), `:43` (`PREROLL = 500 ms`) and `Take::push` and `append` at `:367-393`.
- **What is wrong:** `samples.len() < MIN_SAMPLES` counts the whole buffer. After a stop the recorder adds 7 chunks of 1/30 s, about 233 ms, so a press is too short only with less than about 17 ms of audio before the stop. With "Start speaking right away" the 500 ms pre-roll comes before it, and `Heard::TooShort` cannot happen at all.
- **Scenario:** pre-roll on and "transcribe short or quiet clips" on, as by default, and the user taps the hotkey by accident. About 0.75 s of audio, most of it from before the press, goes to the engine, as `silence::no_speech` gives false under 1 s then. Text the engine returns is pasted; with none, the end is `End::Empty`: a failed recovery recording is kept, with a 12 s "saved to Dictation Recovery" banner, the error sound and a toast, in place of a 3 s "No speech detected".
- **Fix:** in `stop_recording`, `TooShort` when `began.elapsed()` at the stop is under the limit, or let `Recorded` report the length of its head and subtract head and tail. About 10-15 lines and a test.
- **Confidence:** medium. The arithmetic is from the code. What the Mac app counts was not checked, and the first commit already had a tail of 200-300 ms against this limit, so the case without pre-roll may be meant; the case with pre-roll, new in #45, is the clear one. Easy to try on real hardware: tap the hotkey with pre-roll on.
- **Visible change:** no.

### 5.3 (bug) Refuse Paste Last Transcription while the app restarts

- **Where:** `crates/typewhisper/src/app.rs:2010-2017` (`paste_last_transcription`); compare `:3477`, `:1200`; `crates/typewhisper/src/app/discover.rs:139-143`, `:920-924`.
- **What is wrong:** `may_restart` refuses a restart while a text is delivered, and the comment at `discover.rs:922` says "dictation is refused meanwhile, see `restarting`". `start_recording` and `can_transcribe_recovery` ask `discover::restarting`, `paste_last_transcription` does not.
- **Scenario:** after "Restart" on Discover, while the new sandbox starts, the Paste Last hotkey starts a paste and `application.quit()` lands in it: the paste is cut off, and with "Preserve clipboard content" the old clipboard may not come back.
- **Fix:** `|| discover::restarting(app)` in the early return, outside the borrow of `state`. 2-3 lines.
- **Confidence:** high that the guard is missing, low on the effect; the window is well under a second. Fits with 8.2, which guards the other side of the same restart.
- **Visible change:** no.

Looked at and dropped: a second level timer (`app.rs:3654`), which needs a stop and a start within one 33 ms tick and which a pending `DictationEnded` is said to prevent (entry 3.4 found the same mechanism and judged it reachable; settle that before filing 3.4); a transcript of white space only, which the dictation path does not trim and the recovery path does (`:3867` against `:4116-4120`), unreachable as all four plugins trim; `joins_reload` after a `start()` that cleared the model list, which needs a key saved for another engine while a cancelled dictation that began unloaded overlaps; and `ApiKeyGroup::expect_key` (`cloud.rs:141`) leaving `asked` set after a failed plugin start, which "Try Again" recovers.

## 6. Plugin host, protocol, Parakeet and Whisper plugins

Files: `crates/tw-plugin-host/src/lib.rs`, `crates/tw-plugin-protocol/src/lib.rs`, `plugins/parakeet`, `plugins/whisper-cpp`, `packaging/flatpak/whisper-cpp-*.sh`. The stack touches none of them. The main checkout had uncommitted changes to `tw-plugin-host/src/lib.rs` on 2026-11-30 that were not read; 6.2, 6.3 and 6.6 may overlap with them and must be compared before filing.

### 6.1 (bug) Remove partial model files when a download fails

- **Where:** `plugins/whisper-cpp/src/main.rs:331-371`, `plugins/parakeet/src/main.rs:160-218`.
- **What is wrong:** both `download_model` functions delete the `.part` file only on a checksum mismatch. Whisper's read (343), `write_all` (348) and `sync_all` (358) errors leave `.ggml-<id>.bin.part`; Parakeet's read and write errors (172, 177) leave `.parakeet-…tar.bz2.part`, and a failed `unpack(&staging)` (208-210) or `rename` (213) leaves the 487 MB archive and the half-unpacked `.…unpack` folder. Nothing in either plugin removes them later; only a new download of the same model truncates the file. The host's watchdog killing a stalled download (`download_silence`, host `lib.rs:314`) leaves them too.
- **Scenario:** the network drops at 90 % of Whisper `medium`: a hidden 1.4 GB `.ggml-medium.bin.part` stays. The user picks `base`; the part is never reused or deleted. With Parakeet, a disk that fills during unpacking keeps the archive and the staging folder, so the disk stays full.
- **Fix:** remove the `.part`, and Parakeet's staging folder, on every error exit by wrapping the body in an inner function; for the kill, delete stale `.*.part` and `.*.unpack` entries in `models/` when a download starts. About 15-25 lines per plugin, one pull request or two.
- **Confidence:** high on the mechanism. Not verified: whether the app cleans the plugin's data folder elsewhere; no caller of the host does, and the uninstall code was not read.
- **Visible change:** no.

### 6.2 (bug) Take `"error": null` in a plugin's answer as success

- **Where:** `crates/tw-plugin-host/src/lib.rs:599`.
- **What is wrong:** `if let Some(error) = message.get("error")` holds for a JSON `null`, so `{"id":1,"result":{…},"error":null}` becomes `PluginError::Plugin { code: 0, message: "plugin error" }` and the result is dropped.
- **Scenario:** a catalog plugin of a third party whose JSON-RPC library writes an absent error as `null` fails every call from `initialize` on with "plugin error".
- **Fix:** `message.get("error").filter(|e| !e.is_null())` and a test with the fake-plugin helpers. 3 lines and about 15 of test.
- **Confidence:** medium on the mechanism, low on the effect: JSON-RPC 2.0 forbids the member on success and none of the four plugins sends it.
- **Visible change:** no.

### 6.3 (bug) Check the protocol version a plugin answers in `initialize`

- **Where:** `crates/tw-plugin-host/src/lib.rs:449-463`; the contract in `crates/tw-plugin-protocol/src/lib.rs:53`, `:64` ("Host and plugin compare `PROTOCOL_VERSION` in `initialize`").
- **What is wrong:** the plugins compare (`plugins/whisper-cpp/src/main.rs:73`, `plugins/parakeet/src/main.rs:60`), the host never looks at `info["protocolVersion"]` or `info["pluginId"]` and trusts `manifest.json` alone.
- **Scenario:** a package whose manifest says version 1 while its program answers 2, or answers with another plugin's ID, is accepted and fails later with odd request errors instead of "does not run with this version".
- **Fix:** after `initialize`, a `PluginError::Protocol` when `protocolVersion` is there and differs, or `pluginId` is there and is not the manifest's. About 10 lines and a test; the check must allow both to be absent, as the fake plugins of the tests may not send them.
- **Confidence:** medium that doc and code disagree, low effect while there is only version 1.
- **Visible change:** no.

### 6.4 (chore) Switch the vector options off by name in the Whisper build for any CPU

- **Where:** `packaging/flatpak/whisper-cpp-build.sh:27` (`build x86-64` without GGML options), `GGML_NATIVE=OFF` in `packaging/flatpak/com.typewhisper.TypeWhisper.Plugin.Whisper.json`, the fallback in `whisper-cpp-launcher.sh:19-25`.
- **What is wrong:** the base build relies on ggml's CMake defaults giving SSE2 only with `GGML_NATIVE=OFF`. In ggml's `CMakeLists.txt`, as remembered, `GGML_SSE42`, `AVX`, `AVX2`, `FMA`, `F16C` and `BMI2` default to on unless ggml's own native default is off, which it is when cross-compiling or with `SOURCE_DATE_EPOCH` set. So the base build may be SSE2 only because flatpak-builder exports `SOURCE_DATE_EPOCH`.
- **Scenario:** a newer whisper-rs-sys or a changed build environment gives the "any CPU" program AVX2; the launcher sends older CPUs to it, where it dies with SIGILL at the first transcription. CI does not see it: `tools/ci/plugin_smoke.py` calls only `initialize` and `shutdown`, on runners with AVX2.
- **Fix:** `build x86-64 GGML_SSE42=OFF GGML_AVX=OFF GGML_AVX2=OFF GGML_FMA=OFF GGML_F16C=OFF GGML_BMI2=OFF`, one line and a comment.
- **Confidence:** low. Not verified: the CMake file of the vendored whisper.cpp, that flatpak-builder sets `SOURCE_DATE_EPOCH`, and how whisper-rs-sys passes `GGML_*` on. The README says the build has no vector instructions today, so this hardens and fixes nothing present. Check the CMake file first.
- **Visible change:** no.

### 6.5 (bug) Clamp the thread count in the Parakeet plugin as the Whisper plugin does

- **Where:** `plugins/parakeet/src/main.rs:96`, against `plugins/whisper-cpp/src/main.rs:127`.
- **What is wrong:** `params["threads"].as_i64().unwrap_or(4) as i32` passes 0, negative or wrapped values to `num_threads`; Whisper uses `.clamp(1, 64)`.
- **Fix:** `.clamp(1, 64)`, one line.
- **Confidence:** high on the code, no effect today: the app always sends 4 (`crates/typewhisper/src/app.rs:3426`). Only worth filing together with something else in that file, such as 6.1.
- **Visible change:** no.

### 6.6 (bug) Reap the plugin when its watchdog thread cannot be started

- **Where:** `crates/tw-plugin-host/src/lib.rs:429-438`.
- **What is wrong:** the child is spawned, then `Watchdog::start(Arc::clone(&child))?` returns early when the thread cannot be created. There is no `PluginProcess` yet, so its `Drop`, which kills and waits, never runs; the plugin exits at the end of its stdin and stays a zombie.
- **Fix:** kill and wait for the child on that error. About 6 lines.
- **Confidence:** high on the mechanism, very rare (thread limit reached).
- **Visible change:** no.

Not looked into, outside this area: `crates/typewhisper/src/server_profiles.rs:1064` starts the OpenAI Compatible plugin for a connection test without asking `plugin_enabled` in that function; whether the profile editor can be reached for a plugin that is off was not checked.

Read and found sound: `read_frame` (length 0 and more than 16 MiB are refused), the pipes of `transcribe_with` (no plugin writes while PCM arrives, stderr is inherited), the watchdog and `Drop` (no deadlock, no kill of a reused PID, the Flatpak launcher `exec`s), the mapping of `Io`, `Protocol` and `TimedOut` to a restart, the guards against clips under 0.25 s, Parakeet's chunk ranges, and the launcher's CPU feature lists against the build flags.

## 7. Cloud plugins and their shared crates

Files: `plugins/groq`, `plugins/openai-compatible`, `crates/tw-openai-transcription`, `crates/tw-openai-compatible`, `crates/typewhisper/src/server_profiles.rs`, `cloud.rs`, `crates/tw-platform/src/secrets.rs`. All were read in full. No panic on JSON, no leaked key and no mistake in URLs, WAV or multipart was found; none of the entries is a crash or a loss of data. The stack changes only `SecretStore::open()`.

### 7.1 (bug) Show the server's reason for a 429 or 403 instead of "Wait and try again"

- **Where:** `crates/typewhisper/src/cloud.rs:46-47`; `crates/tw-openai-transcription/src/lib.rs:273`; `plugins/openai-compatible/src/failure.rs:160-165`.
- **What is wrong:** `failure::from_status` keeps the server's message as `detail`, and `cloud::explain` uses `with_detail` only for `NETWORK`, `INVALID_REQUEST` and `SERVER`. For `RATE_LIMIT` and `PERMISSION` it gives the fixed "{engine} rate limit reached. Wait and try again." and drops the detail.
- **Scenario:** an OpenAI profile without credit gets a 429 `insufficient_quota` ("You exceeded your current quota, please check your plan and billing details"). The app says to wait, which never helps. The same for a 403 such as "project does not have access to model X".
- **Fix:** with a detail for `RATE_LIMIT` or `PERMISSION`, give the existing "{engine} could not complete the request: {detail}", so no new text is needed. About 10 lines and a test.
- **Confidence:** high on the mechanism, medium on the effect; OpenAI's quota answer is from memory.
- **Visible change:** another existing text in a toast, no new one.

### 7.2 (bug) Pass Groq's own error message to the app as the error detail

- **Where:** `plugins/groq/src/main.rs:227-230`, `:238-241` (`detail: None`); `crates/tw-openai-transcription/src/lib.rs:259-281`.
- **What is wrong:** `ErrorData.detail` is documented as "the service's own words … for the host to show after its text". The OpenAI Compatible plugin fills it, the Groq plugin always sends `None`; the message goes only to stderr.
- **Scenario:** a Groq 400 or 5xx (capacity, audio not supported, a model that was withdrawn) shows "Groq could not complete the request. Check the selected model and try again." without the reason.
- **Fix:** a `detail: Option<String>` in `openai::Error`, set in `status_error` from `error_message(body)` and passed into `ErrorData` in Groq's `reply`; three struct literals in `failure.rs` get the field. About 20 lines. With 7.1 it also gives Groq's 429 a reason.
- **Confidence:** medium. The mechanism is certain; whether it is a bug or an addition is a matter of view.
- **Visible change:** a longer toast text.

### 7.3 (bug) Report a 2xx answer without `text` from Groq as an error, not as "No speech detected"

- **Where:** `crates/tw-openai-transcription/src/lib.rs:333-346` (`value.as_str().unwrap_or_default()`), used by `plugins/groq/src/main.rs:195-200`; the guard exists only in `plugins/openai-compatible/src/batch.rs:131-138`.
- **What is wrong:** `parse_response` turns JSON without a string `text` into an empty transcript. The OpenAI Compatible plugin refuses that before ("one without a `text` string is an error, as on Windows"), Groq does not, and the app shows empty text as "No speech detected" (`app.rs:3746`, `:3757`).
- **Scenario:** Groq or a proxy before it answers 200 with `{"error":…}`, `{}` or `{"text":null}`.
- **Fix:** move the `json["text"].is_string()` check into `openai::parse_response` as `ErrorKind::Server` and shorten `batch::parse_transcript`. About 10 lines and a test.
- **Confidence:** high on the mechanism, low on how often Groq sends such an answer.
- **Visible change:** no.

### 7.4 (bug) Remove a deleted profile's API key also when the keyring was not open

- **Where:** `crates/typewhisper/src/server_profiles.rs:283-299`; compare `save` at `:228-232`; the dialog's text at `:1227`.
- **What is wrong:** `delete` takes `self.secrets.borrow().clone()` and deletes the key only `if let Some(store)`. When `SecretStore::open()` failed as the editor opened, such as after a cancelled unlock prompt, the key is skipped without a retry or a log line. `save` retries (`if missing { self.load_keys().await; }`).
- **Scenario:** the keyring is not there when the editor opens, the user deletes the profile, the dialog says "The profile and its saved API key are removed." The key `api-key.<id>` stays and is handed to the plugin at every later `load_all`.
- **Fix:** `self.load_keys().await` in `delete` when `secrets` is `None`, and a log line when there is still no store. About 6 lines.
- **Confidence:** medium on the mechanism, low on weight: the doc comment accepts "a key that cannot be removed stays in the keyring, unused". Not tried against a keyring.
- **Visible change:** no.

### 7.5 (bug) Retry without `verbose_json` on a 422 as well

- **Where:** `plugins/openai-compatible/src/batch.rs:108-110` (`status == 400 && body.contains("verbose_json")`).
- **What is wrong:** the fall-back to `response_format=json` is for status 400 only. Servers built on FastAPI answer an enum value they do not take with 422 and a body that names `verbose_json`.
- **Fix:** `matches!(status, 400 | 422)` and a test case. About 3 lines.
- **Confidence:** low. No server was checked; it rests on FastAPI's usual validation answer. A real self-hosted server that shows it would make this a good small pull request.
- **Visible change:** no.

### 7.6 (bug) Skip a stored profile with a blank ID instead of giving it a new ID at every read

- **Where:** `crates/tw-openai-compatible/src/profile.rs:369-371`; `plugins/openai-compatible/src/main.rs:88-90`, `:196`.
- **What is wrong:** `Profiles::from_value` does `if profile.id.is_empty() { profile.id = new_profile_id(); }`, and the plugin parses the stored list at every call. The ID it lists in `models` is not the one `transcription.loadModel` looks up ("unknown model"); the app parses for itself and gets a third, so the secret's name does not match either.
- **Scenario:** `settings.json` has a profile with `"id": ""`, from a hand edit or another platform's backup: it shows and can never be loaded.
- **Fix:** skip entries with a blank ID in `from_value`, or let the app give and save an ID once. About 3 lines and a test.
- **Confidence:** medium on the mechanism, low on how likely: a missing `id` defaults to `openai-compatible`, only a blank one does this, and whether the other platforms ever write one is not known. `tw-openai-compatible` reads a shared format; check what the Mac app does with a blank ID before changing it (AGENTS.md, "Shared formats").
- **Visible change:** no.

Not verified and so no entry: `http.rs` and `tw-openai-transcription` leave ureq's redirect handling on. If ureq 3 turns a POST into a GET on 301 and 302 and drops `Authorization`, an `http://` URL that redirects to `https://` passes the connection test and fails the dictation with 405 or 401; `max_redirects(0)` would be about 4 lines. The crate's source was not on disk.

Read and found sound: the key rule (HTTPS or loopback only, also for the WebSocket), `/v1` and Azure deployment URLs, the WAV header and clamping, the order of multipart fields, no language on translate, `supportsTranslation` per model, the realtime session's thread and its end, the upsampler's index arithmetic, the LLM answer's parsing, the plugin timeouts against the host's watchdog, and trimming and replacing secrets.

## 8. Plugin catalog and installer

Files: `crates/tw-plugin-catalog/src`, `crates/typewhisper/src/catalog/`, `app/installer.rs`, `app/discover.rs`, `pages/discover.rs`, `pages/job.rs`, `sandbox.rs`, with `docs/plugin-catalog.md` as the specification. The stack touches none of them.

The download path was read for security first and held: paths in ZIPs (zip-slip, symlinks also when disguised in the central directory, absolute paths, `..`, backslashes, names that are not UTF-8, special mode bits) are refused; the number of entries, the 4 GiB unpacked total and each entry (`take(limit + 1)`) are limited; size and SHA-256 are checked before unpacking; only HTTPS, also after redirects, and only from the release URL prefix; plugin IDs pass `is_folder_name` before they become paths; a failed update keeps the old plugin; `admit` allows one operation per plugin; no panic on a malformed feed was found in `tw-plugin-catalog`.

### 8.1 (bug) Say "could not be saved" when the disk fills up while a plugin is unpacked

- **Where:** `crates/typewhisper/src/catalog/download.rs:272-274`.
- **What is wrong:** `io::copy(&mut (&mut entry).take(limit + 1), &mut out).map_err(|error| damaged(format!("{name:?}: {error}")))` makes every error of the copy a `Problem::Damaged`, also a write error on the output file. Elsewhere file-system errors are `Problem::Disk` (`io_failure`, `set_permissions`, `fetch`), which `job.rs:21` defines as "The file system refused, as when the disk is full."
- **Scenario:** the ZIP (up to 1 GiB) fits into the cache and unpacking (up to 4 GiB) meets a full disk or a quota. The row says "The plugin package is damaged." instead of "The plugin could not be saved."; the user blames the release and tries again instead of making room.
- **Fix:** a small read and write loop in place of `io::copy`, with read errors as `Damaged` and write errors as `Disk`, and a test with a writer that fails. About 15-25 lines.
- **Confidence:** high on the mechanism. Which `ErrorKind` the `zip` crate gives its own read errors is not known, hence the loop and not a match on the kind.
- **Visible change:** another existing text in the row, no new one.

### 8.2 (bug) Refuse "Restart" while a plugin is downloaded, installed or removed

- **Where:** `crates/typewhisper/src/app/discover.rs:141-143` (`may_restart`), `:885-893` (`restart_with_addon`); the state in `app/installer.rs:39-44`.
- **What is wrong:** `may_restart(phase, busy, recovering)` looks at the dictation only, not at `installer.running` and `installer.pending`, so `restart_with_addon` goes on to `application.quit()`.
- **Scenario:** in the Flatpak, plugin A is downloading or waits as `Operation::Install` for the next search, and the user presses "Restart" on the row of an add-on B that was just installed. The app quits, A's download and staged folder are dropped, and the new instance's `store.clean()` deletes them. An uninstall with "also remove data" whose keyring cleanup in `finish_removal` is not done loses the settings and keeps the keys, without the Retry toast.
- **Fix:** an `installer::idle(app)` that wants `running` and `pending` empty, as part of the check, with a toast such as "Restart once the plugin is installed." About 15 lines and one text.
- **Confidence:** medium. The mechanism is certain, users will rarely meet it. Whether the ordinary quit has a guard was not checked.
- **Visible change:** yes, a new toast text: needs a screenshot.

### 8.3 (bug) Show the real date of the plugin list when a reload fails without a cached copy

- **Where:** `crates/typewhisper/src/app/discover.rs:296-304`.
- **What is wrong:** when a load fails without a cache copy and a catalog is in memory, `discover.stale = discover.stale.or(Some(SystemTime::now()))`; the banner "Showing the plugin list from {date}" then has the time of the failure, not of the fetch.
- **Fix:** keep the `SystemTime` of the last `Loaded::Fresh` in `Discover` and use it. About 6 lines.
- **Confidence:** medium on the mechanism, small effect: it needs a cache folder that cannot be used (`Cache::open()` failed, or `cache.write` failed, which `catalog/feed.rs:196-200` only logs).
- **Visible change:** no.

### 8.4 (chore) Unpack the file that was hashed, not the path

- **Where:** `crates/typewhisper/src/catalog/download.rs:94-114` (`fetch`), `:214` (`unpack`).
- **What is wrong:** the SHA-256 is taken over the network stream in `copy_checked`, the file is closed, and `unpack` opens it again by path with `File::open(zip)`; what is unpacked is whatever is at the path then.
- **Fix:** `fetch` opens the file for reading and writing and returns the `File`, `unpack` takes it after a seek to 0. About 15 lines.
- **Confidence:** high on the mechanism, low weight: the folder is private and the Flatpak's cache is per app, so only another process of the same user could swap the file. Hardening.
- **Visible change:** no.

### 8.5 (bug) Fetch a plugin's icon again when it changes

- **Where:** `crates/typewhisper/src/app/discover.rs:996-1000` (`fetch_icon`), `:982` (`icon_path`).
- **What is wrong:** `if let Ok(bytes) = std::fs::read(&path) { return Ok(bytes); }` gives the cached file for ever: no age, no ETag, and files for URLs that left the feed are never deleted, while the feed itself is checked every 5 minutes.
- **Fix:** fetch again when the cached file is older than about 7 days and keep the old bytes on a failure. About 10-15 lines.
- **Confidence:** medium. It may be meant so; the doc only says icons "are cached next to the feed".
- **Visible change:** no.

### 8.6 (chore) Do not panic at the start on an app version with a suffix

- **Where:** `crates/typewhisper/src/app/discover.rs:71`.
- **What is wrong:** `Version::parse(env!("CARGO_PKG_VERSION")).expect("a catalog version")`, and the catalog's `Version` takes 1 to 4 plain numbers only. A workspace version such as `0.2.0-rc.1` makes every build panic when `Discover` is made; `tw_plugin_host::compare_versions` would take it.
- **Fix:** parse the numbers before `-` or `+`, or a unit test that holds `CARGO_PKG_VERSION` to the form. About 5 lines.
- **Confidence:** high on the mechanism; nothing is wrong today (`0.1.0`, `Cargo.toml:6`).
- **Visible change:** no.

Leads that could not be checked, as the crate sources were not on disk: whether `zip` 9.7.3 keeps central-directory entries in a map by name, in which case a name twice is merged before `unpack` and the "each name once" of `docs/plugin-catalog.md:260` and `download.rs:265` is not enforced (no security effect, the SHA fixes the content; the test at `download.rs:642` says it could not build such a ZIP); whether ureq 3.5's `.limit(MAX_FEED_BYTES + 1)` in `catalog/feed.rs:261-267` errors instead of cutting, which would make `FeedError::TooLarge` unreachable over HTTP; and whether `timeout_per_read` in `download.rs:120-126` covers a server that accepts the connection and never sends headers.

Read and found sound: version comparison and no way to a downgrade, `Store::put`, `recover` and `apply`, the generation checks on cancel, ETag and 304 in the feed cache with its write order, and `after_search` after a failed search.

## 9. Interface and translations

Files: `crates/typewhisper/src/window.rs`, `pages/*.rs`, `overlay.rs`, `tray.rs`, `status_menu.rs`, `shell_bridge.rs`, `languages.rs`, `crates/tw-platform/src/i18n.rs`, `po/*.po`. None of the entries is fixed in the stack. The stack adds about 220 lines to each catalog, so the `.po` line numbers below (the `msgstr` lines at `f49764d`) move once it lands; its new texts were not reviewed.

The catalogs were compared with `po/typewhisper.pot` mechanically: 675 entries each, none fuzzy or empty, no mismatch in placeholders, the ellipsis character, the punctuation at the end or line breaks. German was read in full, Spanish only mechanically and for key names. No signal loop, stale switch, missing tooltip or panic was found in the interface code.

### 9.1 (bug) Say "1 model found" when a server lists a single model

- **Where:** `crates/typewhisper/src/server_profiles.rs:1149-1153`.
- **What is wrong:** `tr_with("{count} models found. Choose models and save the profile.", …)` is used for every count above 0. Elsewhere the app has a text of its own for one (`"1 update"`, `"1 installed"`, `"Stopping in 1 second…"`).
- **Scenario:** "Refresh Models" against a server with one model, as LM Studio or a whisper server often has, shows "1 models found.", in German "1 Modelle gefunden."
- **Fix:** a second text for `models.len() == 1`, and its entry in the template and the four catalogs. About 6 lines of Rust and 5 entries.
- **Confidence:** high; not run.
- **Visible change:** yes, a new English text: needs a screenshot.

### 9.2 (bug) German: one word for each interface element

Six groups of entries in `po/de.po` where the same thing has two names. They can go as one pull request or as several; none changes the English interface, so the "No visible UI change" tick does not fit and a German screenshot is not asked for either: say so in the description.

| Lines | Now | Elsewhere in the catalog | Change to |
| --- | --- | --- | --- |
| 352, 471, 555 | "API-Key" | "API-Schlüssel" in about 20 entries; line 476, the text under the card title of 471, says "API-Schlüssel" | "API-Schlüssel" |
| 422, 2618, 2622 | "Diktat-Hotkeys pausiert / fortsetzen / pausieren" | "Tastenkürzel" (page title 1731, "Diktat-Tastenkürzel: {key}" 2602) | "Diktat-Tastenkürzel …" |
| 2156, 2199, 2656, 2664, 2673 | "…" without a space before it | 17 entries with a space ("Ändern …", "Einstellungen …") | add the space |
| 528 | "Auch geladene Modelle, … entfernen" for "downloaded models" | "geladen" means loaded into memory in this app ("Kein Modell geladen") | "Auch heruntergeladene Modelle, …" |
| 1825, 1834 | "Nach oben / unten bewegen" (tooltip) | the same buttons' accessible labels say "verschieben" (1830, 1839, 2181, 2186) | "Nach oben / unten verschieben" |
| 2456 | "Sichern" for "Save" | "speichere das Profil" (2481), "Gespeichert" | "Speichern" |
| 668, 1773, 1781, 2128 | "Desktop" for "the desktop" | "Arbeitsumgebung" in 13 entries | "Arbeitsumgebung"; "Desktop-Portalen" at 489 is a term and stays |

- **Confidence:** high for the first five rows. Medium for "Sichern", which is correct German and only differs, and for "Desktop", which is closest to taste. Which ellipsis form the maintainer wants is their choice; the spaced one is the majority.
- **Why it matters:** line 528 misleads: the checkbox in the Uninstall dialog reads as if only the model in memory were removed.

### 9.3 (bug) Japanese: the status menu has two words each for "dictation" and "hotkey"

- **Where:** `po/ja.po:422`, `:2614`, `:2618`, `:2622` against `:2602`, `:2606`, `:2610`.
- **What is wrong:** "Start/Stop Dictation" is 音声入力を開始/停止 and "Dictation Hotkey: {key}" is 音声入力のショートカットキー, while "Dictation Settings…" is ディクテーションの設定… and "Pause/Resume Dictation Hotkeys" is ディクテーションのホットキーを…. In the whole file 音声入力 is in 33 entries and ディクテーション in 14; ショートカットキー and ホットキー are both used.
- **Fix:** one word per thing; the 3-4 menu lines at least, a full pass is 15-20 lines.
- **Confidence:** medium. The mix is a fact; which word is right needs someone who reads Japanese (the Dictation page's title at 2702 is ディクテーション). Better raised as an issue than sent as a pull request.

### 9.4 (bug) Show the model download's percent in the language's format

- **Where:** `crates/typewhisper/src/pages/dictation.rs:333-334`; the same in `pages/sound.rs:236`, `:249-251`.
- **What is wrong:** `format!("{:.0}%", 100.0 * fraction)` is fixed, while the plugin download in `pages/job.rs:95-98` uses the translated `"{percent}%"`, which is "{percent} %" in German and Spanish.
- **Scenario:** in German the model download on Dictation shows "45%" and a plugin download on Discover "45 %".
- **Fix:** `tr_with("{percent}%", …)` in `show_model` and `width_chars(5)` for the label; the same for the ducking slider's value and accessible text. About 6-10 lines, no new text.
- **Confidence:** medium to high; cosmetic. The 5-character label's layout was not looked at.
- **Visible change:** not in English.

### 9.5 (bug) Escape plugin names in group descriptions that read markup

- **Where:** `crates/typewhisper/src/cloud.rs:108`, `crates/typewhisper/src/pages/spoken_language.rs:295` (texts from `languages.rs:184-187`, `:190-193`).
- **What is wrong:** a plugin's name from its manifest, or a language code it reports, goes into `AdwPreferencesGroup` descriptions, which libadwaita is believed to read as Pango markup. The like place in `pages/discover.rs:396` escapes with `glib::markup_escape_text`, and rows set `use_markup(false)`.
- **Scenario:** a catalog plugin named "Speech & Text" gives a GTK markup warning and a missing hint under "Spoken Language" and "API Key".
- **Fix:** `glib::markup_escape_text` around both. 2-4 lines.
- **Confidence:** low. No plugin name has `&` or `<` today, and that the description reads markup is from memory: check libadwaita's documentation first.
- **Visible change:** no.

Left out because the commit titles on `fix-existing-bugs` suggest they are covered there: tray calls with a malformed body left unanswered (`body.deserialize()?` in `tray.rs`) and focus reports accepted from any sender (`shell_bridge.rs`). Compare before filing.

## 10. GNOME Shell extension, packaging, tools and CI

Files: `gnome-shell-extension/`, `packaging/`, `tools/`, `.github/workflows/`, `README.md`, `tools/README.md`. The stack touches none of the entries below.

### 10.1 (bug) Count translation changes in po/ as visible in the PR description check

- **Where:** `tools/ci/check_pr_description.py:41-43` (`UI_RESOURCES`, `SHIPPED`), `:127`; tests `tools/ci/test_check_pr_description.py:81`, `:97`.
- **What is wrong:** `UI_RESOURCES` (`\.(?:ui|blp|css|svg|po|pot)$`) is applied only to paths that start with one of `SHIPPED = ("crates/", "plugins/", "packaging/", "gnome-shell-extension/")`. The catalogs are in the top-level `po/`, so the `po|pot` part never matches a real file. The tests use `crates/typewhisper/po/de.po`, a path the repository does not have, and so do not show it. The docstring (line 12) says translations count as visible.
- **Scenario:** a pull request changes a visible text that the view-code patterns do not match, such as `n_("Hybrid")` in `hotkeys.rs`, and the `po/*.po` files: the check passes without a screenshot and without the tick. So does a pull request with translations only.
- **Fix:** add `"po/"` to `SHIPPED`, use `po/de.po` in the tests and add a test for a change of `po/` alone. About 5-8 lines.
- **Confidence:** high; the code was read a second time for this entry. Not known: whether the maintainer wants every pull request with a new text to need a screenshot or the tick, which is what the docstring says. It also makes the check stricter for the stack: `pr/02`, `pr/03`, `pr/05` and `pr/07` would then need the tick.
- **Visible change:** no.

### 10.2 (bug) Stop a plugin release at once when the tag does not match the manifest

- **Where:** `.github/workflows/plugin-release.yml:57-73` (prepare step), `:253-259` (publish step).
- **What is wrong:** no workflow sets `shell:`, so `run:` steps use `bash -e {0}` without `pipefail`. The prepare step runs `python3 tools/catalog/plugin_release.py info --tag "$GITHUB_REF_NAME" | tee -a "$GITHUB_OUTPUT"`; the status is `tee`'s, a failing `info` is swallowed and the step goes on to write `publish=true`. The feed step at line 164 sets `set -o pipefail` for the same pattern. At line 253, `tagged=$(git ls-remote … | awk …)` turns a failed `ls-remote` into an empty `tagged`, which skips the "tag points at another commit" guard.
- **Scenario:** the tag `plugin-groq-v0.3.0` is pushed while `plugins/groq/manifest.json` says 0.2.0. `info` exits 1, the job succeeds with empty outputs, both build jobs build the whole app on two architectures and fail late at `flatpak-builder … ""` with an unrelated error. Nothing wrong is published, as `feed` and `publish` need `build`.
- **Fix:** `set -o pipefail` at the top of both steps, or `defaults: run: shell: bash` for the workflow. 2-4 lines.
- **Confidence:** high for the prepare step (GitHub's documented default shell), medium for `ls-remote`, which needs a network failure to matter.
- **Visible change:** no.

### 10.3 (chore) Correct what tools/README.md and the GNOME VM script say about the dev tools

- **Where:** `tools/README.md:27-28`; `tools/vm/start-gnome-session-headless.sh:10`.
- **What is wrong:** the README says `dev/install-dev.sh` installs "a `.desktop` file … and the Parakeet plugin"; the script installs four plugins, the icon and the compiled translations (`tools/dev/install-dev.sh:19-23`, `:55-63`). The VM script's comment names `start-gnome-headless.sh`, which is not in the repository. The README has no word on `tools/i18n`, `tools/licenses`, `tools/ci` and the probes `openai_server.py` and `openai_plugin_check.py`.
- **Fix:** reword the sentence, fix or drop the stale comment, add the missing rows. 5-15 lines. The stack edits `tools/README.md` nearby, so this goes on top of it or before it.
- **Confidence:** high.
- **Visible change:** no.

### 10.4 (bug) Reject unknown arguments in update-crate-licenses.sh, and strip carriage returns portably

- **Where:** `tools/licenses/update-crate-licenses.sh:13`, `:38`.
- **What is wrong:** `[[ ${1:-} == --check ]] && check=true` takes any other argument as write mode, where `update-cargo-sources.sh:19-23` answers with a usage message and exit 2. `sed -e 's/\r$//'` relies on GNU sed reading `\r` as a carriage return; BSD sed is believed to read a literal `r`.
- **Scenario:** `update-crate-licenses.sh --chek` rewrites `packaging/licenses/*.txt` and exits 0 instead of checking.
- **Fix:** a `case` as in the sibling script, and `cr=$(printf '\r')` with `sed -e "s/$cr\$//"`. About 8 lines.
- **Confidence:** high for the argument (small effect), low for sed: BSD sed was not tested, and the script may never run on macOS.
- **Visible change:** no.

### 10.5 (bug) Let the GNOME Shell extension load on GNOME 50, after a test

- **Where:** `gnome-shell-extension/typewhisper@typewhisper.com/metadata.json:5`.
- **What is wrong:** `"shell-version": ["51"]` only, while the README names Ubuntu 26.04 as a build target, which is believed to ship GNOME 50.
- **Scenario:** on GNOME 50 the shell refuses the extension: no indicator, no Esc, no focus reports for terminals.
- **Fix:** add `"50"` after running the extension there once. 1 line.
- **Confidence:** low. Ubuntu's GNOME version is from memory, the APIs used (`Animation.Spinner`, `grab_accelerator` with `IGNORE_AUTOREPEAT`, `Atk.Role`, `addTopChrome`) were not checked on 50, and the list may be 51 on purpose. Needs a machine with GNOME 50.
- **Visible change:** no.

### 10.6 (chore) Keep earlier add-on build folders out of the Flatpak build sources

- **Where:** the `"skip"` list of the `dir` source in the five manifests under `packaging/flatpak/`; the flatpak job in `.github/workflows/ci.yml`; `plugin-release.yml:117`.
- **What is wrong:** the list is `["target", ".flatpak-builder", "build-dir", "repo", ".git"]`, while CI builds into `build-dir-parakeet`, `build-dir-whisper`, `build-dir-groq`, `build-dir-openai-compatible` and the release workflow into `build-dir-addon` and `zips/`. Each later add-on build copies the earlier ones' folders into its source tree: time and disk, the same result.
- **Fix:** add the names to each list, or build under one skipped folder. About 5 lines.
- **Confidence:** low to medium. Size and time were not measured, and whether `skip` takes globs was not checked. Without a measurement it is a `(chore)`, not a `(perf)`.
- **Visible change:** no.

Read and found sound: the extension's `disable()` (both display signals, five D-Bus subscriptions, the name watch, the owned name, both GLib sources, the Esc grab, the panel button and the chrome actor are removed, and late callbacks are guarded), `kwin_script.rs`, the Flatpak permissions (every `--talk-name` has a use, none is missing), the desktop file and metainfo templates, the i18n extractor against the call forms in the code, the other shell scripts, and every path named in README.md, AGENTS.md and docs/.
