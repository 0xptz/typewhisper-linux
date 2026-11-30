#!/usr/bin/env bash
# Builds TypeWhisper as an AppImage, with the Parakeet, Whisper, Groq and
# OpenAI-compatible plugins inside, into target/appimage/.
#
#   tools/appimage/build-appimage.sh          build in a container (Docker or Podman)
#   tools/appimage/build-appimage.sh --host   build on this system, which needs the
#                                             build dependencies of the README
#
# The app needs GTK 4.18 and libadwaita 1.8 to build, so the container is
# Ubuntu 26.04 (tools/appimage/Dockerfile). The AppImage bundles GTK and
# libadwaita, but not glibc, so it runs only on systems whose glibc is at least
# as new as Ubuntu 26.04's (2.43); Ubuntu 24.04 and Linux Mint 22 (2.39) cannot
# start it.
set -euo pipefail

repo="$(cd "$(dirname "$0")/../.." && pwd)"
out="$repo/target/appimage"
image=typewhisper-appimage-build

if [[ ${1:-} != --host && ${1:-} != --inside ]]; then
  engine=$(command -v podman || command -v docker || true)
  [[ -n $engine ]] || { echo "Neither podman nor docker found; install one or use --host." >&2; exit 1; }
  "$engine" build -t "$image" -f "$repo/tools/appimage/Dockerfile" "$repo/tools/appimage"
  mkdir -p "$out"
  user_args=(--user "$(id -u):$(id -g)")
  [[ $(basename "$engine") == podman ]] && user_args=(--userns=keep-id)
  exec "$engine" run --rm "${user_args[@]}" \
    -v "$repo:/src:z" -w /src -e HOME=/src/target/appimage/home \
    "$image" tools/appimage/build-appimage.sh --inside
fi

if [[ $1 == --inside ]]; then
  # Cargo's downloads stay in target/ between runs.
  export CARGO_HOME="$out/cargo-home"
  mkdir -p "$HOME"
fi

arch=$(uname -m)
case "$arch" in
  x86_64 | aarch64) ;;
  *) echo "No AppImage for $arch" >&2; exit 1 ;;
esac
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml" | head -n 1)
appdir="$out/AppDir"
target_dir="$out/target"
tools="$out/tools"
rm -rf "$appdir"
mkdir -p "$appdir" "$tools"
cd "$repo"

# The app and the plugins whose build does not depend on the CPU.
cargo build --release --locked --target-dir "$target_dir" \
  -p typewhisper -p tw-plugin-parakeet -p tw-plugin-groq -p tw-plugin-openai-compatible
release="$target_dir/release"

install -Dm755 "$release/typewhisper" "$appdir/usr/bin/typewhisper"
tools/i18n/build-catalogs.sh "$appdir/usr/share/locale"
tools/i18n/translate-packaging.sh "$out/packaging"
install -Dm644 "$out/packaging/com.typewhisper.TypeWhisper.metainfo.xml" \
  "$appdir/usr/share/metainfo/com.typewhisper.TypeWhisper.metainfo.xml"
install -Dm644 LICENSE "$appdir/usr/share/licenses/typewhisper/LICENSE"

# The plugin programs go to usr/bin, where linuxdeploy gives them the bundled
# libraries; each plugin folder links its executable there.
plugins="$appdir/usr/lib/typewhisper/plugins"
# link_program <file in a plugin's bin or libexec> <program in usr/bin>
link_program() {
  mkdir -p "$(dirname "$1")"
  ln -s "../../../../../bin/$2" "$1"
}
for name in parakeet groq openai-compatible; do
  dir="$plugins/com.typewhisper.$name"
  install -Dm644 "plugins/$name/manifest.json" "$dir/manifest.json"
  install -Dm755 "$release/tw-plugin-$name" "$appdir/usr/bin/tw-plugin-$name"
  link_program "$dir/bin/tw-plugin-$name" "tw-plugin-$name"
done

