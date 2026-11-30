## Summary

`update-crate-licenses.sh` took anything but `--check` for write mode, so a mistyped `--chek` rewrote `packaging/licenses/*.txt` and exited 0 instead of checking. It now answers an unknown argument with a usage line and exit 2, as `update-cargo-sources.sh` does. The carriage returns of license files are removed with a real carriage return in the pattern, as not every sed reads `\r` as one.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `bash -n tools/licenses/update-crate-licenses.sh`; the script itself was not run
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

No program code changes.
