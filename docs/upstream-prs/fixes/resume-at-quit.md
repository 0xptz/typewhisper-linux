## Summary

After a dictation, `serve` took the paused players out of the set before it awaited the listing and the `Play` calls. A quit in that moment found nothing to resume and returned; the main loop stopped and the calls under way were never sent, so a player stayed paused after the app was gone.

The players now stay in the set while they are resumed, and each leaves it once its `Play` succeeded. A player may get a second `Play` at quit only if the first was sent and it still reports itself paused, which is harmless. Retries and the players resumed later are as before.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings` and `cargo test` for the same three crates on x86_64
- [x] New test `quitting_while_players_resume_resumes_those_still_paused` with a slow fake player
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app: found by reading the code and covered by the tests above.
