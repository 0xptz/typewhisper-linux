## Summary

The OpenAI Compatible plugin asks for `verbose_json` and falls back to `json` when the server answers 400 and names `verbose_json`. Servers built on FastAPI refuse a value they do not take with 422, so there the request failed without the fall-back. Both statuses now count.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, and `cargo clippy --all-targets --locked -- -D warnings` and `cargo test` for `tw-openai-transcription`, `tw-openai-compatible`, `tw-plugin-groq` and `tw-plugin-openai-compatible` on x86_64
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not tried against a server; it rests on FastAPI's usual validation answer.
