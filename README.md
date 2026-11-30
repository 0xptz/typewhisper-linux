# TypeWhisper for Linux

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)

A native Linux app for TypeWhisper: dictate into any app with a global shortcut,
with local or cloud speech models, and transform the text with workflows. It is
written in Rust with GTK 4 and libadwaita and uses the XDG desktop portals, so it
runs on GNOME and KDE Plasma under Wayland and inside Flatpak. In X11 sessions,
such as Cinnamon, MATE and XFCE, it does without the portals and talks to the X
server itself.

**Status: early development.** The app dictates: hold or tap a global shortcut,
speak, and a local speech engine transcribes on the CPU and pastes the text into
the focused app. The engines are NVIDIA Parakeet, the default, and OpenAI Whisper
through whisper.cpp, with the model sizes of the Windows app. There are a few
settings, but no workflows yet. The groundwork comes from a [platform spike](docs/spike-2026-11.md) on GNOME 51 and
Plasma 6.8.

After a dictation, the text is pasted into the focused app, put on the clipboard,
or shown in a window to edit and copy, as in the Windows app. Pasting can be
limited to the field that had the focus when the recording began. Wayland lets no
app give the focus back to another, so when a different field or window has it by
then, the text opens in that window instead.

With "Preserve clipboard content" on, the clipboard holds its previous content
again after the paste, images and other large content up to 32 MB included. An app
that copies an image often offers it in many formats it encodes on request, such as
GTK's BMP, TIFF, ICO, WebP and JPEG copies of a screenshot; once the PNG is read,
those are left out, and when it cannot be read, they are read in its place. A format that cannot be read in full in time is left out as a
whole, so a restored clipboard may lack a rich format, but never holds a damaged one.
While the dictation is on the clipboard for the paste, it carries the hint
`x-kde-passwordManagerHint`, so that clipboard histories such as Klipper, CopyQ and
GPaste do not keep it, as on macOS. Text copied from the app is not marked.
The previous content comes back also when the paste keys fail. When it cannot be
put back, the dictation stays on the clipboard, the text still counts as inserted
and the log says why. Pastes and copies run one after another, so a copy made
during a paste lands after the paste's restore, and through the portals no second
session uses up the one-time approval token or opens the desktop's dialog again.
The app hands the desktop restored content without blocking: a type it has not
read within 5 seconds is given up. Through the portals, a type starts only while
the restore still has those 5 seconds left; a later request gets an error rather
than part of the content.

In X11 sessions, content on the clipboard belongs to the app that put it there and
goes away with it. So when the app quits while it holds the clipboard, after a copy,
after a restore or with the dictated text left there, it hands the content to the
desktop's clipboard manager, as GTK and Qt apps do (on Cinnamon and MATE, the
settings daemon). Quitting in the middle of a paste with "Preserve clipboard content"
on leaves the clipboard empty: the dictation is not meant to stay, and its previous
content was not put back yet.

An X11 paste is over as soon as the app in front has fetched the text, rather
than after a fixed wait, so the next dictation can start at once. With "Preserve
clipboard content" on, the previous content comes back once that app has fetched
nothing more for 150 ms; further fetches put that off up to 400 ms after the
paste keys.

For every dictation the log gets one line with numbers only, such as
`typewhisper: dictation timing: audio=14024 model_wait=0 decode=309 stop_to_text=522 stop_to_end=616`:
the recording's length, the wait for a model that loads again, the engine's time,
and the milliseconds from the end of the recording to the text and to the end of
the dictation. Each model load logs `typewhisper: model load timing: load=<ms>`.
They are worth adding to a report about slow dictations; the log is in the
journal or `~/.xsession-errors`, or on the terminal of `flatpak run`.

