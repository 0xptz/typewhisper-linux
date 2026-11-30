## Summary

`parse_response` turned an answer without a `text` string into an empty transcript, which the app shows as "No speech detected". The OpenAI Compatible plugin refused such an answer itself; the Groq plugin did not, so a 200 with `{"error": …}`, `{}` or `{"text": null}` read as silence. The shared function now refuses it as a server error, and the OpenAI Compatible plugin keeps its own message for it. An empty text still means no speech.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, and `cargo clippy --all-targets --locked -- -D warnings` and `cargo test` for `tw-openai-transcription`, `tw-openai-compatible`, `tw-plugin-groq` and `tw-plugin-openai-compatible` on x86_64
- [x] New tests `refuses_an_answer_without_a_text` and `reports_an_answer_without_text_as_a_server_error`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
