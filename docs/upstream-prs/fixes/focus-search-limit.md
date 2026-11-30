## Summary

`focused_object_in` tested `SEARCH_LIMIT` only between levels, so one level with tens of thousands of showing children, such as a large flat list, was asked in full with that many `GetState` and `GetChildren` calls before every paste, against the limit's doc ("so that a huge window cannot stall the insertion"). A level is now cut to what is left of the limit before it is counted and asked.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64 (the plugin crates were not built locally)
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