On quitting, the app gives back what it changed in other programs: ducked volumes,
paused players, the KWin script and its global shortcuts, and the clipboard as above.
It does so also when it is ended with SIGTERM, SIGINT (Ctrl+C) or SIGHUP, but not
with SIGKILL, which `flatpak kill` sends. A signal it was started to ignore stays
ignored, so the AppImage keeps running under `nohup` after its terminal closes;
`flatpak run` does not pass such a setting on to the app.

Terminals get Ctrl+Shift+V instead of Ctrl+V. The app recognizes them through
AT-SPI and through the app that the desktop reports as focused: the GNOME Shell
extension reports it on GNOME, and on KDE Plasma 6 the app loads a small KWin
script while it runs, and loads it again when KWin restarts or starts after the
app. The Flatpak may not talk to KWin, so on KDE it recognizes only
terminals that show up in AT-SPI. The app takes these reports, and the entries
chosen from the extension's menu, only from the extension and from KWin; any
other program on the session bus is refused. In a Plasma session
(`XDG_CURRENT_DESKTOP` names KDE, or `KDE_FULL_SESSION` is set) the owner of
`org.kde.KWin` counts as KWin. On other desktops that use KWin, such as LXQt,
it counts only when its program is `kwin_x11` or `kwin_wayland` and belongs
to root; a KWin whose program the app may not read gives no reports there.
KWin no longer counts once its script could not be loaded.

The status menu of the macOS menu bar and the Windows tray opens from a button in
GNOME's top bar, which the GNOME Shell extension adds. On other desktops, and on
GNOME while the extension is off, the app shows it from a tray icon
(StatusNotifierItem), as KDE Plasma, XFCE, Cinnamon and GNOME's AppIndicator
extension display it.

As on macOS, a dictation can play a sound when the recording starts, when its
text is in and at an error: one of the app's own sounds, a sound of the desktop's
sound theme, or a file the user added. The start sound plays once the microphone
delivers. An added file is copied into the app's sounds folder, a hidden file
without its leading dots. A saved choice, which may come from another computer,
plays only a sound of that folder or a theme sound by its plain name; one that
names another place, such as `custom:../x.wav`, plays nothing.
While a dictation records, other apps can play more quietly and media players can
pause. Ducking lowers each other app's stream through PulseAudio, as on Windows,
and restores the exact volume afterwards, after a crash on the next start; a
volume the user changed during the recording is kept. Media
pause uses MPRIS, which the Flatpak reaches with `--talk-name=org.mpris.MediaPlayer2.*`.
The Flatpak sandbox does not see the desktop's sound themes, so it offers only the
app's own sounds and the user's files.

Each hotkey of the macOS app is its own global shortcut: hybrid, push-to-talk and
toggle, cancel, and copying or pasting the last transcription. In Wayland
sessions of GNOME and KDE Plasma the desktop assigns the keys. Only hybrid suggests one, Ctrl+Alt+D; the
Hotkeys page shows the keys and opens the desktop's settings for them. Esc cancels a running dictation as on macOS:
on GNOME Shell through the GNOME Shell extension (without it the Cancel hotkey
cancels, since GNOME keeps only the shortcuts of an app's last session, so a
second session for Esc would make it forget the hotkeys), on KDE Plasma through
KGlobalAccel, and on other desktops, Budgie included, through a second portal
session that holds Esc only while the dictation runs. Advanced asks for the
extension only on GNOME Shell and only while the hotkeys are bound, and its
notes on Esc point to the Cancel hotkey only while it has a key; on GNOME
Shell without one, they say to assign it a key. A desktop
that does not send the release of a held hotkey, for example because the lock
screen took the key, costs at most the next press within 3 seconds; changing
the keys in the desktop's settings counts as releasing a held hotkey. Pausing
the hotkeys from the status menu frees their keys until they are resumed. When the desktop closes
the hotkeys' session, as when its portal restarts after an update, the app binds
them again by itself.

