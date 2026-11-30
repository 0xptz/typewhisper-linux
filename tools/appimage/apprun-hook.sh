# Sourced by the AppImage's AppRun (bash) before it starts TypeWhisper.

# The plugins in the AppImage. The user's plugin folder and system plugins are
# still searched, and the highest version of a plugin wins.
export TYPEWHISPER_PLUGIN_PATH="$APPDIR/usr/lib/typewhisper/plugins${TYPEWHISPER_PLUGIN_PATH:+:$TYPEWHISPER_PLUGIN_PATH}"

# linuxdeploy-plugin-gtk's hook, which runs before this one, forces X11 and a
# GTK theme. TypeWhisper needs Wayland for its portals and the layer-shell
# overlay, and libadwaita styles itself.
unset GDK_BACKEND GTK_THEME

# The desktop portals accept the app ID only when a .desktop file of that name
# names a program that exists. Write one that starts this AppImage, unless the
# user has one of another installation, such as tools/dev/install-dev.sh's.
typewhisper_desktop_integration() {
  [[ -n ${APPIMAGE:-} && -f $APPIMAGE ]] || return 0
  local data="${XDG_DATA_HOME:-}"
  [[ $data == /* ]] || data="$HOME/.local/share"
  local file="$data/applications/com.typewhisper.TypeWhisper.desktop"
  if [[ -e $file ]] && ! grep -q '^X-TypeWhisper-AppImage=true$' "$file"; then
    return 0
  fi
  # Quotes the path as one argument of an Exec key, as install-dev.sh does.
  local s=$APPIMAGE bs='\'
  s=${s//"$bs"/"$bs$bs"}
  s=${s//'"'/"$bs\""}
  s=${s//'`'/"$bs\`"}
  s=${s//'$'/"$bs\$"}
  s=${s//"$bs"/"$bs$bs"}
  s=${s//%/%%}
  local exec_line="Exec=\"$s\"" line
  mkdir -p "${file%/*}" 2>/dev/null || return 0
  {
    while IFS= read -r line; do
      [[ $line == Exec=* ]] && line=$exec_line
      [[ $line == TryExec=* ]] && continue
      printf '%s\n' "$line"
    done < "$APPDIR/com.typewhisper.TypeWhisper.desktop"
    printf 'X-TypeWhisper-AppImage=true\n'
  } > "$file.tmp" 2>/dev/null || return 0
  if cmp -s "$file.tmp" "$file"; then
    rm -f "$file.tmp"
  else
    mv -f "$file.tmp" "$file"
    install -Dm644 "$APPDIR/com.typewhisper.TypeWhisper.svg" \
      "$data/icons/hicolor/scalable/apps/com.typewhisper.TypeWhisper.svg" 2>/dev/null
  fi
}
typewhisper_desktop_integration
unset -f typewhisper_desktop_integration