# whisper.cpp would otherwise be tuned for the CPU of this computer. As in the
# Flatpak add-on (packaging/flatpak/whisper-cpp-build.sh) there are two builds,
# one for any CPU and one for newer ones, and a launcher picks the one the CPU runs.
whisper="$plugins/com.typewhisper.whisper-cpp"
# build_whisper <variant> [GGML_<option>=<value>...]
build_whisper() {
  local variant=$1
  shift
  # A target folder of its own for each variant, as cargo does not build
  # whisper.cpp again when only the GGML options change.
  env GGML_NATIVE=OFF GGML_CCACHE=OFF "$@" cargo build --release --locked \
    --target-dir "$out/target-whisper-$variant" -p tw-plugin-whisper-cpp
  install -Dm755 "$out/target-whisper-$variant/release/tw-plugin-whisper-cpp" \
    "$appdir/usr/bin/tw-plugin-whisper-cpp-$variant"
  link_program "$whisper/libexec/tw-plugin-whisper-cpp-$variant" "tw-plugin-whisper-cpp-$variant"
}
case "$arch" in
  x86_64)
    build_whisper x86-64
    build_whisper x86-64-v3 GGML_SSE42=ON GGML_AVX=ON GGML_AVX2=ON GGML_FMA=ON GGML_F16C=ON GGML_BMI2=ON
    ;;
  aarch64)
    build_whisper armv8-a
    build_whisper armv8.2-a GGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16
    ;;
esac
install -Dm755 packaging/flatpak/whisper-cpp-launcher.sh "$whisper/bin/tw-plugin-whisper-cpp"
install -Dm644 plugins/whisper-cpp/manifest.json "$whisper/manifest.json"

install -Dm644 tools/appimage/apprun-hook.sh "$appdir/apprun-hooks/zz-typewhisper.sh"

# linuxdeploy copies the libraries the programs need into the AppDir, and its
# GTK plugin the GTK modules, schemas and loaders. Both are pinned by version
# and hash, as they run here.
linuxdeploy_release=1-alpha-20251107-1
gtk_plugin_commit=7a3fbc31a9e5075073ff8790f26effbac5f84453
case "$arch" in
  x86_64) linuxdeploy_sha256=c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d ;;
  aarch64) linuxdeploy_sha256=620095110d693282b8ebeb244a95b5e911cf8f65f76c88b4b47d16ae6346fcff ;;
esac
gtk_plugin_sha256=b0f4cbc684a0103a9651f0955b635eaea0096b3a66c0f5a2c2aa337960375171
# fetch <url> <sha256> <file>: downloads once, checks the hash every time.
fetch() {
  [[ -f $3 ]] || { curl -fL -o "$3.part" "$1" && mv "$3.part" "$3"; }
  if [[ $(sha256sum "$3" | cut -d ' ' -f 1) != "$2" ]]; then
    echo "$3 does not match its pinned hash" >&2
    rm -f "$3"
    exit 1
  fi
  chmod +x "$3"
}
linuxdeploy="$tools/linuxdeploy-$linuxdeploy_release-$arch.AppImage"
gtk_plugin="$tools/linuxdeploy-plugin-gtk.sh"
fetch "https://github.com/linuxdeploy/linuxdeploy/releases/download/$linuxdeploy_release/linuxdeploy-$arch.AppImage" \
  "$linuxdeploy_sha256" "$linuxdeploy"
fetch "https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gtk/$gtk_plugin_commit/linuxdeploy-plugin-gtk.sh" \
  "$gtk_plugin_sha256" "$gtk_plugin"

executables=()
for program in "$appdir"/usr/bin/*; do
  executables+=(--executable "$program")
done

rm -f "$out"/TypeWhisper-*.AppImage
cd "$out"
# No FUSE in a container: linuxdeploy unpacks itself instead of mounting.
PATH="$tools:$PATH" APPIMAGE_EXTRACT_AND_RUN=1 DEPLOY_GTK_VERSION=4 \
  LD_LIBRARY_PATH="$release${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
  LINUXDEPLOY_OUTPUT_VERSION="$version" \
  "$linuxdeploy" --appdir "$appdir" "${executables[@]}" \
  --desktop-file "$out/packaging/com.typewhisper.TypeWhisper.desktop" \
  --icon-file "$repo/packaging/com.typewhisper.TypeWhisper.svg" \
  --plugin gtk --output appimage

result=$(ls "$out"/TypeWhisper-*.AppImage)
echo "Built $result"
