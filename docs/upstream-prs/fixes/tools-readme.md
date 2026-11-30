## Summary

`tools/README.md` said `dev/install-dev.sh` installs the Parakeet plugin; it installs all four plugins, the icon and the compiled translations. The README now also lists `i18n/`, `licenses/`, `ci/` and the probes `openai_server.py` and `openai_plugin_check.py`, each from its script's own header. A comment in `vm/start-gnome-session-headless.sh` named a script that is not in the repository.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `bash -n tools/vm/start-gnome-session-headless.sh`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

No program code changes.
