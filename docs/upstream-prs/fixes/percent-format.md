## Summary

The model download on Dictation and the ducking slider on Sound wrote their percent with a fixed `{:.0}%`, while a plugin download uses the translated "{percent}%", which is "{percent} %" in German and Spanish. So German showed "45%" in one place and "45 %" in the other. Both now use the translated text; the label of the model download is one character wider for it. The model download rounds down now, as the plugin download does, so it shows 100 % only when it is done. No text is new.

## Related issue

None.

## Screenshots

- [x] No visible UI change

The English interface is the same; German and Spanish get the space before the percent sign.

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [x] `tools/i18n/update-translations.py --check`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
