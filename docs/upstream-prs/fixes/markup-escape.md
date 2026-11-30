## Summary

A plugin's name from its manifest, and a language code a plugin reports, went unescaped into the descriptions of two preference groups, which libadwaita reads as Pango markup. A plugin from the catalog named "Speech & Text" would give a markup warning and an empty hint under API Key and Spoken Language. Both are escaped now, as the Discover page already does for its texts. The other descriptions, rows, toasts and banners of the app were looked at: they hold the app's own texts or have markup off.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
