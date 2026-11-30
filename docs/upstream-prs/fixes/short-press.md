## Summary

A recording under a quarter of a second counts as an accidental press. The check counted the samples of the whole buffer, but the recorder adds a tail of about 230 ms after the stop and, with "Start speaking right away", 500 ms of pre-roll before the start. So with pre-roll no recording was ever too short: a tap sent about 0.75 s of mostly earlier audio to the engine, and what came back was pasted, or a failed recovery recording was kept with its banner and error sound.

The time between start and stop now decides. A buffer under a quarter of a second is still too short as well, so nothing that was refused before goes to the engine now.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [x] New test `a_tap_is_too_short_whatever_the_recorder_added`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
