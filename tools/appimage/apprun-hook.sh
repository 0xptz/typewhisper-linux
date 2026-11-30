# shellcheck shell=bash
# Sourced by the AppImage's AppRun (bash) before it starts TypeWhisper.

# The plugins in the AppImage. The user's plugin folder and system plugins are
# still searched, and the highest version of a plugin wins.
export TYPEWHISPER_PLUGIN_PATH="$APPDIR/usr/lib/typewhisper/plugins${TYPEWHISPER_PLUGIN_PATH:+:$TYPEWHISPER_PLUGIN_PATH}"

# linuxdeploy-plugin-gtk's hook, which runs before this one, forces X11 and a
# GTK theme. TypeWhisper must use the session's own backend: Wayland for the
# portals and the layer-shell overlay, X11 in X11 sessions, where it grabs keys
# and pastes itself. libadwaita styles itself.
unset GDK_BACKEND GTK_THEME

# The desktop portals accept the app ID only when a .desktop file of that name
# names a program that exists. Write one that starts this AppImage, unless the
# user has one of another installation, such as tools/dev/install-dev.sh's.
# The autostart entry of Launch at Login is the app's: it follows the running
# AppImage itself (tw_platform::autostart::AutostartFile::follow).
typewhisper_desktop_integration() {
  [[ -n ${APPIMAGE:-} && -f $APPIMAGE ]] || return 0
  local data="${XDG_DATA_HOME:-}"
  [[ $data == /* ]] || data="$HOME/.local/share"
  local file="$data/applications/com.typewhisper.TypeWhisper.desktop"
  if [[ -e $file ]] && ! grep -q '^X-TypeWhisper-AppImage=true$' "$file"; then
    return 0
  fi
  # Quotes the path as one argument of an Exec key, as install-dev.sh does.
  # shellcheck disable=SC1003  # a lone backslash, not an escaped quote
  local s=$APPIMAGE bs='\'
  s=${s//"$bs"/"$bs$bs"}
  s=${s//'"'/"$bs\""}
  s=${s//'`'/"$bs\`"}
  s=${s//'$'/"$bs\$"}
  s=${s//"$bs"/"$bs$bs"}
  s=${s//%/%%}
  local exec_line="Exec=\"$s\"" line content=""
  # TryExec hides the entry once the AppImage is gone; a string value, so
  # only backslashes are escaped.
  local try_exec="TryExec=${APPIMAGE//"$bs"/"$bs$bs"}"
  while IFS= read -r line; do
    [[ $line == TryExec=* ]] && continue
    if [[ $line == Exec=* ]]; then
      content+="$try_exec"$'\n'
      line=$exec_line
    fi
    content+="$line"$'\n'
  done < "$APPDIR/com.typewhisper.TypeWhisper.desktop"
  content+='X-TypeWhisper-AppImage=true'$'\n'
  # Written only when it changed, so a start leaves the folder alone.
  [[ -f $file && $(< "$file") == "${content%$'\n'}" ]] && return 0
  mkdir -p "${file%/*}" || return 0
  printf '%s' "$content" > "$file.tmp" && mv -f "$file.tmp" "$file" || return 0
  install -Dm644 "$APPDIR/com.typewhisper.TypeWhisper.svg" \
    "$data/icons/hicolor/scalable/apps/com.typewhisper.TypeWhisper.svg" 2>/dev/null
}
# AppRun runs with errexit; a folder that cannot be written must not keep the
# app from starting.
typewhisper_desktop_integration 2>/dev/null || true
unset -f typewhisper_desktop_integration
