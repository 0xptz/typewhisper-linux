## Summary

The pause is kept in the settings file and the list of bound hotkeys in `hotkeys.json` in the state folder, so one can be there without the other. The "Resume" button then bound `stored.bound`, an empty list: the bind succeeded, an empty list was stored, and GNOME, which stores exactly the list a session binds, forgot every key. The status menu's entry was disabled for the same case, while Home says to resume there.

`resume_list()` now gives the setup list when nothing is stored, so the button and the menu both set up again, with the desktop's dialog as at the first start.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64 (the plugin crates were not built locally)
- [x] New test `a_pause_without_its_list_sets_up_again`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
