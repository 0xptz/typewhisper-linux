## Summary

Fifteen German translations named a thing differently from the rest of the catalog, some of them side by side in the same card or menu:

- "API-Key" in three entries, "API-Schlüssel" in all others (the card "API-Key erforderlich" has "API-Schlüssel" in its own text).
- "Diktat-Hotkeys pausiert / fortsetzen / pausieren", while the page and the status menu say "Tastenkürzel".
- Five entries had no space before "…" where fourteen have one.
- "Also remove downloaded models, …" was "Auch geladene Modelle, …"; "geladen" means loaded into memory elsewhere, so the Uninstall dialog read as if only the model in memory were removed. Now "heruntergeladene".
- "Move Up" and "Move Down" were "bewegen" in the tooltip and "verschieben" in the same buttons' accessible labels.
- "Save" was "Sichern", the only one beside "speichern" and "Gespeichert".

Only `msgstr` lines of `po/de.po` change.

## Related issue

None.

## Screenshots

- [ ] No visible UI change

Only German texts change; the English interface is the same, so there is no English screenshot to show.

## Test plan

- [x] `tools/i18n/update-translations.py --check`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

No program code changes.
