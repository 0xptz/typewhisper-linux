//! Starting the app when the user logs in, "Launch at Login".
//!
//! Outside Flatpak, an XDG autostart file in `$XDG_CONFIG_HOME/autostart`,
//! which GNOME, KDE Plasma and the other desktops start at login. A Flatpak
//! cannot write there; it asks the Background portal, which writes the same
//! file on the host with a `flatpak run` command line. The file is named by the
//! app ID either way.
//!
//! The host app's own file carries `X-TypeWhisper-Autostart=true`; files from
//! earlier versions are known by their command, the program and
//! `--background` alone. A file with the portal's keys (`X-Flatpak` and its
//! kin) belongs to the portal and is never changed here, nor is a file the
//! user wrote by hand.
//!
//! AppImage file names carry the version, and AppImageUpdate keeps the old
//! file next to the new one, so a file written once would keep starting an
//! old or a missing program. [`AutostartFile::follow`] points the app's own
//! file at the running program when its program is gone, or when both are
//! AppImages.
//!
//! The file has no `TryExec`. xdg-desktop-portal-kde writes the portal's
//! file through `KDesktopFile`, which keeps the keys of a file that is there
//! already, so a Flatpak turning Launch at Login on after a host app would
//! inherit it; once that program was gone, the desktop would skip the
//! Flatpak's entry at every login. A file whose program is gone reads as off
//! instead, and the next start repairs it.
//!
//! The file is written in place of a link's target, so that an autostart
//! folder kept by GNU Stow or a dotfiles repository keeps its link. When
//! the target's folder cannot be written, such as a Nix store path that
//! home-manager links in, turning Launch at Login on replaces the link by
//! the file; the repair at start leaves such a link alone.
//!
//! `enable`, `disable` and `follow` hold a `flock` on the autostart folder,
//! so a second start that repairs the file cannot write back a file the
//! running app just removed.

use std::io;
use std::path::{Path, PathBuf};

use ashpd::desktop::ResponseError;
use ashpd::desktop::background::BackgroundProxy;
use ashpd::zbus;

/// The command line option that starts the app without opening its window,
/// as the autostart file does.
pub const BACKGROUND_OPTION: &str = "--background";

/// True inside a Flatpak, where only the Background portal can start the app
/// at login.
pub fn sandboxed() -> bool {
    std::env::var_os("FLATPAK_ID").is_some()
}

/// The autostart file of a host app.
pub struct AutostartFile {
    path: PathBuf,
}

/// What [`AutostartFile::follow`] found and did.
#[derive(Debug, PartialEq, Eq)]
pub enum Follow {
    /// There is no autostart file.
    NoFile,
    /// The file is not the host app's own, such as the Background portal's,
    /// and stays as it is.
    NotOurs,
    /// The file starts the running program already.
    Current,
    /// The file starts another TypeWhisper that is still there, such as a
    /// distribution's package, and stays as it is.
    Kept { target: PathBuf },
    /// The file started `from` and now starts the running program.
    Moved { from: PathBuf },
}

