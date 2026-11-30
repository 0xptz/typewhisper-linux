//! Linux desktop services for TypeWhisper.
//!
//! Everything that needs the desktop's permission goes through the XDG desktop
//! portals, so the same code works on GNOME and KDE Plasma and inside Flatpak.

pub mod accessibility;
pub mod audio;
pub mod autostart;
pub mod bus;
pub mod data_control;
pub mod ducking;
pub mod files;
pub mod gain;
pub mod i18n;
pub mod insert;
pub mod keys;
pub mod media;
pub mod microphones;
pub mod portal;
pub mod secrets;
pub mod settings;
pub mod shortcuts;
pub mod sound;
pub mod x11;

/// The D-Bus library the portal types use, for callers that hold a connection.
pub use ashpd::zbus;

use std::path::{Component, Path, PathBuf};

/// `$XDG_STATE_HOME/typewhisper`, created on first use for the user alone.
pub fn state_dir() -> std::io::Result<PathBuf> {
    xdg_dir("XDG_STATE_HOME", ".local/state")
}

/// `$XDG_DATA_HOME/typewhisper`, created on first use for the user alone.
pub fn data_dir() -> std::io::Result<PathBuf> {
    xdg_dir("XDG_DATA_HOME", ".local/share")
}

/// `$XDG_CONFIG_HOME/typewhisper`, created on first use for the user alone.
pub fn config_dir() -> std::io::Result<PathBuf> {
    xdg_dir("XDG_CONFIG_HOME", ".config")
}

/// `$XDG_CACHE_HOME/typewhisper`, created on first use for the user alone.
/// What it holds can be fetched again.
pub fn cache_dir() -> std::io::Result<PathBuf> {
    xdg_dir("XDG_CACHE_HOME", ".cache")
}

/// The program that runs, to start it again. A program that an update
/// replaced while it ran is gone, and Linux names it `<path> (deleted)`; the
/// new one is at the old path.
///
/// In an AppImage the program runs from a mount that is gone once it exits,
/// so the AppImage file itself, which its runtime names in `$APPIMAGE`, is the
/// program to start. Every program an AppImage starts inherits the variable,
/// so it counts only while this program runs from that AppImage's mount,
/// `$APPDIR`. An AppImage that was moved or removed while it ran gives an
/// error rather than the path in its mount, which would be gone as well.
pub fn executable() -> std::io::Result<PathBuf> {
    let program = std::env::current_exe()?;
    match origin_of(&program) {
        Origin::AppImage(appimage) => return Ok(appimage),
        Origin::MovedAppImage(appimage) => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!(
                    "{} was moved or removed while TypeWhisper ran",
                    appimage.display()
                ),
            ));
        }
        Origin::Plain => {}
    }
    if program.exists() {
        return Ok(program);
    }
    program
        .to_str()
        .and_then(|path| path.strip_suffix(" (deleted)"))
        .map(PathBuf::from)
        .filter(|path| path.exists())
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("{} is gone", program.display()),
            )
        })
}

/// Where a program runs from.
#[derive(Debug, PartialEq, Eq)]
enum Origin {
    /// From the mount of this AppImage file.
    AppImage(PathBuf),
    /// From the mount of an AppImage whose file, named here, is no longer
    /// there.
    MovedAppImage(PathBuf),
    /// From a file of its own, which includes an AppDir that the user
    /// extracted and started without the AppImage runtime.
    Plain,
}

fn origin_of(program: &Path) -> Origin {
    let var = |name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    origin_for(program, var("APPIMAGE"), var("APPDIR"))
}

fn origin_for(program: &Path, appimage: Option<PathBuf>, appdir: Option<PathBuf>) -> Origin {
    let (Some(appimage), Some(appdir)) = (appimage, appdir) else {
        return Origin::Plain;
    };
    if !appdir.is_absolute() || !program.starts_with(&appdir) {
        return Origin::Plain;
    }
    if appimage.is_absolute() && appimage.is_file() {
        Origin::AppImage(appimage)
    } else {
        Origin::MovedAppImage(appimage)
    }
}

