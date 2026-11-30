# Sending the work upstream as small pull requests, November 2026

This records how the work from the branches `x11compatiblity` and `fix-existing-bugs` was prepared for TypeWhisper/typewhisper-linux on 2026-11-30: the maintainer's rules and what the repository enforces, the stack of pull request branches, what was checked and what was not, what the user has to do by hand, and how to go on after each merge. The single fixes found beside the stack, with their state and the order of filing, are in [pr-candidates-2026-11.md](pr-candidates-2026-11.md).

Remotes: `origin` is TypeWhisper/typewhisper-linux, `0xptz` is the user's fork. Upstream `main` was `f49764d` (#52) when the stack was built and moved to `7c52d44` (#53, `.deb` and `.rpm` packages) the same evening; the stack and all fix branches were rebased on it, and the table below has the commits after that.

## The maintainer's rules and what enforces them

From the maintainer's answer of 2026-11-30:

- Rebase on the current `main` first; inserting (`insert.rs`, `paste_key.rs`), hotkeys and output changed a lot. About 45 pull requests had gone in.
- Several small pull requests rather than one large one.
- The title starts with `(feature)`, `(bug)` or `(chore)`; visible changes need screenshots in English, dark mode. The template and CI check that.
- Sign the CLA once; the check in the pull request links to it.
- Feedback from real hardware (x86, real microphones, Bluetooth) is wanted, as the maintainer tests only in VMs on ARM. Everything is built for Wayland on GNOME and KDE so far; X11 has no path of its own on `main`.

What the repository does with that:

| Rule | Where | Effect |
| --- | --- | --- |
| Title prefix | `tools/ci/check_pr_description.py`, run by `.github/workflows/pr-description.yml` | fails without `(feature)`, `(bug)`, `(perf)` or `(chore)` and a space |
| Screenshots | the same script | fails when "visible" files change and the description has neither media nor a ticked `- [x] No visible UI change`. Visible are `.ui`, `.blp`, `.css`, `.svg`, `.po`, `.pot` under `crates/`, `plugins/`, `packaging/`, `gnome-shell-extension/`, and changed lines in `crates/typewhisper/**.rs` or the extension's `.js` that build widgets. `po/` at the top level is not counted (entry 10.1 of the candidates) |
| `(perf)` | the same script | needs a table with a measured number |
| One open pull request | `.github/workflows/pr-guard.yml` | an author who is not `OWNER`, `MEMBER`, `COLLABORATOR` or `CONTRIBUTOR` and not on the allowlist may have one open pull request; a second one fails and gets a comment. After the first merge the author is a `CONTRIBUTOR` |
| CLA | a check on the pull request | signed by the author in person |
| Build | `.github/workflows/ci.yml` | scripts and packaging (shellcheck, ruff, tool tests, translations, Flatpak cargo sources, extension lint, JSON, desktop file, AppStream), Rust on x86_64 and aarch64 (fmt, clippy `-D warnings`, tests, crate license notices), Flatpak builds of the app and four add-ons on both architectures |

So "several small pull requests" means one after the other until the first is merged.

No AI attribution goes into commits or pull requests of this repository: no `Co-Authored-By` trailer and no "Generated with" line.

## The stack

Eleven branches, each one commit on top of the one before, the first on `origin/main`. The commit subject is the pull request title. They live in the worktree `/home/free/typewhisper-linux-pr`.

