## Summary

`Discover::new` parsed the app's own version with the catalog's `Version`, which takes one to four plain numbers, and panicked otherwise. A workspace version such as `0.2.0-rc.1` would have made every start panic. Only the numbers before `-` or `+` are parsed now; a version that still cannot be read counts as the lowest and is logged, so the page offers no plugin that asks for a newer app. Nothing is wrong with today's `0.1.0`.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [x] New test `reads_the_apps_version_without_its_suffix`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
