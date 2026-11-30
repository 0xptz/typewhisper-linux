## Summary

When loading the plugin list failed, no cached copy was there and a list was already in memory, the banner "Showing the plugin list from {date}" took the time of the failure. It now takes the time the server last gave or confirmed that list. A list that came only from the copy read at the start still has no known date and falls back as before.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [x] New test `dates_a_kept_catalog_from_when_it_was_fetched`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
