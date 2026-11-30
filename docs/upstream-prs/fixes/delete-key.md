## Summary

Deleting a server profile removed its key only when the keyring had been opened with the editor. After a cancelled unlock prompt there was no store, the key was skipped without a word, and the dialog still said "The profile and its saved API key are removed." Deleting now tries the keyring again, as saving does, and logs when the key may have stayed.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app and not tried against a keyring.