| # | Branch | Commit | Title | Files, lines | Description check without media |
| --- | --- | --- | --- | --- | --- |
| 1 | `pr/01-dbus-proxy` | `b4f3873` | (bug) Connect to D-Bus through xdg-dbus-proxy older than 0.1.6 | 9, +453 −9 | passes |
| 2 | `pr/02-x11-paste-hotkeys` | `5d2e586` | (feature) Paste and take hotkeys in X11 sessions | 10, +1468 −18 | passes |
| 3 | `pr/03-x11-keymap` | `0515cab` | (bug) Follow keymap changes and the real lock modifiers in X11 hotkey grabs | 2, +912 −187 | passes |
| 4 | `pr/04-x11-clipboard` | `cff0e7a` | (feature) Keep large clipboard content on X11 and hand it to the clipboard manager on quit | 8, +1962 −203 | needs screenshots or the tick (`app.rs`) |
| 5 | `pr/05-signals` | `8668a07` | (bug) Quit cleanly on SIGTERM, SIGINT and SIGHUP | 8, +110 | passes |
| 6 | `pr/06-x11-record-hotkeys` | `ad084fd` | (feature) Record hotkeys in X11 sessions | 19, +4023 −279 | needs screenshots (Hotkeys page, recorder, Advanced) |
| 7 | `pr/07-appimage` | `d0fe07f` | (chore) Build an AppImage with all four plugins | 6, +302 −2 | passes |
| 8 | `pr/08-autostart` | `a1460da` | (bug) Keep Launch at Login on the running AppImage | 9, +1063 −69 | needs screenshots or the tick (`app/general.rs`) |
| 9 | `pr/09-broken-files` | `e940300` | (bug) Keep every broken ducking journal and log a broken hotkeys file | 6, +242 −56 | needs screenshots or the tick (`app.rs`) |
| 10 | `pr/10-settings` | `fdddb67` | (bug) Never write over a settings file the app could not read | 12, +880 −82 | needs screenshots (the notice toast in `window.rs`) |
| 11 | `pr/11-docs` | `6316c5e` | (chore) Record how the X11 and AppImage work was decided | 2, +567 −1 | passes |

Which commits of the old branches went where:

- 1: `1283f2d`.
- 2: `d9945c8` and the X11 part of `df46b1a`.
- 3: `e9f9f89`.
- 4: `b54b701`, `b5e7b04`, `b6d4c15`, `363ab29` and the clipboard part of `b5c1b35` (`data_control.rs`, `insert.rs`, `x11.rs`).
- 5: `8c5e65c` and the signal part of `b5c1b35` (`tw-platform/Cargo.toml`, `lib.rs`, `app.rs`).
- 6: `20a3ba5`, `7a708c6`, `a031661` and `e2dc6dd` without its AppImage files.
- 7: `35c0d8c`, the AppImage part of `df46b1a` (`tools/appimage`, `executable()` in `lib.rs`), the AppImage files of `e2dc6dd`, and `93281a9`.
- 8: `770fee2`, `02cbf9b`, `c9bab35`.
- 9: `b4f3949`, `9d5dfe8`.
- 10: `d425e30`, `c547289`.
- 11: `docs/x11-2026-11.md` as of `c547289`, taken out of every other commit (`c9eb858`, `eaf35d3`, `4037b98` and the doc hunks of nine more), and the README's link to it.

Decisions in the order:

- The D-Bus proxy fix is first: it is small, has no visible change, and is a failure from real hardware (Linux Mint 22.3, xdg-dbus-proxy 0.1.5), which the maintainer asked for.
- The X11 path comes before the AppImage, as the maintainer welcomed X11 by name and did not mention an AppImage (deb and rpm packages are being built upstream). Launch at Login (8) depends on the AppImage's `executable()` and stays behind it.
- `pr/06` is about 4000 lines and not small. It was not split further: the recorder goes through `x11.rs`, `hotkeys.rs`, `keys.rs`, `key_recorder.rs` and the Hotkeys page. If the maintainer asks, the split has to be done by hand.
- `pr/11` is a working record with details of the user's machine; it can be left out.
- Three README sentences were moved to fit the order: the `nohup` sentence and the glibc paragraph are in 7, the link to the X11 record in 11.

Other branches in the worktree, kept as references:

| Branch | Commit | What |
| --- | --- | --- |
| `backup/pre-rebase-2026-11-30` | `bb8301a` | the old `fix-existing-bugs` at `c547289` plus a snapshot of what was uncommitted there then (the settings follow-up, see below) |
| `pr/integration-verified` | `94282a7` | the 26 commits rebased on `f49764d` in their old order, with generated files regenerated; the stack's tip has the same tree apart from nothing (checked with `git diff`) |
| `pr/ordered` | `d1c834b` | the same commits split by path and reordered, without generated files; the stack's snapshots were taken from it |

