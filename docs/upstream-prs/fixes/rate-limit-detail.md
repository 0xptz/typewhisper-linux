## Summary

`cloud::explain` used the service's own words only for network, invalid-request and server errors. For a rate limit it said "{engine} rate limit reached. Wait and try again." and for a refused permission "This {engine} key does not have permission for the request.", and dropped the detail. An account without credit is refused with 429 as well ("You exceeded your current quota, please check your plan and billing details"), and waiting never helps there.

With a detail, both now show the existing "{engine} could not complete the request: {detail}"; without one, the texts are as before. No text is new: the catalogs change only in their source references.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64 (the plugin crates were not built locally)
- [x] New test `passes_on_the_servers_reason_for_a_refusal`; the existing test also covers both kinds without a detail
- [x] `tools/i18n/update-translations.py --check`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
