## Summary

The plugin protocol has `ErrorData.detail` for the service's own words, which the app shows after its text. The OpenAI Compatible plugin fills it; the Groq plugin always sent none and only printed the message to stderr, so a refused request showed "Groq could not complete the request. Check the selected model and try again." without the reason. The shared `openai::Error` now carries the message of a status error, and the Groq plugin passes it on.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, and `cargo clippy --all-targets --locked -- -D warnings` and `cargo test` for `tw-openai-transcription`, `tw-openai-compatible`, `tw-plugin-groq` and `tw-plugin-openai-compatible` on x86_64
- [x] The status test checks the detail for every status; Groq's rejected-key test checks it arrives
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
