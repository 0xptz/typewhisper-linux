## Summary

The Whisper and Parakeet plugins download a model into a hidden partial file and removed it only when size or checksum did not match. A read, write or sync error left it, as did the host ending a stalled download: a network drop at 90 % of a 1.4 GB Whisper model left that file for good unless the same model was downloaded again. Parakeet also left its archive of about 487 MB and the half-unpacked staging folder when unpacking or the final rename failed.

Both plugins now remove their partial data on every failed download and, before a download starts, what earlier attempts left. Only names the plugin itself creates are removed: `.ggml-<id>.bin.part` for the known models, and Parakeet's one archive and one staging folder.

## Related issue

None.

## Screenshots

- [x] No visible UI change

## Test plan

- [x] `cargo fmt --all --check`, `cargo clippy --all-targets --locked -- -D warnings` and `cargo test` for `tw-plugin-whisper-cpp` (with `WHISPER_DONT_GENERATE_BINDINGS=1`, `GGML_NATIVE=OFF`) and `tw-plugin-parakeet` on x86_64
- [x] New tests `removes_only_the_partial_files_of_its_models` and `removes_only_its_own_leftovers`
- [ ] Ran the app on GNOME and/or KDE Plasma (name the desktop and version)

Not run as an app; no download was interrupted by hand.