X11 sessions, such as Cinnamon, MATE and XFCE, have neither the RemoteDesktop nor
the GlobalShortcuts portal. There the app does without them, in every X11
session, Plasma on X11 and GNOME on Xorg included: it puts the text on
the clipboard itself, presses the paste keys through the XTEST extension and
grabs its keys on the X server, from the first start on, without a setup step.
Hybrid starts with Ctrl+Alt+D. Esc cancels a running dictation through the app's
own grab of Esc, which needs no GNOME Shell extension and also works while a
push-to-talk key is held; if another app holds Esc, Advanced says so. An X11
session always binds every hotkey and remembers its state apart from the
portal's, so a hotkey declined in the desktop's dialog under Wayland still works
under X11, and an X11 login does not make the dialog appear at the next Wayland
one. As the desktop
has no settings for the app's keys, the Hotkeys page records them, as on macOS:
each hotkey can have one or more keys, a click on a key records another in its
place, and a key that another hotkey had moves to the new one. A hotkey with
several keys stays down while any of them is held, and a held key stays its
hotkey when another modifier joins, so holding F9 for push-to-talk and pressing
Shift does not also trigger Shift+F9. A key needs Ctrl,
Alt or Super, except F1 to F24, Insert, Pause and the media keys; Ctrl+V (also
with Shift, Alt or Super) and Shift+Insert stay free for pasting, and the keys
the X server or the window manager keep, such as Ctrl+Alt+F1 or Alt+Tab, are
refused. Modifier keys alone, such as Ctrl+Shift, cannot be a hotkey on X11. A
key that another app grabbed is refused while recording, and a recorded key that
another app took later shows "Taken by another app" with "Try Again". The window manager's own
shortcuts are not seen as taken on Cinnamon, which grabs them through XInput 2:
recording Ctrl+Alt+T there takes it from Cinnamon's terminal shortcut. The keys
are kept in `settings.json` under `x11HotkeyTriggers`, in the XDG shortcuts
format such as `CTRL+ALT+d`, and are not part of sync. The keys follow changes
of the keyboard layout, such as `setxkbmap` or `xmodmap`, and work with Caps Lock,
Num Lock and Scroll Lock on, whichever modifier the layout puts them on. With
several layouts, the key is the one that types the letter in the first layout
that has it, in every layout. How the X11 and AppImage items of November 2026
were decided and done is in [docs/x11-2026-11.md](docs/x11-2026-11.md).

The settings are kept in `typewhisper/settings.json` in the config folder
(`~/.var/app/com.typewhisper.TypeWhisper/config` for the Flatpak), with the
macOS app's key names; plugin settings and server profiles are in the same
file, API keys in the desktop's keyring. Each save writes a temporary file,
syncs it and renames it into place, and a link in place of `settings.json`
is written through, so a link into a dotfiles folder stays. A file that is
not valid JSON, for example after a hand edit, is moved aside as
`settings.json.broken-<yyyymmddThhmmssZ>` and the app starts on the default
settings and says so in its window; behind a link, the target is copied
there and emptied, so the link stays. A file the app cannot read, for want
of permission or through a disk error, is never replaced: the app runs on
the defaults and every change says it could not be saved, until the file can
be read again. Then only the changes that were kept are laid over it; one
the app undid because it could not be saved is not. Lists and maps, such as
the server profiles, the microphone priority, the terminal apps and the X11
hotkeys' keys, would replace the file's whole list, so a change to them is
not saved while the file cannot be read; once it can be, a list the file
holds can only be changed after a restart. While the settings in use are
such stand-ins, recovery recordings are kept as with Never until a
retention is picked, also at later starts while a
`settings.json.broken-<time>` lies next to the settings file, so a default
of 30 days deletes nothing the user chose to keep longer; Recovery shows the
default then, so that picking Never saves it. A broken ducking journal is kept the same way as
`ducking.json.broken-<time>` in the state folder.

## Layout

