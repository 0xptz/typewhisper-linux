## Summary

`PluginProcess::start_with` spawned the plugin and returned early when the watchdog's thread could not be created. No `PluginProcess` existed yet, so nothing killed or waited for the child: it ended with its stdin and stayed a zombie until the app quit. The child is now killed and waited for before the error is returned.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64 (the plugin crates were not built locally)
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
