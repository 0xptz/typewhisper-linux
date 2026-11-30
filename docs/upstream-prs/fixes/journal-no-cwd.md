## Summary

Without a state folder the ducking journal fell back to the relative path `ducking.json`, in whatever folder the app was started from. A later start elsewhere did not find it, so volumes a crash left lowered were not restored, and a stray file stayed behind. `Ducker::start` now takes an optional path; without one nothing is lowered, which is what a journal that cannot be saved already meant, and the reason is logged.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
