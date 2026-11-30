# Build environment for tools/appimage/build-appimage.sh. Building the app needs
# GTK 4.18 and libadwaita 1.8, which older distributions such as Ubuntu 24.04 and
# Linux Mint 22 lack. The AppImage bundles both, but links against this image's
# glibc (2.43), so it does not run on those older distributions either.
FROM ubuntu:26.04

ARG DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential ca-certificates cmake curl file gettext git libclang-dev \
      libgtk-4-dev libgtk4-layer-shell-dev libadwaita-1-dev libpulse-dev \
      librsvg2-common pkg-config python3 squashfs-tools xz-utils \
    && rm -rf /var/lib/apt/lists/*

# Rust through rustup, readable for the unprivileged user the build runs as.
ENV RUSTUP_HOME=/opt/rustup PATH=/opt/cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs | CARGO_HOME=/opt/cargo sh -s -- -y --no-modify-path \
      --profile minimal --default-toolchain 1.95.0 \
    && chmod -R a+rX /opt/rustup /opt/cargo