impl AutostartFile {
    /// The file for `app_id` in `$XDG_CONFIG_HOME/autostart`.
    pub fn new(app_id: &str) -> io::Result<Self> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .ok_or_else(|| io::Error::other("neither XDG_CONFIG_HOME nor HOME is set"))?;
        Ok(Self::at(
            base.join("autostart").join(format!("{app_id}.desktop")),
        ))
    }

    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// The file is there, and neither the user nor the desktop's settings
    /// turned it off. KDE Plasma's settings mark a file `Hidden`, GNOME's
    /// older tools and Cinnamon set `X-GNOME-Autostart-enabled`.
    pub fn enabled(&self) -> bool {
        std::fs::read_to_string(&self.path).is_ok_and(|text| entry_enabled(&text))
    }

    /// The app starts at login: the file is [`enabled`](Self::enabled), and,
    /// if it is the app's own, the program it starts is there and can run.
    pub fn starts(&self) -> bool {
        self.enabled() && self.target().is_none_or(|program| runs(&program))
    }

    /// The program that the file starts, if the file is the app's own and
    /// names the program by its full path.
    pub fn target(&self) -> Option<PathBuf> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        own_target(&text)
    }

    /// Writes the file, so that the desktop starts `program` without its
    /// window at the next login. An earlier file, turned off or not, is
    /// replaced.
    pub fn enable(&self, program: &Path) -> io::Result<()> {
        let program = program_text(program)?;
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let _lock = self.lock()?;
        let text = entry(program);
        let written = self.written_path();
        match crate::files::write_private(&written, text.as_bytes()) {
            // A link into a folder the user cannot write, such as a Nix
            // store path from home-manager or a file under /etc/xdg that
            // the user linked in: the user asked for the switch, so the
            // file takes the link's place.
            Err(error)
                if written != self.path
                    && matches!(
                        error.kind(),
                        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
                    ) =>
            {
                crate::files::write_private(&self.path, text.as_bytes())
            }
            written => written,
        }
    }

    /// Holds an advisory lock on the autostart folder until the returned
    /// file is dropped, so that `enable`, `disable` and `follow` of two
    /// TypeWhisper processes take turns: a start that retargets the file
    /// cannot write back a file that the running app removed a moment
    /// before. The desktop's own settings do not take the lock. Fails with
    /// `NotFound` when the folder is not there.
    fn lock(&self) -> io::Result<std::fs::File> {
        let folder = self
            .path
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no autostart folder"))?;
        let folder = std::fs::File::open(folder)?;
        folder.lock()?;
        Ok(folder)
    }

    /// The file to write: the target of a link, so that the link stays, or
    /// the path itself when it is no link or its target is gone.
    fn written_path(&self) -> PathBuf {
        match std::fs::symlink_metadata(&self.path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                std::fs::canonicalize(&self.path).unwrap_or_else(|_| self.path.clone())
            }
            _ => self.path.clone(),
        }
    }

    /// Points the app's own file at `program`, the running program, when the
    /// program it starts is gone, or when both are AppImages: an update or a
    /// move gave the AppImage a new path. Another program that is still
    /// there, such as a distribution's package, keeps the file. Only the
    /// `Exec` line and the marker change, so a file the desktop turned off
    /// stays off. A file that is missing is not created, and one that is not
    /// the app's own stays as it is.
    ///
    /// Like [`enable`](Self::enable) it writes to the target of a link, but
    /// it never replaces a link: the user did not ask for a change, and a
    /// link that a dotfiles manager such as home-manager owns would stop its
    /// next run. A link into a folder the user cannot write then gives an
    /// error.
    pub fn follow(&self, program: &Path) -> io::Result<Follow> {
        let _lock = match self.lock() {
            Ok(lock) => lock,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Follow::NoFile),
            Err(error) => return Err(error),
        };
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Follow::NoFile),
            Err(error) => return Err(error),
        };
        let Some((old, arguments)) = own_command(&text) else {
            return Ok(Follow::NotOurs);
        };
        let new = program_text(program)?;
        let same = old == program
            || std::fs::canonicalize(&old)
                .ok()
                .is_some_and(|old| std::fs::canonicalize(program).is_ok_and(|new| new == old));
        let (target, outcome) = if same {
            (old.to_str().unwrap_or(new), Follow::Current)
        } else if should_follow(
            runs(&old),
            crate::is_appimage(&old),
            crate::is_appimage(program),
        ) {
            (new, Follow::Moved { from: old })
        } else {
            return Ok(Follow::Kept { target: old });
        };
        // A file from an earlier version also gets the marker, and loses the
        // TryExec that a development build wrote.
        let pointed = point_at(&text, &program_lines(target, &arguments));
        if pointed != text {
            crate::files::write_private(&self.written_path(), pointed.as_bytes())?;
        }
        Ok(outcome)
    }

    /// Removes the file. One that is not there is fine.
    pub fn disable(&self) -> io::Result<()> {
        let _lock = match self.lock() {
            Ok(lock) => lock,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        match std::fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// The key that marks the host app's own autostart file.
const MARKER: &str = "X-TypeWhisper-Autostart";

/// `program` as a desktop entry value, which has to be UTF-8 and on one line.
fn program_text(program: &Path) -> io::Result<&str> {
    let text = program.to_str().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not valid UTF-8", program.display()),
        )
    })?;
    if text.contains(['\n', '\r']) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{text:?} has a line break"),
        ));
    }
    Ok(text)
}

/// The autostart entry for `program`. Its name and icon are the app's, as
/// the desktops' settings list the entry.
fn entry(program: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=TypeWhisper\n\
         Icon=com.typewhisper.TypeWhisper\n\
         {}\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n",
        program_lines(program, &format!(" {BACKGROUND_OPTION}"))
    )
}

