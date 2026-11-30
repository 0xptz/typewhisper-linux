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

use std::path::{Path, PathBuf};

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
/// `$APPDIR`.
pub fn executable() -> std::io::Result<PathBuf> {
    let program = std::env::current_exe()?;
    if let Some(appimage) = appimage_of(&program) {
        return Ok(appimage);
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

/// The AppImage that `program` runs from, if any.
fn appimage_of(program: &std::path::Path) -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    appimage_for(program, var("APPIMAGE"), var("APPDIR"))
}

fn appimage_for(
    program: &std::path::Path,
    appimage: Option<PathBuf>,
    appdir: Option<PathBuf>,
) -> Option<PathBuf> {
    let (appimage, appdir) = (appimage?, appdir?);
    (appimage.is_absolute()
        && appimage.is_file()
        && appdir.is_absolute()
        && program.starts_with(&appdir))
    .then_some(appimage)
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
    Ok(data_dir()?.join(PLUGIN_DATA).join(plugin_id))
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
        use std::path::{Path, PathBuf};
        let appimage = std::env::current_exe().unwrap();
        let some = |p: &Path| Some(p.to_path_buf());
        let mount = PathBuf::from("/tmp/.mount_TypeWhAbc");
        let inside = mount.join("usr/bin/typewhisper");
        assert_eq!(
            super::appimage_for(&inside, some(&appimage), some(&mount)),
            Some(appimage.clone())
        );
        // Inherited from an AppImage that started this program elsewhere.
        let native = Path::new("/usr/bin/typewhisper");
        assert_eq!(
            super::appimage_for(native, some(&appimage), some(&mount)),
            None
        );
        assert_eq!(super::appimage_for(&inside, some(&appimage), None), None);
        assert_eq!(
            super::appimage_for(&inside, some(Path::new("/gone")), some(&mount)),
            None
        );
    }
}
