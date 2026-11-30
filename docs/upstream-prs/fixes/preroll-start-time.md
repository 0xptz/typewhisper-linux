## Summary

The watchdog of the microphone kept open calls a stream stalled after one second without audio. Until the first chunk arrives that second counted from before the stream connected, so a stream that needs longer to start, as a Bluetooth headset does while it switches to its headset profile, was closed at the first check, reopened with the back-off and closed again until the app gave up: "Faster Bluetooth start" then did nothing and the headset switched profiles four times.

A stream now has five seconds for its first chunk; once audio flows, the limit of one second holds as before.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [x] New test `a_stream_gets_longer_for_its_first_chunk`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app, and not measured with a Bluetooth headset: how long real headsets take is the open question.