/// The lines of the entry that name the program, each with its line end:
/// the marker and `Exec`, which starts `program` with `arguments`, the rest
/// of an unescaped `Exec` value. No `TryExec`, see the module docs.
fn program_lines(program: &str, arguments: &str) -> String {
    format!(
        "{MARKER}=true\n\
         Exec={}\n",
        string_value(&(exec_quote(program) + arguments))
    )
}

/// Whether a start retargets the file from `old` to the running program.
/// A program that is gone, or not a program any more, is of no use; an
/// AppImage that is still there gives way to the AppImage the user started
/// now, which is newer or moved; any other program keeps the file.
fn should_follow(old_runs: bool, old_is_appimage: bool, new_is_appimage: bool) -> bool {
    !old_runs || (old_is_appimage && new_is_appimage)
}

fn runs(program: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(program)
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// The `key=value` pairs of the `[Desktop Entry]` group, keys and values
/// trimmed, values still escaped.
fn entry_pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut in_entry = false;
    text.lines().filter_map(move |line| {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            return None;
        }
        if !in_entry || line.starts_with('#') {
            return None;
        }
        let (key, value) = line.split_once('=')?;
        Some((key.trim(), value.trim()))
    })
}

/// The first value of `key` in the `[Desktop Entry]` group, unescaped.
fn desktop_entry_value(text: &str, key: &str) -> Option<String> {
    entry_pairs(text)
        .find(|(found, _)| *found == key)
        .map(|(_, value)| unescape_string(value))
}

/// Reads the `[Desktop Entry]` group of an autostart file.
fn entry_enabled(text: &str) -> bool {
    !entry_pairs(text).any(|pair| {
        matches!(
            pair,
            ("Hidden", "true") | ("X-GNOME-Autostart-enabled", "false")
        )
    })
}

/// The program that an autostart file of the host app starts, by its full
/// path. None for a file that is not the app's own: one with the keys the
/// Background portals write, which wins over the marker, since
/// xdg-desktop-portal-kde keeps the keys of a file it rewrites, or one
/// without the marker whose command is not the program and `--background`
/// alone, as earlier versions wrote it.
fn own_target(text: &str) -> Option<PathBuf> {
    own_command(text).map(|(program, _)| program)
}

/// [`own_target`], and the rest of the unescaped `Exec` value after the
/// program, the arguments as written.
fn own_command(text: &str) -> Option<(PathBuf, String)> {
    let foreign = entry_pairs(text).any(|(key, value)| {
        matches!(key, "X-Flatpak" | "X-SnapInstanceName" | "X-XDPG-Autostart")
            || (key == "DBusActivatable" && value == "true")
    });
    if foreign {
        return None;
    }
    let marked = desktop_entry_value(text, MARKER).as_deref() == Some("true");
    let exec = desktop_entry_value(text, "Exec")?;
    let (program, rest) = first_argument(&exec)?;
    let arguments = exec_arguments(rest)?;
    let program = PathBuf::from(program);
    (program.is_absolute() && (marked || arguments == [BACKGROUND_OPTION]))
        .then(|| (program, rest.to_owned()))
}

/// `text` with `lines` in place of the lines that name the program in its
/// `[Desktop Entry]` group, the marker and `Exec`, where `Exec` was. A
/// `TryExec` goes too. Every other line stays as it was.
fn point_at(text: &str, lines: &str) -> String {
    let mut pointed = String::with_capacity(text.len() + 128);
    let mut in_entry = false;
    let mut written = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_entry = trimmed == "[Desktop Entry]";
        } else if in_entry && !trimmed.starts_with('#') {
            let key = trimmed.split_once('=').map(|(key, _)| key.trim());
            match key {
                Some("Exec") if !written => {
                    pointed.push_str(lines);
                    written = true;
                    continue;
                }
                Some("Exec" | "TryExec" | MARKER) => continue,
                _ => {}
            }
        }
        pointed.push_str(line);
    }
    pointed
}

/// Escapes `value` as a desktop entry string: backslashes and the control
/// characters that have an escape.
fn string_value(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for char in value.chars() {
        match char {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\t' => escaped.push_str("\\t"),
            '\r' => escaped.push_str("\\r"),
            _ => escaped.push(char),
        }
    }
    escaped
}

