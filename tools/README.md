# Tools

`vm/` starts complete desktop sessions without a display inside a VM, so portals,
settings daemons and dialogs behave as on a real desktop:

- `start-gnome-session-headless.sh`: GNOME Shell on a virtual monitor through `gnome-session`.
- `start-plasma-headless.sh`: KWin on a virtual output through Plasma's systemd units.

`desktop-probes/` are Python (PyGObject) scripts that exercise the portals TypeWhisper
uses and drive the session for tests:

| Script | Purpose |
| --- | --- |
| `global_shortcuts.py` | Bind a shortcut, log `Activated` and `Deactivated` |
| `insert_text.py` | Paste or type text through the RemoteDesktop and Clipboard portals |
| `target_app.py` | GTK 4 text view that logs what arrives; every start opens its own window |
| `layer_overlay.py` | Indicator as a layer-shell surface (KDE, wlroots) |
| `fake_app_shell_bridge.py` | App side of the GNOME Shell extension protocol |
| `plugin_host.py` | Install a plugin ZIP and run one transcription |
| `atspi_tool.py`, `atspi_press.py` | Read the accessibility tree, press dialog buttons |
| `mutter_keys.py`, `portal_keys.py` | Simulate keys on GNOME and through the portal |
| `screenshot.py` | Screenshot through the Screenshot portal |
| `feed_mic.py` | Play a WAV file into a virtual microphone (a PipeWire pipe source) in real time; never waits for a reader, and drops what the pipe has no room for |
| `x11_keys.py` | X11: press key combinations through XTEST, in the hotkeys' format (`CTRL+ALT+t`, `--hold 2 F9`); host `python3 -I`, needs only libX11 and libXtst |
| `x11_clipboard.py` | X11: the clipboard's owner and each target's size and whether it came by INCR, the owner of `CLIPBOARD_MANAGER`, or hold an image as GTK 3 apps do (`targets`, `manager`, `own-image <file>`; host `python3 -I`, needs python-xlib, and PyGObject with GTK 3 for `own-image`) |

`dev/install-dev.sh` installs a development build for the current user: a `.desktop`
file pointing at the build, which the portals need, and the Parakeet plugin.

`flatpak/update-cargo-sources.sh` writes `packaging/flatpak/cargo-sources.json` from
`Cargo.lock` with `flatpak-cargo-generator.py`, so the Flatpak builds get every crate
without network access. `--check` fails if the file does not match the lockfile.

`catalog/plugin_release.py` packs a plugin's Flatpak add-on as the ZIP of the plugin
catalog and writes its entry into `plugins-v1.json`; `catalog/test-plugin-zip.sh` starts a
ZIP in the bare GNOME runtime. The release workflow runs both, see
[docs/plugin-releases.md](../docs/plugin-releases.md).

Results of the first run are in [docs/spike-2026-11.md](../docs/spike-2026-11.md).

`appimage/build-appimage.sh` builds the AppImage in a container from `appimage/Dockerfile`
with linuxdeploy and its GTK plugin. `appimage/apprun-hook.sh` runs at every start: it
points the app at the bundled plugins and writes the `.desktop` file the portals need.
The autostart entry of Launch at Login is the app's job: it follows the running
AppImage at every start.
