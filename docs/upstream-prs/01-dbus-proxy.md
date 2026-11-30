## Summary

Inside Flatpak the app reaches the session bus through xdg-dbus-proxy. zbus 6 sends the whole D-Bus handshake at once (`AUTH`, `NEGOTIATE_UNIX_FD`, `BEGIN` and the `Hello` call) and dropped its xdg-dbus-proxy workarounds. xdg-dbus-proxy before 0.1.6, which Ubuntu 24.04 and Linux Mint 22 ship, reads what follows `BEGIN` as a message when it arrives before the proxy has answered, and drops the connection ("Invalid message header read"). On such a system the Flatpak showed "No connection to the desktop" and had no tray icon.

- `tw_platform::bus` connects over a socket of its own that holds back `BEGIN` until the bus has answered the commands before it. zbus still does the handshake itself, `Hello` included. Addresses that are not unix sockets go to zbus unchanged.
- The portal connection, the tray, the accessibility bus and the keyring use it. The keyring asks the Secret portal for its key over that connection too, because oo7 would otherwise use ashpd's own session connection.
- The indicator overlay checks for a Wayland display before it asks gtk-layer-shell, which logged a CRITICAL on X11.

This is the first of a series of small pull requests from real hardware (x86_64, Linux Mint 22.3 Cinnamon on X11); the X11 paste and hotkey path follows separately.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper --all-targets --locked -- -D warnings` and `cargo test -p tw-platform -p typewhisper --locked` on x86_64 (the two crates this changes; the plugin crates were not built locally)
- [x] New unit tests in `bus.rs`: address parsing, finding `BEGIN`, and that `BEGIN` waits for the answers
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Found on Linux Mint 22.3 Cinnamon (X11) with the Flatpak and xdg-dbus-proxy 0.1.5. Not run on GNOME or KDE Plasma.
