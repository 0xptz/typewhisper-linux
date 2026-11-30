## Summary

"Restart" on Discover looked only at the dictation before it quit the app. With another plugin downloading or waiting to be installed, the restart dropped the download and its staged folder, and the next start cleaned them away; an uninstall whose keyring cleanup was not done lost the settings and kept the keys. The restart is now refused with a toast while a plugin operation runs or waits: "A plugin is being installed or removed. Restart once that is done.", translated in the four catalogs.

Not closed here: an operation that starts between the press and the quit.

## Related issue

None.

## Screenshots

- [ ] No visible UI change

SCREENSHOT NEEDED: the toast on Discover after pressing Restart while a plugin downloads, English, dark mode.

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [x] New test `is_idle_only_while_nothing_runs_or_waits`
- [x] `tools/i18n/update-translations.py --check`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
