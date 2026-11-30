## Summary

The write loop of `play_now` took `stream.writable_size().unwrap_or(0)` and never looked at the stream's state, as the drain loop after it does. When the stream failed after it was ready, as when the audio server restarts, the size stayed 0 and the thread polled every 20 ms until the 15 s limit, then said the audio server did not answer in time. The same happened when less than one frame was left to write, which a WAV file with a cut data chunk gives.

The loop now ends with "the stream ended unexpectedly" when the stream is no longer ready, like the drain loop, and stops when less than a frame is left.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
