## Summary

`check_pr_description.py` counts translations as visible (`UI_RESOURCES` has `po` and `pot`), but only looked at paths under `crates/`, `plugins/`, `packaging/` and `gnome-shell-extension/`. The catalogs are in the top-level `po/`, so that part never matched a real file, and a pull request that changes a text and its translations passed without a screenshot or the tick. The tests used `crates/typewhisper/po/de.po`, a path the repository does not have. `po/` now counts, and the tests use the real paths; `po/LINGUAS` stays out.

This makes the check stricter: a pull request that only regenerates the catalogs needs the tick. The docstring says the same check runs in the macOS repository; that copy is not touched here.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `python3 -m unittest discover -s tools/ci -p 'test_*.py'` (13 tests)
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

No program code changes.