/// Reads a desktop entry string value: `\s`, `\n`, `\t`, `\r` and `\\`.
fn unescape_string(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(char) = chars.next() {
        if char != '\\' {
            text.push(char);
            continue;
        }
        match chars.next() {
            Some('s') => text.push(' '),
            Some('n') => text.push('\n'),
            Some('t') => text.push('\t'),
            Some('r') => text.push('\r'),
            Some('\\') => text.push('\\'),
            Some(other) => {
                text.push('\\');
                text.push(other);
            }
            None => text.push('\\'),
        }
    }
    text
}

/// Splits an unescaped `Exec` value into its arguments, as the desktop entry
/// spec quotes them, and turns `%%` into `%`. None for a value whose quotes
/// do not close.
fn exec_arguments(mut exec: &str) -> Option<Vec<String>> {
    let mut arguments = Vec::new();
    while let Some((argument, rest)) = first_argument(exec) {
        arguments.push(argument);
        exec = rest;
    }
    exec.trim_start_matches([' ', '\t'])
        .is_empty()
        .then_some(arguments)
}

/// The first argument of an unescaped `Exec` value and the rest after it.
/// None when there is none, or its quotes do not close.
fn first_argument(exec: &str) -> Option<(String, &str)> {
    let exec = exec.trim_start_matches([' ', '\t']);
    let mut argument = String::new();
    let mut chars = exec.char_indices();
    let end = if exec.starts_with('"') {
        chars.next();
        loop {
            match chars.next()? {
                (index, '"') => break index + 1,
                (_, '\\') => match chars.next()?.1 {
                    escaped @ ('"' | '`' | '$' | '\\') => argument.push(escaped),
                    other => {
                        argument.push('\\');
                        argument.push(other);
                    }
                },
                (_, char) => argument.push(char),
            }
        }
    } else {
        let end = exec.find([' ', '\t']).unwrap_or(exec.len());
        argument.push_str(&exec[..end]);
        end
    };
    if end == 0 {
        return None;
    }
    Some((argument.replace("%%", "%"), &exec[end..]))
}

/// Quotes `argument` as one argument of an `Exec` key, as the desktop entry
/// spec asks: in double quotes, with `"`, `` ` ``, `$` and `\` escaped by a
/// backslash, and `%` as `%%`. The string rules of the file then double
/// every backslash, see [`exec_argument`].
fn exec_quote(argument: &str) -> String {
    let mut quoted = String::with_capacity(argument.len() + 2);
    quoted.push('"');
    for char in argument.chars() {
        match char {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(char);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(char),
        }
    }
    quoted.push('"');
    quoted
}

/// [`exec_quote`] as it stands in the file.
#[cfg(test)]
fn exec_argument(argument: &str) -> String {
    string_value(&exec_quote(argument))
}

/// Why the Background portal did not change the autostart. Either way the
/// autostart file on the host stays as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackgroundError {
    /// The user, or the desktop's settings, did not allow the app in the
    /// background. xdg-desktop-portal then answers "cancelled".
    Declined,
    Failed(String),
}

impl std::fmt::Display for BackgroundError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackgroundError::Declined => f.write_str("declined"),
            BackgroundError::Failed(error) => f.write_str(error),
        }
    }
}

/// Asks the Background portal to start the app at login, or no longer to.
/// The portal writes or removes the autostart file on the host, with
/// `command` run in the app's sandbox. Gives whether the app now starts at
/// login. `reason` shows in the desktop's dialog, if it asks the user.
pub async fn request_from_portal(
    connection: &zbus::Connection,
    enable: bool,
    command: &[&str],
    reason: &str,
) -> Result<bool, BackgroundError> {
    let proxy = BackgroundProxy::with_connection(connection.clone())
        .await
        .map_err(failed)?;
    let options = ashpd::desktop::background::BackgroundRequestOptions::default()
        .set_reason(reason)
        .set_auto_start(enable)
        .set_dbus_activatable(false)
        .set_command(command.iter().copied());
    let request = proxy
        .request_background(None, options)
        .await
        .map_err(failed)?;
    request
        .response()
        .map(|answer| answer.auto_start())
        .map_err(failed)
}