| Path | Contents |
| --- | --- |
| `crates/typewhisper` | The GTK 4 and libadwaita app, the indicator overlay on KDE Plasma and other compositors with wlr-layer-shell, the tray icon, and the KWin script that reports the focused app |
| `crates/tw-platform` | Desktop services: microphone capture, sounds, audio ducking and media pause, global shortcuts, pasting through the portals, and in X11 sessions the clipboard, pasting through XTEST and key grabs; plugin secrets in the desktop's keyring |
| `crates/tw-formats` | Formats shared with the macOS, Windows and iOS apps, with conformance tests against fixtures written by the Mac app |
| `crates/tw-plugin-protocol` | Wire protocol between the app and plugin processes |
| `crates/tw-plugin-host` | Finds installed plugins, starts them and calls them |
| `crates/tw-openai-transcription` | Speech to text over OpenAI-style `/audio/transcriptions` endpoints, shared by the cloud plugins |
| `crates/tw-openai-compatible` | Server profiles of the OpenAI-compatible engine and the rules its requests follow, shared by the app and the plugin |
| `plugins/parakeet` | NVIDIA Parakeet through sherpa-onnx, as a plugin process |
| `plugins/whisper-cpp` | OpenAI Whisper through whisper.cpp, as a plugin process |
| `plugins/groq` | Groq's hosted Whisper models, as a plugin process |
| `plugins/openai-compatible` | Any server with OpenAI's API (LM Studio, Ollama, vLLM, OpenAI, Azure): transcription in batch or over the Realtime WebSocket, and language models |
| `gnome-shell-extension` | Indicator overlay, status menu and focused-app reporting on GNOME |
| `packaging` | Flatpak manifest, desktop file, AppStream metadata |
| `tools` | Headless VM sessions, probes for portal and X11 behaviour, Flatpak helpers, the AppImage build |

## Translations

The app uses the system language. Besides English it speaks German, Spanish,
Japanese and Simplified Chinese, the languages of the macOS app. The texts are
gettext catalogs in `po/`, with the English text as the message ID. After adding
or changing a text in the code, run

```sh
tools/i18n/update-translations.py path/to/typewhisper-mac/TypeWhisper/Resources/Localizable.xcstrings
```

It adds the new texts to every catalog, takes the macOS app's translation where
the English text is the same, and lists the texts that still need one. CI fails
while a translation is missing. The desktop file and the AppStream metadata are
templates in `packaging/` (`*.in`); the script reads their texts with `xgettext`,
which needs the AppStream ITS rules that Linux distributions install with
AppStream. `tools/dev/install-dev.sh` and the Flatpak build compile the catalogs
and write the translated desktop file and metadata with `msgfmt`.

## Plugins

Every plugin is its own executable with a `manifest.json`. The app starts it and
talks to it over stdin and stdout (see `crates/tw-plugin-protocol`). A plugin
crash cannot take the app down. Plugins will come from the in-app catalog, as
Flatpak extensions (`com.typewhisper.TypeWhisper.Plugin.*`) and as `.deb`/`.rpm`
packages.

The app looks for plugins in the folders of `$TYPEWHISPER_PLUGIN_PATH`
(colon-separated, for development), then in its own plugin folder, then in
the Flatpak add-ons and in `/usr/lib/typewhisper/plugins` and
`/usr/local/lib/typewhisper/plugins`. It passes over a plugin whose
`manifest.json` cannot be read, whose ID is not 1 to 128 letters, digits,
dots, hyphens and underscores starting and ending with a letter or digit,
that speaks another protocol version, whose executable lies outside its
folder, whose `minHostVersion` is newer than the app, or whose
`architectures` lack this computer's processor (`x64`, `arm64`, or Rust's
name for any other, such as `riscv64`). Of the copies of a plugin left, the
highest version runs, and on a tie a system copy, so a newer copy that
cannot run never hides an older one that can. Every copy passed over is
logged; a plugin with no copy that runs, and a broken manifest outside the
system folders, are listed under Plugins That Cannot Run on Discover
Plugins, with the reason. When no speech engine runs, the app points there
only if one of those plugins is a speech engine, or has a manifest that does
not say what it is; otherwise it asks for a speech engine to be installed.

