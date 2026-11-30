## Summary

`unpack` mapped every error of `io::copy` to `Problem::Damaged`, also a write error on the output file. A full disk or a quota during unpacking (up to 4 GiB) therefore read "The plugin package is damaged.", and the user would blame the release and try again instead of making room. `copy_entry` now reads and writes itself: a read error of the ZIP entry is `Damaged` as before, a write error goes through `io_failure` and is `Problem::Disk`, "The plugin could not be saved." The size guard and the length check are unchanged.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64 (the plugin crates were not built locally)
- [x] New test `tells_a_full_disk_from_a_damaged_entry` with a failing writer and a failing reader
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
