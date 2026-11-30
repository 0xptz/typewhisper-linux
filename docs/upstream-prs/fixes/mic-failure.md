## Summary

The capture thread opens the stream, and a failure to open or read it ends the take with the error, which only `Recorder::stop` reported. Nothing looked at it while the dictation ran: the indicator kept showing "Recording" with a flat waveform until the user stopped, and in toggle mode with the silence stop the dictation never ended by itself, as the detector got no samples.

`Recorder::failure()` now tells why the stream ended, and the level timer of the dictation stops a recording whose microphone failed through the same stop as the user's, so the error shows at once and the recovery recording is kept. The comment in `preroll.rs` that claimed this already happened is corrected.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64 (the plugin crates were not built locally)
- [x] New test `a_recorder_tells_that_its_stream_failed`, for a stream of its own and for an open microphone it took over
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
