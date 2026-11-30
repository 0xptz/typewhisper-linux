## Summary

`PluginProcess::request` took any `error` member of an answer for an error, also a JSON `null`, which some JSON-RPC libraries write for an absent error. Such an answer became `PluginError::Plugin { code: 0, message: "plugin error" }` and its result was dropped, so a plugin written with such a library would fail every call from `initialize` on. A null error is now ignored. None of the four plugins in this repository sends one.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64 (the plugin crates were not built locally)
- [x] New test `takes_a_null_error_as_success` with a fake plugin
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