Each plugin runs in a process group of its own. A plugin that does not answer
in time, or that is still running a moment after the app asked it to shut
down, is stopped with its whole group, so a wrapper script that starts the
engine without `exec`, and any helper the plugin started, are stopped too. A
plugin that leaves its group with `setsid` is not. Pressing Ctrl+C in the
terminal that started the app no longer reaches the plugins directly; they
end when the app quits and their input closes. A plugin starts with SIGTTOU
ignored, so that its log lines reach a terminal set to `stty tostop` instead
of stopping it in the background.

A transcription may take 30 seconds plus the length of its audio before the
app stops the plugin; a local engine such as Whisper may ask for more. The
cloud plugins give up earlier, so that they report a slow server in their
own words: a batch request after 25 seconds plus the audio, and a Realtime
session after 12 seconds to open, counted from the name lookup to the
server's acknowledgement, and 10 seconds plus the audio for the final
transcript. A Realtime session it gives up on is closed at once, without
sending the audio still waiting for a slow connection.

A plugin that needs settings, such as the API key of a cloud service, gets them
from the app over the same connection and stores nothing itself. The app keeps
the keys in the desktop's keyring: GNOME Keyring or KWallet through the Secret
Service, and inside Flatpak a keyring file that the Secret portal unlocks.

## Build

Fedora:

```sh
sudo dnf install gcc gcc-c++ cargo rust gettext cmake clang-devel gtk4-devel gtk4-layer-shell-devel libadwaita-devel pulseaudio-libs-devel
cargo build --workspace
cargo test --workspace
cargo run -p typewhisper
```

Ubuntu 26.04: install `build-essential gettext cmake libclang-dev libgtk-4-dev libgtk4-layer-shell-dev libadwaita-1-dev libpulse-dev`
and Rust through rustup.

The Whisper plugin compiles whisper.cpp from source with CMake, and bindgen reads
its header with libclang. The build optimizes for the CPU it runs on.

To dictate with a development build, install it for your user first:

```sh
tools/dev/install-dev.sh
target/release/typewhisper
```

The script builds the release, installs a `.desktop` file that points at it and
copies the Parakeet, Whisper, Groq and OpenAI-compatible plugins to
`~/.local/share/typewhisper/plugins`. The desktop portals refuse an app ID
without a matching `.desktop` file. In the window, set up the hotkeys (an X11
session binds them by itself), allow
typing (on GNOME, switch on "Allow Remote Interaction" in the dialog) and
download the speech model. Under Engine, pick Whisper and one of its models to
dictate with it instead of Parakeet, or Groq with your Groq API key. For a
server with OpenAI's API, such as LM Studio, Ollama or vLLM, add a profile
under OpenAI Compatible, then pick OpenAI Compatible and the profile under
Engine.

AppImage, with all four plugins inside, built in an Ubuntu 26.04 container
through Docker or Podman (or with `--host` on a system with the dependencies above):

```sh
tools/appimage/build-appimage.sh
target/appimage/TypeWhisper-*.AppImage
```

GTK 4 and libadwaita are inside, but glibc is not, so it runs only on
distributions whose glibc is at least as new as Ubuntu 26.04's (2.43). Ubuntu
24.04 and Linux Mint 22 (glibc 2.39) cannot start it; use the Flatpak there. On its first start it writes `~/.local/share/applications/com.typewhisper.TypeWhisper.desktop`
pointing at itself, which the portals need, unless another installation already
has that file.

