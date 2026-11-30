## Summary

The workflows run their steps with `bash -e` without `pipefail`. "Name the release" pipes `plugin_release.py info` into `tee`, so a failing `info`, as when the pushed tag names another version than `manifest.json`, was hidden: the job went on with empty outputs, both architectures built the whole app and failed late at `flatpak-builder` with an unrelated error. "Publish the release" read a failed `git ls-remote` as "no such tag" and skipped its guard against a tag on another commit. Both steps now set `pipefail`, as the feed step already does. Nothing wrong could be published before either, as `feed` and `publish` need `build`.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] The workflow file parses as YAML; the workflow itself was not run
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

No program code changes.