/// True for an AppImage file of type 1 or 2: an ELF file with the AppImage
/// spec's magic `AI` and the type in the padding of its ELF header, bytes 8
/// to 10. A file that cannot be read is none.
pub fn is_appimage(path: &Path) -> bool {
    use std::io::Read;
    let mut header = [0; 11];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .is_ok()
        && header[..4] == *b"\x7fELF"
        && header[8..10] == *b"AI"
        && matches!(header[10], 1 | 2)
}

/// The folder in the data folder that holds a folder for each plugin.
const PLUGIN_DATA: &str = "plugin-data";

/// `plugin-data/<plugin ID>` in the data folder, the folder the host gives
/// the plugin for its models. Created on first use for the user alone.
pub fn plugin_data_dir(plugin_id: &str) -> std::io::Result<PathBuf> {
    let dir = plugin_data_path(plugin_id)?;
    files::create_private_folder(&dir)?;
    Ok(dir)
}

/// Where [`plugin_data_dir`] is, without creating it, such as to remove it.
pub fn plugin_data_path(plugin_id: &str) -> std::io::Result<PathBuf> {
    Ok(data_dir()?
        .join(PLUGIN_DATA)
        .join(plugin_folder_name(plugin_id)?))
}

/// The plugin ID as one folder name. The plugin host only runs plugins with
/// plain IDs; this keeps any other ID, such as `../x` or `/home`, from naming
/// a folder outside `plugin-data` all the same.
fn plugin_folder_name(plugin_id: &str) -> std::io::Result<&str> {
    let mut parts = Path::new(plugin_id).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(_)), None) if !plugin_id.starts_with('.') => Ok(plugin_id),
        _ => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("the plugin ID {plugin_id:?} is no folder name"),
        )),
    }
}

/// Makes the app's folders, and the files right in them, the user's alone.
/// Versions before left them to the umask, which usually lets every user
/// read them. The folders around them, such as `~/.config`, keep their
/// modes. Failures are logged; the app works on without.
pub fn make_app_files_private() {
    let mut failures = Vec::new();
    for dir in [config_dir(), state_dir(), data_dir()] {
        match dir {
            Ok(dir) => failures.extend(files::make_tree_private(&dir)),
            Err(error) => eprintln!("typewhisper: finding the app's folders: {error}"),
        }
    }
    if let Ok(data) = data_dir() {
        let plugin_data = data.join(PLUGIN_DATA);
        if let Err(error) = files::make_folder_private(&plugin_data)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            failures.push((plugin_data, error));
        }
    }
    for (path, error) in failures {
        eprintln!(
            "typewhisper: making {} private to the user: {error}",
            path.display()
        );
    }
}

/// Whether `signal` is ignored, as `nohup` leaves SIGHUP for the program it
/// starts. A handler installed for it, such as GLib's Unix signal source,
/// would replace that choice, so the caller leaves such a signal alone.
pub fn signal_ignored(signal: i32) -> bool {
    let mut current = std::mem::MaybeUninit::<libc::sigaction>::zeroed();
    // SAFETY: a null new action only reads the current one into `current`.
    let read = unsafe { libc::sigaction(signal, std::ptr::null(), current.as_mut_ptr()) };
    // SAFETY: sigaction filled `current` when it returned 0, and zeroed
    // memory is a valid sigaction otherwise.
    read == 0 && unsafe { current.assume_init() }.sa_sigaction == libc::SIG_IGN
}

/// The XDG base directory spec treats empty and relative values as unset.
/// A missing base folder is created with the umask's mode, as before; the
/// app's folder in it is the user's alone.
fn xdg_dir(variable: &str, fallback: &str) -> std::io::Result<PathBuf> {
    let base = std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(fallback)))
        .ok_or_else(|| std::io::Error::other(format!("neither {variable} nor HOME is set")))?;
    app_dir(&base)
}