fn failed(error: ashpd::Error) -> BackgroundError {
    match error {
        ashpd::Error::Response(ResponseError::Cancelled) => BackgroundError::Declined,
        error => BackgroundError::Failed(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_the_program_for_the_exec_key() {
        assert_eq!(
            exec_argument("/usr/bin/typewhisper"),
            "\"/usr/bin/typewhisper\""
        );
        // The quoting rule escapes once, the string rule doubles the backslash.
        assert_eq!(exec_argument("/a b/$x"), "\"/a b/\\\\$x\"");
        assert_eq!(exec_argument("/a\\b"), "\"/a\\\\\\\\b\"");
        assert_eq!(exec_argument("/100%"), "\"/100%%\"");
    }

    #[test]
    fn writes_reads_and_removes_the_file() {
        let dir = std::env::temp_dir().join(format!("tw-autostart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = AutostartFile::at(dir.join("autostart").join("app.desktop"));
        assert!(!file.enabled());
        file.enable(Path::new("/opt/Type Whisper/typewhisper"))
            .unwrap();
        assert!(file.enabled());
        let text = std::fs::read_to_string(&file.path).unwrap();
        assert!(text.contains("Exec=\"/opt/Type Whisper/typewhisper\" --background\n"));
        file.disable().unwrap();
        assert!(!file.enabled());
        // A file that is not there is fine.
        file.disable().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_the_desktop_turned_off_does_not_count() {
        let entry = "[Desktop Entry]\nType=Application\nExec=typewhisper\n";
        assert!(entry_enabled(entry));
        assert!(!entry_enabled(&format!("{entry}Hidden=true\n")));
        assert!(!entry_enabled(&format!(
            "{entry}X-GNOME-Autostart-enabled=false\n"
        )));
        // Only the Desktop Entry group counts.
        assert!(entry_enabled(&format!(
            "{entry}[Desktop Action x]\nHidden=true\n"
        )));
    }

    /// A temporary folder for one test.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("tw-follow-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self) -> AutostartFile {
            AutostartFile::at(self.0.join("com.typewhisper.TypeWhisper.desktop"))
        }

        /// An executable file, an AppImage or not.
        fn program(&self, name: &str, appimage: bool) -> PathBuf {
            use std::os::unix::fs::PermissionsExt;
            let path = self.0.join(name);
            let mut bytes = if appimage {
                b"\x7fELF\x02\x01\x01\x00AI\x02".to_vec()
            } else {
                b"#!/bin/sh\n".to_vec()
            };
            bytes.extend_from_slice(&[0; 64]);
            std::fs::write(&path, bytes).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        }

        fn write(&self, text: &str) {
            std::fs::write(&self.file().path, text).unwrap();
        }

        fn read(&self) -> String {
            std::fs::read_to_string(&self.file().path).unwrap()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn released_entry(program: &Path) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName=TypeWhisper\nIcon=com.typewhisper.TypeWhisper\n\
             Exec={} --background\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            exec_argument(program.to_str().unwrap())
        )
    }

    #[test]
    fn reading_the_exec_key_inverts_writing_it() {
        for program in [
            "/usr/bin/typewhisper",
            "/opt/Type Whisper/typewhisper",
            "/a\\b/$x\"`%y",
            "/tab\there/100%%",
        ] {
            let text = entry(program);
            assert_eq!(own_target(&text), Some(PathBuf::from(program)), "{text}");
            assert_eq!(desktop_entry_value(&text, "TryExec"), None);
            let exec = desktop_entry_value(&text, "Exec").unwrap();
            assert_eq!(exec_arguments(&exec).unwrap(), [program, BACKGROUND_OPTION]);
        }
        assert_eq!(
            exec_arguments("  a \"b c\"\t%%U ").unwrap(),
            ["a", "b c", "%U"]
        );
        assert_eq!(exec_arguments("\"open"), None);
        assert_eq!(exec_arguments("").unwrap(), Vec::<String>::new());
        assert_eq!(unescape_string("a\\sb\\\\c\\n"), "a b\\c\n");
    }

    #[test]
    fn knows_its_own_file() {
        let program = Path::new("/opt/typewhisper");
        assert_eq!(own_target(&entry("/opt/typewhisper")), Some(program.into()));
        assert_eq!(own_target(&released_entry(program)), Some(program.into()));
        // The Background portal's file, also one that xdg-desktop-portal-kde
        // rewrote over a file of the host app.
        let portal = "[Desktop Entry]\nType=Application\nName=com.typewhisper.TypeWhisper\n\
                      Exec=flatpak run --command=typewhisper com.typewhisper.TypeWhisper --background\n\
                      X-Flatpak=com.typewhisper.TypeWhisper\n";
        assert_eq!(own_target(portal), None);
        let merged = entry("/usr/bin/flatpak") + "X-Flatpak=com.typewhisper.TypeWhisper\n";
        assert_eq!(own_target(&merged), None);
        assert_eq!(
            own_target(&(entry("/opt/typewhisper") + "X-XDPG-Autostart=x\n")),
            None
        );
        assert_eq!(
            own_target(&(entry("/opt/typewhisper") + "DBusActivatable=true\n")),
            None
        );
        // Written by hand: other arguments, or no full path.
        assert_eq!(
            own_target("[Desktop Entry]\nExec=/opt/typewhisper --verbose --background\n"),
            None
        );
        assert_eq!(
            own_target("[Desktop Entry]\nExec=typewhisper --background\n"),
            None
        );
        assert_eq!(own_target("[Desktop Entry]\nType=Application\n"), None);
        // The marker counts for other arguments too.
        assert_eq!(
            own_target(&format!(
                "[Desktop Entry]\n{MARKER}=true\nExec=/opt/typewhisper --background --verbose\n"
            )),
            Some(program.into())
        );
    }

    #[test]
    fn follow_leaves_missing_and_foreign_files_alone() {
        let scratch = Scratch::new("foreign");
        let program = scratch.program("TypeWhisper-0.2.0.AppImage", true);
        assert_eq!(scratch.file().follow(&program).unwrap(), Follow::NoFile);
        assert!(!scratch.file().path.exists());
        let portal = "[Desktop Entry]\nType=Application\nName=com.typewhisper.TypeWhisper\n\
                      Exec=flatpak run --command=typewhisper com.typewhisper.TypeWhisper --background\n\
                      X-Flatpak=com.typewhisper.TypeWhisper\n";
        scratch.write(portal);
        assert_eq!(scratch.file().follow(&program).unwrap(), Follow::NotOurs);
        assert_eq!(scratch.read(), portal);
        let merged = format!(
            "[Desktop Entry]\n{MARKER}=true\nExec=\"/gone\" --background\nX-Flatpak=com.typewhisper.TypeWhisper\n"
        );
        scratch.write(&merged);
        assert_eq!(scratch.file().follow(&program).unwrap(), Follow::NotOurs);
        assert_eq!(scratch.read(), merged);
        // A foreign file keeps today's meaning: there and not turned off.
        assert!(scratch.file().starts());
    }

    #[test]
    fn follow_retargets_a_missing_program_and_keeps_the_rest() {
        let scratch = Scratch::new("missing");
        let program = scratch.program("TypeWhisper-0.2.0.AppImage", true);
        let gone = scratch.0.join("TypeWhisper-0.1.0.AppImage");
        let old = format!(
            "# Written by TypeWhisper\n{}Hidden=true\nX-GNOME-Autostart-Delay=5\n\
             [Desktop Action x]\nExec=/somewhere else\nTryExec=/x\n",
            entry(gone.to_str().unwrap())
        );
        scratch.write(&old);
        assert!(!scratch.file().starts());
        assert_eq!(
            scratch.file().follow(&program).unwrap(),
            Follow::Moved { from: gone.clone() }
        );
        let new = scratch.read();
        assert_eq!(
            new,
            old.replace(gone.to_str().unwrap(), program.to_str().unwrap())
        );
        assert!(new.contains("Hidden=true\nX-GNOME-Autostart-Delay=5\n"));
        assert!(new.contains("[Desktop Action x]\nExec=/somewhere else\nTryExec=/x\n"));
        assert_eq!(scratch.file().target(), Some(program.clone()));
        // Turned off by the desktop, and stays so.
        assert!(!scratch.file().starts());
        assert_eq!(scratch.file().follow(&program).unwrap(), Follow::Current);
        assert_eq!(scratch.read(), new);
    }

    #[test]
    fn follow_moves_from_an_older_appimage_only() {
        let scratch = Scratch::new("appimages");
        let older = scratch.program("TypeWhisper-0.1.0.AppImage", true);
        let newer = scratch.program("TypeWhisper-0.2.0.AppImage", true);
        let package = scratch.program("typewhisper", false);
        scratch.file().enable(&older).unwrap();
        assert!(scratch.file().starts());
        assert_eq!(
            scratch.file().follow(&newer).unwrap(),
            Follow::Moved {
                from: older.clone()
            }
        );
        assert_eq!(scratch.read(), entry(newer.to_str().unwrap()));
        // A package, or a development build, keeps the AppImage's entry, and
        // the AppImage keeps the package's.
        assert_eq!(
            scratch.file().follow(&package).unwrap(),
            Follow::Kept {
                target: newer.clone()
            }
        );
        scratch.file().enable(&package).unwrap();
        let text = scratch.read();
        assert_eq!(
            scratch.file().follow(&newer).unwrap(),
            Follow::Kept {
                target: package.clone()
            }
        );
        assert_eq!(scratch.read(), text);
        // A program that is no program any more gives way.
        std::fs::write(&package, b"").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&package, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            scratch.file().follow(&newer).unwrap(),
            Follow::Moved { from: package }
        );
    }

    #[test]
    fn follow_keeps_a_link_to_the_running_program() {
        let scratch = Scratch::new("link");
        let program = scratch.program("TypeWhisper-0.2.0.AppImage", true);
        let link = scratch.0.join("TypeWhisper.AppImage");
        std::os::unix::fs::symlink(&program, &link).unwrap();
        scratch.file().enable(&link).unwrap();
        let text = scratch.read();
        assert_eq!(scratch.file().follow(&program).unwrap(), Follow::Current);
        assert_eq!(scratch.read(), text);
        assert_eq!(scratch.file().target(), Some(link));
    }

    #[test]
    fn follow_brings_a_released_file_up_to_date() {
        let scratch = Scratch::new("released");
        let program = scratch.program("typewhisper", false);
        let old = released_entry(&program);
        scratch.write(&old);
        assert_eq!(scratch.file().follow(&program).unwrap(), Follow::Current);
        assert_eq!(scratch.read(), entry(program.to_str().unwrap()));
        // Arguments the user added to a marked file stay.
        let added =
            entry(program.to_str().unwrap()).replace("--background\n", "--background --verbose\n");
        scratch.write(&added);
        let gone = scratch.0.join("moved");
        std::fs::rename(&program, &gone).unwrap();
        assert_eq!(
            scratch.file().follow(&gone).unwrap(),
            Follow::Moved {
                from: program.clone()
            }
        );
        assert!(scratch.read().contains(&format!(
            "Exec={} --background --verbose\n",
            exec_argument(gone.to_str().unwrap())
        )));
    }

    #[test]
    fn refuses_a_program_that_is_no_desktop_entry_value() {
        use std::os::unix::ffi::OsStrExt;
        let scratch = Scratch::new("invalid");
        let file = scratch.file();
        let not_utf8 = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff"));
        assert_eq!(
            file.enable(not_utf8).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            file.enable(Path::new("/tmp/a\nb")).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(!file.path.exists());
        file.enable(Path::new("/gone")).unwrap();
        assert_eq!(
            file.follow(not_utf8).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    /// xdg-desktop-portal-kde rewrites the file through `KDesktopFile`: it
    /// sets `Type`, `Name`, `Exec` and `X-Flatpak` and keeps every other key.
    fn kde_portal_rewrite(text: &str) -> String {
        let mut merged = String::new();
        for line in text.lines() {
            let key = line.split_once('=').map(|(key, _)| key);
            merged.push_str(match key {
                Some("Name") => "Name=com.typewhisper.TypeWhisper",
                Some("Exec") => {
                    "Exec=flatpak run --command=typewhisper com.typewhisper.TypeWhisper --background"
                }
                _ => line,
            });
            merged.push('\n');
        }
        merged + "X-Flatpak=com.typewhisper.TypeWhisper\n"
    }

    #[test]
    fn the_kde_portal_inherits_no_program_check() {
        let scratch = Scratch::new("kde");
        let appimage = scratch.program("TypeWhisper-0.2.0.AppImage", true);
        scratch.file().enable(&appimage).unwrap();
        let merged = kde_portal_rewrite(&scratch.read());
        scratch.write(&merged);
        std::fs::remove_file(&appimage).unwrap();
        // Nothing in the Flatpak's entry names the AppImage that is gone, so
        // the desktop still starts it.
        assert!(!merged.contains("TryExec"));
        assert!(!merged.contains("AppImage"));
        assert_eq!(scratch.file().follow(&appimage).unwrap(), Follow::NotOurs);
        assert!(scratch.file().starts());
    }

    #[test]
    fn follow_drops_the_try_exec_of_a_development_build() {
        let scratch = Scratch::new("tryexec");
        let program = scratch.program("typewhisper", false);
        let current = entry(program.to_str().unwrap());
        let earlier = current.replace(
            "Exec=",
            &format!("TryExec={}\nExec=", program.to_str().unwrap()),
        );
        scratch.write(&earlier);
        assert_eq!(scratch.file().follow(&program).unwrap(), Follow::Current);
        assert_eq!(scratch.read(), current);
    }

    #[test]
    fn writes_through_a_link_to_the_file() {
        let scratch = Scratch::new("dotfiles");
        let program = scratch.program("typewhisper", false);
        let repository = scratch.0.join("dotfiles.desktop");
        std::fs::write(&repository, released_entry(&program)).unwrap();
        std::os::unix::fs::symlink(&repository, &scratch.file().path).unwrap();
        assert_eq!(scratch.file().follow(&program).unwrap(), Follow::Current);
        let link = std::fs::symlink_metadata(&scratch.file().path).unwrap();
        assert!(link.file_type().is_symlink());
        assert_eq!(
            std::fs::read_to_string(&repository).unwrap(),
            entry(program.to_str().unwrap())
        );
        scratch.file().enable(&program).unwrap();
        assert!(
            std::fs::symlink_metadata(&scratch.file().path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        // A link whose target is gone is replaced by the file.
        std::fs::remove_file(&repository).unwrap();
        scratch.file().enable(&program).unwrap();
        assert!(scratch.file().path.is_file());
    }

    #[test]
    fn replaces_a_link_into_a_folder_it_cannot_write() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new("store");
        let program = scratch.program("typewhisper", false);
        let gone = scratch.0.join("gone");
        let store = scratch.0.join("store");
        std::fs::create_dir(&store).unwrap();
        let target = store.join("hm.desktop");
        let text = entry(gone.to_str().unwrap());
        std::fs::write(&target, &text).unwrap();
        std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o555)).unwrap();
        std::os::unix::fs::symlink(&target, &scratch.file().path).unwrap();
        let writable = std::fs::File::create(store.join("probe")).is_ok();
        // The repair at start leaves the link alone.
        let followed = scratch.file().follow(&program);
        let linked = std::fs::symlink_metadata(&scratch.file().path).unwrap();
        // Turning the switch on replaces the link by the file.
        let enabled = scratch.file().enable(&program);
        std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o755)).unwrap();
        if writable {
            // Root writes anyway.
            return;
        }
        assert!(followed.is_err());
        assert!(linked.file_type().is_symlink());
        enabled.unwrap();
        assert!(
            std::fs::symlink_metadata(&scratch.file().path)
                .unwrap()
                .is_file()
        );
        assert_eq!(scratch.read(), entry(program.to_str().unwrap()));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), text);
    }

    #[test]
    fn follow_does_not_bring_back_a_removed_file() {
        let scratch = Scratch::new("lock");
        let program = scratch.program("TypeWhisper-0.2.0.AppImage", true);
        scratch
            .file()
            .enable(&scratch.0.join("TypeWhisper-0.1.0.AppImage"))
            .unwrap();
        // The running app holds the lock while it removes the file; a start
        // that repairs the file waits for it and then finds no file.
        let lock = scratch.file().lock().unwrap();
        let path = scratch.file().path.clone();
        let started = std::thread::spawn({
            let program = program.clone();
            move || AutostartFile::at(path).follow(&program).unwrap()
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!started.is_finished());
        std::fs::remove_file(&scratch.file().path).unwrap();
        drop(lock);
        assert_eq!(started.join().unwrap(), Follow::NoFile);
        assert!(!scratch.file().path.exists());
        // No folder: nothing to lock, nothing to do.
        let none = AutostartFile::at(scratch.0.join("missing").join("x.desktop"));
        assert_eq!(none.follow(&program).unwrap(), Follow::NoFile);
        none.disable().unwrap();
    }

    #[test]
    fn a_program_that_cannot_run_does_not_start() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new("noexec");
        let program = scratch.program("TypeWhisper-0.2.0.AppImage", true);
        scratch.file().enable(&program).unwrap();
        assert!(scratch.file().starts());
        // Copied from a FAT drive, without its executable bit.
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!scratch.file().starts());
    }

    #[test]
    fn follows_a_missing_program_and_an_older_appimage() {
        assert!(should_follow(false, false, false));
        assert!(should_follow(false, true, false));
        assert!(should_follow(true, true, true));
        assert!(!should_follow(true, true, false));
        assert!(!should_follow(true, false, true));
        assert!(!should_follow(true, false, false));
    }
}
