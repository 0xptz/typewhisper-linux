## Summary

`copy_last_transcription` reported a failed copy with `dictation_failed`, whatever the app was doing. During a recording that set the indicator to the error and hid it after three seconds while the recording went on, and the error sound played into the recording; during a transcription it replaced "Transcribing…" the same way. While a dictation records, is transcribed or delivers its text, the failure is now a toast only, as `start_recording` already does for its own refusal. The texts are the existing ones.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64 (the plugin crates were not built locally)
- [x] New test `a_dictation_is_under_way_until_its_text_is_delivered`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