Launch at Login follows the AppImage too. AppImageUpdate writes a new version
next to the old file, and Gear Lever moves the file when it integrates it, so
each start points the login entry at the running AppImage when the entry
started another AppImage or a program that is gone. Starting an older
AppImage once therefore takes the entry back. An entry that started a
distribution's package or a development build that is still there stays as
it is. Until the next start, a removed AppImage fails to start at login, and
the switch reads off. Gear Lever's updates and `appimageupdatetool -O` replace
the file in place and keep the path. The entry has no `TryExec`: the KDE
portal keeps the keys of a file it rewrites, so the Flatpak's entry would
inherit it and stop starting once the AppImage was gone. A login entry that
is a link, as GNU Stow makes, stays a link; the file it points at changes.
When that file cannot be written, as with home-manager's links into the Nix
store, turning Launch at Login on replaces the link with a file, and starts
leave such a link alone.

Flatpak:

```sh
flatpak-builder --user --install --force-clean build-dir packaging/flatpak/com.typewhisper.TypeWhisper.json
flatpak-builder --user --install --force-clean build-dir packaging/flatpak/com.typewhisper.TypeWhisper.Plugin.Parakeet.json
flatpak run com.typewhisper.TypeWhisper
```

The app defines the extension point `com.typewhisper.TypeWhisper.Plugin`, and each
engine is an add-on of its own, mounted under `/app/plugins/<name>`. The app brings
none along, so install at least one. The second command builds Parakeet that way;
it needs the app installed first. The other add-ons build the same way from their
manifests in `packaging/flatpak/`:

| Add-on | Engine |
| --- | --- |
| `com.typewhisper.TypeWhisper.Plugin.Parakeet` | NVIDIA Parakeet, on this computer |
| `com.typewhisper.TypeWhisper.Plugin.Whisper` | Whisper through whisper.cpp, on this computer |
| `com.typewhisper.TypeWhisper.Plugin.Groq` | Groq's cloud |
| `com.typewhisper.TypeWhisper.Plugin.OpenAICompatible` | A server with OpenAI's API, such as LM Studio |

An add-on runs with the app's permissions, so the cloud engines use its network
access and keep their API keys in its keyring. A Flatpak build cannot tune
whisper.cpp for the CPU it later runs on, and without that whisper.cpp has no
vector instructions on x86_64. So the Whisper add-on carries two builds per architecture, one for any CPU
and one for x86-64-v3 or ARMv8.2 with dot products and half-precision arithmetic,
and its executable is a script that starts the one the CPU runs. The SDK has no
libclang, so it uses the bindings that the whisper-rs-sys crate ships.

The builds have no network access, as on Flathub. flatpak-builder downloads every
source beforehand and checks its hash. Cargo takes the crates from
`packaging/flatpak/cargo-sources.json`, so after every change to `Cargo.lock` run
`tools/flatpak/update-cargo-sources.sh` and commit the result; CI fails while the
file is out of date. The same goes for the license notices of the Rust crates in
`packaging/licenses/`, which the Flatpaks install: `tools/licenses/update-crate-licenses.sh`
writes them with cargo-about 0.9.3. The Parakeet add-on builds ONNX Runtime, sherpa-onnx and
their C++ libraries from source. github.com/microsoft/onnxruntime returns 404, so the ONNX
Runtime source comes from the matching release on
[TypeWhisper/onnxruntime](https://github.com/TypeWhisper/onnxruntime), a
`git archive` of the upstream release commit. Its CMake dependencies are sources
under `mirror/`, where ONNX Runtime looks for local copies before it downloads
anything; when ONNX Runtime changes version, take them from its `cmake/deps.txt`.
The build joins ONNX Runtime's static libraries into one `libonnxruntime.a`, the
library the sherpa-onnx crate links.

## Related

- [TypeWhisper for macOS](https://github.com/TypeWhisper/typewhisper-mac)
- [TypeWhisper for Windows](https://github.com/TypeWhisper/typewhisper-win)

## License

GPLv3, see [LICENSE](LICENSE). Commercial licensing: [LICENSE-COMMERCIAL.md](LICENSE-COMMERCIAL.md).
Trademark policy: [TRADEMARK.md](TRADEMARK.md).