## How the rebase was done

The 26 commits of `fix-existing-bugs` (to `c547289`) were rebased on `f49764d`. Upstream had changed 52 files with about 17 400 lines since the merge base `5742a8d`; 16 files were changed on both sides.

Generated files were never merged: `po/*`, `Cargo.lock`, `packaging/flatpak/cargo-sources.json` and `packaging/licenses/*` were taken from upstream at every conflict and regenerated for each branch (see the tools below).

Conflicts solved by hand:

- `crates/typewhisper/Cargo.toml`: upstream's `ureq`, `zip`, `sha2` and the `[features]` table, and this work's `glib-unix`; both kept, the dependency before the table.
- `crates/tw-platform/src/settings.rs`: upstream added `PLUGIN_ENABLED`, `HOST_PLUGIN_SETTINGS`, a `set_plugin_value` that puts the old value back when the file cannot be written, and `remove_plugin_values`; this work blocks saving while the file could not be read and keeps the keys changed meanwhile. Both are kept: the two functions now change values through `put` and put them back through `put` when the save fails, so the bookkeeping of touched keys stays right. This is the one place where two designs met; it deserves a look by the user.
- `crates/typewhisper/src/app.rs`: upstream's `installer::start(&app)` and this work's settings notice at the same place in `startup`; both kept.
- `README.md`: four conflicts from the reordering, solved as described under the stack.

Checked after the rebase for meaning, not only for conflicts: no new upstream code opens a D-Bus connection of its own past `tw_platform::bus` (a search for `Connection::session`, `connection::Builder` and the like), and the whole tree compiles and passes its tests.

## What was checked for each branch, and what was not

For each of the eleven branches, on x86_64 in the SDK of the installed Flatpak:

- `cargo fmt --all --check`
- `cargo clippy -p tw-platform -p typewhisper --all-targets --locked -- -D warnings`
- `cargo test -p tw-platform -p typewhisper --locked`: from 134 and 321 tests on `pr/01` to 187 and 328 on `pr/10` and `pr/11`; 18 X11 tests that need a display are ignored
- `tools/i18n/update-translations.py --check` (no text without a translation in the four catalogs)
- `tools/flatpak/update-cargo-sources.sh --check`
- `tools/licenses/update-crate-licenses.sh --check` with cargo-about 0.9.3
- `ruff check --isolated --select E9,F tools`, the unit tests in `tools/ci` and `tools/i18n`
- `git diff --check` against the branch before

Not checked here, so CI is the first to see it:

- clippy and tests of the plugin crates (`cargo test --workspace`): Whisper and Parakeet need whisper.cpp and sherpa-onnx built, and the disk had 2 to 4 GB free
- shellcheck (not installed), which matters for `pr/07`; `93281a9` was written for it
- the lint of the GNOME Shell extension (no Node), which the stack does not touch
- the Flatpak builds on both architectures, and anything on aarch64
- `security.yml` (dependency review, `cargo audit`) and CodeQL; the stack adds `x11rb`, `x11rb-protocol`, `gethostname`, `glib-unix`, `glib-unix-sys`
- none of the rebased branches was run as an app. The X11 work ran on Linux Mint 22.3 Cinnamon before the rebase, as `docs/x11-2026-11.md` records

A workflow of a first-time contributor may also wait for the maintainer's approval before it runs.

## Moved to upstream #53

`tools/restack.sh` rebased the eleven branches on `7c52d44`, one after the other, with the generated files regenerated and every check of the list above run again for each; `tools/repair.sh` does the same from a given branch on. One conflict, in the README's layout table (`pr/06`), solved by hand. Three checks were ended from outside while they ran (a `flatpak kill` of the app's ID) and left `pr/07` without its regenerated files; they were repeated, and the script now amends nothing unless the tests finished. The old tips are kept as `old/<branch>`. The fork's `dbus-proxy-before-0.1.6` was updated to the rebased `pr/01`.

