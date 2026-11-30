## Summary

`stop_recording` called `preroll::recorded` whenever `Heard::from_recording` returned `Ok`, which includes `Ok(Err(Heard::TooShort))` and `Ok(Err(Heard::Silent))`: a stream that delivered nothing. The back-off of a microphone kept open that had given up was reset all the same, and the open, fail and back-off cycle ran again after every dead dictation, switching a Bluetooth headset's profile each time with "Faster Bluetooth start". It now counts only a dictation whose audio goes on to the engine, as the doc of `preroll::recorded` says.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64 (the plugin crates were not built locally)
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