fn app_dir(base: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(base)?;
    let dir = base.join("typewhisper");
    files::create_private_folder(&dir)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_plugin_folders_only_by_plain_ids() {
        assert_eq!(
            super::plugin_folder_name("com.typewhisper.groq").unwrap(),
            "com.typewhisper.groq"
        );
        for id in ["../x", "a/b", "/abs", "", ".", "..", ".hidden"] {
            assert!(super::plugin_folder_name(id).is_err(), "{id:?}");
        }
    }

    #[test]
    fn sees_an_ignored_signal() {
        // SIGURG is ignored by default and nothing in the tests handles it.
        // SAFETY: setting a disposition changes no memory.
        let before = unsafe { libc::signal(libc::SIGURG, libc::SIG_IGN) };
        assert!(super::signal_ignored(libc::SIGURG));
        unsafe { libc::signal(libc::SIGURG, libc::SIG_DFL) };
        assert!(!super::signal_ignored(libc::SIGURG));
        unsafe { libc::signal(libc::SIGURG, before) };
        assert!(!super::signal_ignored(-1));
    }
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_app_folder_is_private_and_its_base_is_not_changed() {
        let root = std::env::temp_dir().join(format!("tw-app-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let base = root.join("config");
        let mode =
            |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let dir = super::app_dir(&base).unwrap();
        assert_eq!(dir, base.join("typewhisper"));
        assert_eq!(mode(&dir), 0o700);
        // The umask decides, as for any other folder.
        let other = root.join("other");
        std::fs::create_dir(&other).unwrap();
        assert_eq!(mode(&base), mode(&other));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_appimage_counts_only_for_the_program_in_it() {
        use super::Origin;
        use std::path::{Path, PathBuf};
        let appimage = std::env::current_exe().unwrap();
        let some = |p: &Path| Some(p.to_path_buf());
        let mount = PathBuf::from("/tmp/.mount_TypeWhAbc");
        let inside = mount.join("usr/bin/typewhisper");
        assert_eq!(
            super::origin_for(&inside, some(&appimage), some(&mount)),
            Origin::AppImage(appimage.clone())
        );
        // Inherited from an AppImage that started this program elsewhere.
        let native = Path::new("/usr/bin/typewhisper");
        assert_eq!(
            super::origin_for(native, some(&appimage), some(&mount)),
            Origin::Plain
        );
        assert_eq!(
            super::origin_for(&inside, some(&appimage), None),
            Origin::Plain
        );
        assert_eq!(
            super::origin_for(&inside, some(&appimage), some(Path::new("relative"))),
            Origin::Plain
        );
        // An extracted AppDir started by its AppRun, without the runtime.
        assert_eq!(
            super::origin_for(&inside, None, some(&mount)),
            Origin::Plain
        );
        // The AppImage was moved or removed while it ran.
        assert_eq!(
            super::origin_for(&inside, some(Path::new("/gone")), some(&mount)),
            Origin::MovedAppImage(PathBuf::from("/gone"))
        );
        assert_eq!(
            super::origin_for(&inside, some(Path::new("gone")), some(&mount)),
            Origin::MovedAppImage(PathBuf::from("gone"))
        );
    }

    #[test]
    fn knows_an_appimage_by_its_magic() {
        let dir = std::env::temp_dir().join(format!("tw-appimage-magic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let header = |kind: u8| {
            let mut bytes = b"\x7fELF\x02\x01\x01\x00AI".to_vec();
            bytes.push(kind);
            bytes.extend_from_slice(&[0; 53]);
            bytes
        };
        assert!(super::is_appimage(&file("type2", &header(2))));
        assert!(super::is_appimage(&file("type1", &header(1))));
        assert!(!super::is_appimage(&file("type3", &header(3))));
        assert!(!super::is_appimage(&file(
            "short",
            b"\x7fELF\x02\x01\x01\x00AI"
        )));
        assert!(!super::is_appimage(&file("script", b"#!/bin/sh\nexit 0\n")));
        assert!(!super::is_appimage(&dir.join("missing")));
        assert!(!super::is_appimage(&dir));
        assert!(!super::is_appimage(&std::env::current_exe().unwrap()));
        let _ = std::fs::remove_dir_all(dir);
    }
}
