## Summary

A restart from Discover is refused while a text is delivered, and dictation is refused while the restart is under way (`discover::restarting`): `start_recording` and `can_transcribe_recovery` ask for it, `paste_last_transcription` did not. A Paste Last hotkey pressed while the new sandbox starts began a paste that the quit then cut off. It now returns early like the other two.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64 (the plugin crates were not built locally)
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
