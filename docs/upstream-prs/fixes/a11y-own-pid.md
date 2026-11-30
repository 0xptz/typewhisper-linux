## Summary

`focused_object` told the app's own windows by comparing `std::process::id()` with the PID the accessibility bus reports for the focused object's connection. Inside Flatpak the app has a PID namespace of its own, so its PID is a small sandbox number while the bus reports the host's, and the two never matched: a TypeWhisper window other than the main one, such as the review window, counted as a foreign text field, against the module's doc.

The connection now asks the bus once for the PID of its own unique name and compares with that; when the call fails it falls back to `std::process::id()`.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
