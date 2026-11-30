## Summary

`fetch` checked a plugin ZIP's SHA-256 over the download stream and closed the file; `unpack` opened it again by path. What was unpacked was whatever lay at the path then, not necessarily the bytes that were checked. The folder is private, so this hardens and closes no known hole. `fetch` now returns the open file, rewound, and `unpack` reads from it.

This builds on the pull request that tells a full disk from a damaged entry, which changes the same function.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
