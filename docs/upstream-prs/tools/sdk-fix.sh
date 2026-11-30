#!/bin/bash
# Run a command in the app's Flatpak with the SDK (has /app/lib/libgtk4-layer-shell and Rust).
exec flatpak run --devel --device=shm --share=network --socket=x11 \
  --filesystem=/home/free/typewhisper-linux-pr --filesystem=/home/free/tw-fix \
  --filesystem=/home/free/typewhisper-linux/target/cargo-home \
  --filesystem=/home/free/typewhisper-linux/target/fakepc:ro \
  --env=CARGO_HOME=/home/free/typewhisper-linux/target/cargo-home \
  --env=PKG_CONFIG_PATH=/home/free/typewhisper-linux/target/fakepc \
  --env=CARGO_INCREMENTAL=0 --env=CARGO_TARGET_DIR=/dev/shm/tw-target --env=CARGO_PROFILE_DEV_DEBUG=0 --env=CARGO_PROFILE_TEST_DEBUG=0 \
  --env=PATH=/home/free/typewhisper-linux-pr/target/tools-root/bin:/home/free/typewhisper-linux-pr/target/venv/bin:/usr/lib/sdk/rust-stable/bin:/app/bin:/usr/bin \
  --command=sh com.typewhisper.TypeWhisper -c "cd $1 && $2"
