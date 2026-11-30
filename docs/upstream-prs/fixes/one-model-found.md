## Summary

After "Refresh Models", the profile editor used "{count} models found. Choose models and save the profile." for every count, so a server with one model, as LM Studio or a whisper server often has, read "1 models found." There is now a text for one, "1 model found. Choose it and save the profile.", as for "1 update" and "1 installed", with its translations in the four catalogs.

## Related issue

None.

## Screenshots

- [ ] No visible UI change

SCREENSHOT NEEDED: the profile editor after "Refresh Models" against a server with one model, English, dark mode.

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64 (the plugin crates were not built locally)
- [x] `tools/i18n/update-translations.py --check`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