## The other session's series, taken over

`fix-existing-bugs` was reported done on 2026-11-30: 29 commits after `c547289`. The branch is based on upstream `5742a8d` (#47), and upstream gained #48 to #53 since, so a replay here stopped at "Skip plugins that cannot run here, and say why", which is what upstream's `Incompatible` listing now does. That session then rebased its commits itself, in its own worktree `/home/free/typewhisper-linux-takeover` (branch `takeover/fix-existing-bugs`, tip `bfbce22`, on the then `pr/10-settings`):

- "Skip plugins that cannot run here" shrank to "Skip plugins whose ID is no folder name, and put pre-releases first": what upstream has was left out (host version, architecture and protocol checks, the list on Discover, its texts); `is_valid_plugin_id`, `plugin_folder_name` in `plugin_data_path` and `compare_versions` with pre-releases stay. A manifest with such an ID is skipped with a log line and is not listed as `Incompatible`; the maintainer may want it listed.
- "Blame a plugin that cannot run only when it is a speech engine" fell away with the part it corrected.
- Its changes to `docs/x11-2026-11.md` were left out there and come with the docs branch, which takes the file as `fix-existing-bugs` has it.
- New: "Bind the hotkeys again when the desktop closes their session" (candidate 2.1), not tried against a real portal, as Cinnamon has no GlobalShortcuts.
- Its README sentences applied without conflict and were not read against the README text of #49 to #53.
- It checked on that base: fmt, clippy and tests for the whole workspace (tw-platform 210, app 353, plugin host 23), 33 X11 tests against the real display, translations, cargo sources, licenses, shellcheck, ruff, tool tests. Not the Flatpak build.

Here the 29 commits were reordered by topic without a conflict (`pr/takeover-ordered`, the same tree as its tip), the settings follow-up was folded into `pr/10-settings`, and twelve branches were cut with `tools/assemble2.sh` from `tools/groups2.txt`. Each was regenerated and passed, for the first time for the whole workspace: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` (with `WHISPER_DONT_GENERATE_BINDINGS=1`, `GGML_NATIVE=OFF`, `GGML_CCACHE=OFF`), translations, cargo sources, licenses, ruff and the tool tests. The translations of its new texts were added to `tools/compendium/`.

| # | Branch | Commit | Title | Files, lines | Description check without media |
| --- | --- | --- | --- | --- | --- |
| 10 | `pr/10-settings` | `d037b09` | (bug) Never write over a settings file the app could not read (with "Refuse lists built on settings the app could not read") | 14, +1132 −112 | needs screenshots (the notice in `window.rs`) |
| 11 | `pr/11-shell-bridge-tray` | `6fe97b8` | (bug) Accept shell bridge calls only from the extension and KWin, and refuse malformed tray calls | 6, +257 −50 | flagged (`shell_bridge.rs`, `tray.rs`); likely the tick |
| 12 | `pr/12-portal-paste` | `0981b63` | (bug) Restore the clipboard after a failed portal paste and run pastes one at a time | 2, +351 −52 | passes |
| 13 | `pr/13-plugin-processes` | `552263c` | (bug) Stop a plugin together with every process it started | 6, +349 −23 | passes |
| 14 | `pr/14-realtime-limit` | `14167d2` | (bug) Open a Realtime session within the host's time limit | 6, +285 −53 | passes |
| 15 | `pr/15-kwin-script` | `75fbc1b` | (bug) Load the KWin script into every KWin that owns its name | 5, +1184 −85 | flagged (`kwin_script.rs`); likely the tick |
| 16 | `pr/16-portal-hotkeys` | `c720a16` | (bug) Bind the hotkeys again when the desktop closes their session or loses a release | 12, +787 −80 | flagged (`hotkeys.rs`, `pages/advanced.rs`); Advanced changes a text |
| 17 | `pr/17-sound-paths` | `0a6f1cb` | (bug) Keep custom and theme sounds inside their folders | 3, +173 −13 | flagged (`sounds.rs`) |
| 18 | `pr/18-parakeet-threads` | `cb66cb4` | (bug) Bound the Parakeet thread count like whisper.cpp's | 1, +1 −1 | passes |
| 19 | `pr/19-test-tools` | `39dfcb9` | (chore) Check the test plugin host's manifest and give every test target its own window | 4, +48 −10 | passes |
| 20 | `pr/20-timing-line` | `8f9bca6` | (chore) Log one timing line per dictation | 4, +101 −7 | flagged (`timing.rs`); likely the tick |
| 21 | `pr/21-x11-paste-end` | `1725b44` | (perf) End X11 pastes once the app in front fetched the text | 3, +186 −21 | needs the measurement table; the numbers are in the commit message |
| 22 | `pr/22-ptyxis` | `2f28cb7` | (bug) Recognize Ptyxis from Flathub as a terminal | 1, +2 | flagged (`terminals.rs`); the tick |
| 23 | `pr/23-docs` | `69a1885` | (chore) Record how the X11 and AppImage work was decided | 2, +654 −1 | passes |

The docs branch moved from 11 to 23; rows 10 and 11 of the first table are replaced by this one. "Flagged" means the script saw a line that looks like view code; whether something visible changes has to be judged for each before ticking. Descriptions for 11 to 23 are not written yet; the commit messages (`msg-<branch>.txt` in the notes folder) hold their content.

What meets what: `pr/16` changes `hear_hotkeys` and `bind_hotkeys` and so conflicts with `fix/resume-empty-list`; `pr/17` and `fix/sound-stream-ended` change `sound.rs`; `pr/18` is entry 6.5; `pr/12` covers 1.1 and 1.2; `pr/22` is 1.3; `pr/16` is 2.1. `pr/21` and `pr/20` change `stop_recording`, as `fix/short-press` and `fix/preroll-forget` do.

## State of pull request 1

- Pushed to the fork as `dbus-proxy-before-0.1.6`, now at `b4f3873`; rebased on `7c52d44`.
- Title: `(bug) Connect to D-Bus through xdg-dbus-proxy older than 0.1.6`.
- Description: `/home/free/typewhisper-linux-pr-notes/01-dbus-proxy.md`; it passes `check_pr_description.py`. "No visible UI change" is ticked; "Ran the app on GNOME and/or KDE Plasma" is left open, with the sentence that it was found on Linux Mint 22.3 Cinnamon with xdg-dbus-proxy 0.1.5 and not run on GNOME or KDE.
- A link that opens the pull request with title and description filled in: `/home/free/typewhisper-linux-pr-notes/01-open-pr-url.txt`.
- Not opened: this machine has no `gh` and no token, the Chrome connection is not set up, and installing `gh` was refused by the permission check.

By hand, by the user:

1. Open the link while signed in to GitHub and press "Create pull request".
2. Sign the CLA through the check in the pull request.
3. Tick "Ran the app" only after running that build.

To let an assistant open and watch pull requests later: install `gh` and sign in once (`gh auth login`), or connect the Chrome extension.

## After a merge

Upstream squashes, so a merged branch is one new commit on `main`.

1. `git fetch origin`.
2. Rebase the next branch on `origin/main`, without the commit that was merged: `git rebase --onto origin/main pr/<merged> pr/<next>`. Take `po/*`, `Cargo.lock`, `cargo-sources.json` and `packaging/licenses/*` from `origin/main` at any conflict and regenerate them afterwards.
3. Regenerate and check as listed above (`tools/assemble.sh` shows the steps; it builds from the snapshots in `groups.txt`, which hold for `f49764d` only, so after `main` moved the rebase is the way and the script the reference).
4. Write the description from `.github/pull_request_template.md`, run `PR_TITLE=… PR_BODY="$(cat file)" python3 tools/ci/check_pr_description.py --base origin/main`, add screenshots where the table above asks for them.
5. Push to the fork and open the pull request; then the same for the branch after it.

Still to be worked in before 9 and 10 go out: the commits made on `fix-existing-bugs` after `c547289` (14 by the evening of 2026-11-30, at `d700b07`: tray, shell bridge, clipboard, plugin processes, realtime, KWin script) and the settings follow-up "Refuse to save a list that was built on stand-in settings", which exists as `bb8301a` on `backup/pre-rebase-2026-11-30` and which the other session commits on its branch itself. They are taken over only when that session reports its series done; see "Who works where" in the candidates.

Screenshots: English, dark mode, attached to the description, never committed. None exists yet.

## Tools

In `/home/free/typewhisper-linux-pr-notes/tools`:

| File | What it does |
| --- | --- |
| `sdk.sh '<command>'` | runs a command in `/home/free/typewhisper-linux-pr` inside `flatpak run --devel com.typewhisper.TypeWhisper`, which has the Rust SDK extension and `/app/lib/libgtk4-layer-shell`, so the app crate links and its tests run. Cargo's registry is shared from `/home/free/typewhisper-linux/target/cargo-home`; cargo-about and a venv with pipx and ruff are in the worktree's `target/` |
| `sdk-fix.sh <dir> '<command>'` | the same for any worktree under `/home/free/tw-fix`, building into `/dev/shm/tw-target` (needs `--device=shm`), for when the disk is full |
| `po.sh` | takes `po/` from `origin/main`, runs `tools/i18n/update-translations.py`, fills new texts from the old branch's catalogs in `compendium/` with `msgmerge -C`, runs the tool again and checks |
| `assemble.sh N` | builds stack branch N from its snapshot in `groups.txt` on the branch before, regenerates the generated files, runs every check and commits |
| `verify-fix.sh <name>` | formats, lints and tests a fix worktree, after `cargo clean -p` for the workspace crates |
| `cont.sh`, `pick.py` | continue a rebase with generated files taken from upstream; choose a side of conflict blocks in a file |
| `groups.txt`, `readme-*.patch`, `compendium/` | the stack's snapshots and titles, the moved README sentences, the catalogs of the old branch |

Beside them: `msg-NN-*.txt` (the commit messages of the stack), `01-dbus-proxy.md`, `01-open-pr-url.txt` and `fixes/<name>.md` (descriptions of the fourteen fix branches).

Things learned about this machine:

- There is no Rust on the host. `org.gnome.Sdk//51` alone lacks gtk4-layer-shell; the installed app's Flatpak with `--devel` has it.
- Several worktrees that build into one `CARGO_TARGET_DIR` share artifacts for the workspace crates, and cargo takes another worktree's binary for fresh when the sources here are older. Test counts that do not change between branches show it. `cargo clean -p <workspace crates>` before each run avoids it.
- Builds inside the app's Flatpak show in `flatpak ps` and end when something runs `flatpak kill com.typewhisper.TypeWhisper`, as the other session's tests do; one check of `pr/10` ended that way and was run again.
- The root disk had 2 to 4 GB free the whole day; `target/ws` of the main checkout is the other session's cache (about 7 GB) and is not to be touched.

## What went wrong on the way

- The rebase was first started in `/home/free/typewhisper-linux`, after committing what was uncommitted there, while another session was working in that checkout. The user pointed it out. The rebase was aborted, the branch put back to `c547289` with the same uncommitted changes (compared byte for byte with the snapshot), the other session was told, and all later work went into the separate worktree. Checks that session started in those minutes may have seen wrong files.
- The first check of the fourteen fix branches reported stale test results for the reason given under the tools; it was noticed by the test counts and repeated with a forced rebuild.

## Search for further candidates

Ten read-only searches, one per area of upstream `main` at `f49764d`, gave 52 entries; nine of the strongest were read against the code a second time. Fourteen are implemented as `fix/<name>` branches. All of it, with the agreed split of files between the two sessions and the order of filing, is in [pr-candidates-2026-11.md](pr-candidates-2026-11.md).
