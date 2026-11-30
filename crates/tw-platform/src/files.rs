//! Files and folders that only the user can read. The app's settings name
//! servers and models, its state holds the desktop's grants, and its data
//! holds the plugins' files and what the user dictated, so none of it is left
//! to the umask, which usually lets every user read it.

use std::ffi::OsString;
use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub const FOLDER_MODE: u32 = 0o700;
pub const FILE_MODE: u32 = 0o600;

/// Creates `dir` and its missing parents for the user alone. A folder that
/// is there already keeps its mode.
pub fn create_private_folder(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(FOLDER_MODE)
        .create(dir)
}

/// Makes the folder the user's alone, if it was not. A link is followed,
/// to the folder the app uses.
pub fn make_folder_private(dir: &Path) -> io::Result<()> {
    let metadata = fs::metadata(dir)?;
    if !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!("{} is not a folder", dir.display()),
        ));
    }
    set_mode(dir, &metadata, FOLDER_MODE)
}

/// Makes a file the user's alone, if it was not. Anything but a regular
/// file, a link included, is left as it is.
pub fn make_file_private(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() {
        return Ok(());
    }
    set_mode(path, &metadata, FILE_MODE)
}

fn set_mode(path: &Path, metadata: &fs::Metadata, mode: u32) -> io::Result<()> {
    if metadata.permissions().mode() & 0o777 == mode {
        return Ok(());
    }
    fs::set_permissions(path, Permissions::from_mode(mode))
}

/// Creates a new file for the user alone, for writing. Fails if something
/// is there already, a link included. The umask can only take bits away.
pub fn create_private_file(path: &Path) -> io::Result<File> {
    File::options()
        .write(true)
        .create_new(true)
        .mode(FILE_MODE)
        .open(path)
}

/// Writes `contents` to `path` for the user alone. It goes to a temporary
/// file next to it first, which is the user's alone from the start, so a
/// crash leaves the old or the new file, and no other user ever sees the
/// contents.
pub fn write_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    write_private_with(path, |file| file.write_all(contents))
}

/// Copies the file `source` to `path` as [`write_private`] writes, a piece
/// at a time, so that a large file is not read into memory at once.
pub fn copy_private(source: &Path, path: &Path) -> io::Result<()> {
    let mut from = File::open(source)?;
    write_private_with(path, |file| io::copy(&mut from, file).map(drop))
}

fn write_private_with(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    write_through(&temporary_path(path)?, path, write)
}

/// Writes `temporary` and renames it to `path`.
fn write_through(
    temporary: &Path,
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let written = (|| {
        // One that a crash of a process with this pid left behind may be
        // readable by others.
        match fs::remove_file(temporary) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let mut file = create_private_file(temporary)?;
        write(&mut file)?;
        file.sync_all()?;
        fs::rename(temporary, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(temporary);
        return written;
    }
    sync_folder(path);
    written
}

/// Syncs the folder of `path`, so that a rename into it survives a power
/// loss: syncing the file alone does not make its new name durable. The
/// file is in place already, so a folder that cannot be synced, as on some
/// FUSE and network file systems, does not make the write fail.
fn sync_folder(path: &Path) {
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    if let Ok(folder) = File::open(folder) {
        let _ = folder.sync_all();
    }
}

/// The file to write in place of `path`: the target of a link, so that the
/// link stays, or `path` itself when it is no link or its target is gone.
pub fn link_target(path: &Path) -> PathBuf {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
        }
        _ => path.to_owned(),
    }
}

/// Moves a file the app cannot use out of the way, to
/// `<name>.<tag>-<yyyymmddThhmmssZ>` next to it, with `-1`, `-2` and so on
/// added when that name is taken, so that an earlier copy is never
/// replaced. Gives the new path. The file keeps its mode. A link is moved
/// itself, not its target: see [`copy_aside`] for that.
pub fn set_aside(path: &Path, tag: &str) -> io::Result<PathBuf> {
    set_aside_at(path, tag, std::time::SystemTime::now())
}

fn set_aside_at(path: &Path, tag: &str, time: std::time::SystemTime) -> io::Result<PathBuf> {
    // The app runs once per user, so nothing takes the name between the
    // look and the rename.
    place_aside(path, tag, time, |aside| match fs::symlink_metadata(aside) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::rename(path, aside),
        Err(error) => Err(error),
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
    })
}

/// Copies `source` to an aside name for `beside`, as [`set_aside`] would
/// name it, and leaves `source` as it is. For the target of a link: moving
/// the link would leave a regular file in its place at the next save, and
/// moving the target would leave the link pointing nowhere. The copy keeps
/// the mode of `source`. Gives the new path.
pub fn copy_aside(source: &Path, beside: &Path, tag: &str) -> io::Result<PathBuf> {
    let mut from = File::open(source)?;
    let mode = from.metadata()?.permissions().mode() & 0o7777;
    place_aside(beside, tag, std::time::SystemTime::now(), |aside| {
        let mut to = File::options()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(aside)?;
        let copied = (|| {
            io::copy(&mut from, &mut to)?;
            // The umask may have taken bits from the mode.
            to.set_permissions(Permissions::from_mode(mode))?;
            to.sync_all()
        })();
        if copied.is_err() {
            let _ = fs::remove_file(aside);
        }
        copied
    })
}

/// Tries `place` on `<name of path>.<tag>-<stamp>`, then with `-1`, `-2`
/// and so on, while it reports the name as taken.
fn place_aside(
    path: &Path,
    tag: &str,
    time: std::time::SystemTime,
    mut place: impl FnMut(&Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} has no file name", path.display()),
        )
    })?;
    let base = format!("{}.{tag}-{}", name.to_string_lossy(), utc_stamp(time));
    for n in 0u32.. {
        let mut aside = OsString::from(&base);
        if n > 0 {
            aside.push(format!("-{n}"));
        }
        let aside = path.with_file_name(aside);
        match place(&aside) {
            Ok(()) => return Ok(aside),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    unreachable!("a free name is found before the counter runs out")
}

/// `yyyymmddThhmmssZ` in UTC, which sorts by time and says it is UTC.
fn utc_stamp(time: std::time::SystemTime) -> String {
    let seconds = time
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (year, month, day) = civil_date((seconds / 86_400) as i64);
    let rest = seconds % 86_400;
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// The calendar date of a day since 1970-01-01 (Howard Hinnant's
/// algorithm), for file names with a date, as the app has no date library.
pub fn civil_date(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// `settings.json` gives `settings.json.<pid>-<n>.tmp`, a name of this
/// process and this write alone. Two processes, or two threads, writing the
/// same file at once then each rename a whole file of their own, and the
/// last one wins, rather than one removing or renaming the other's half
/// written file.
fn temporary_path(path: &Path) -> io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let mut name = OsString::from(path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} has no file name", path.display()),
        )
    })?);
    name.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        WRITES.fetch_add(1, Ordering::Relaxed)
    ));
    Ok(path.with_file_name(name))
}

/// Makes `dir` and the files right in it the user's alone. Folders in it
/// keep their modes; the folder makes them private.
pub(crate) fn make_tree_private(dir: &Path) -> Vec<(PathBuf, io::Error)> {
    let mut failures = Vec::new();
    if let Err(error) = make_folder_private(dir) {
        failures.push((dir.to_owned(), error));
        return failures;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            failures.push((dir.to_owned(), error));
            return failures;
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Err(error) = make_file_private(&path) {
            failures.push((path, error));
        }
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("tw-files-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn creates_folders_for_the_user_alone() {
        let folder = Folder::new("create");
        let dir = folder.0.join("a").join("b");
        create_private_folder(&dir).unwrap();
        assert_eq!(mode(&folder.0.join("a")), 0o700);
        assert_eq!(mode(&dir), 0o700);
        // The folder around them is not the app's to change.
        assert_eq!(mode(&folder.0), 0o755);

        fs::set_permissions(&dir, Permissions::from_mode(0o755)).unwrap();
        create_private_folder(&dir).unwrap();
        assert_eq!(mode(&dir), 0o755);
        make_folder_private(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
    }

    #[test]
    fn writes_files_for_the_user_alone() {
        let folder = Folder::new("write");
        let path = folder.0.join("settings.json");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();

        write_private(&path, b"new").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(mode(&path), 0o600);
        assert_eq!(leftovers(&folder.0), 0);
    }

    #[test]
    fn copies_files_for_the_user_alone() {
        let folder = Folder::new("copy");
        let source = folder.0.join("chime.ogg");
        fs::write(&source, vec![7u8; 200_000]).unwrap();
        fs::set_permissions(&source, Permissions::from_mode(0o644)).unwrap();
        let path = folder.0.join("copy.ogg");

        copy_private(&source, &path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), vec![7u8; 200_000]);
        assert_eq!(mode(&path), 0o600);
        assert_eq!(leftovers(&folder.0), 0);
        assert!(copy_private(&folder.0.join("missing"), &path).is_err());
    }

    #[test]
    fn the_temporary_file_is_private_from_the_start() {
        let folder = Folder::new("temporary");
        let path = folder.0.join("hotkeys.json");
        let temporary = temporary_path(&path).unwrap();
        let name = temporary.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(&format!("hotkeys.json.{}-", std::process::id())));
        assert!(name.ends_with(".tmp"));
        assert_ne!(temporary_path(&path).unwrap(), temporary);
        let file = create_private_file(&temporary).unwrap();
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        drop(file);

        // One left by a crash, readable by others, is not reused.
        fs::set_permissions(&temporary, Permissions::from_mode(0o644)).unwrap();
        write_through(&temporary, &path, |file| file.write_all(b"{}")).unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(leftovers(&folder.0), 0);
    }

    fn leftovers(dir: &Path) -> usize {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count()
    }

    #[test]
    fn writers_at_the_same_time_leave_a_whole_file() {
        let folder = Folder::new("race");
        let path = folder.0.join("app.desktop");
        let contents: Vec<Vec<u8>> = (0..8u8).map(|n| vec![b'a' + n; 64 * 1024]).collect();
        std::thread::scope(|scope| {
            for bytes in &contents {
                let path = &path;
                scope.spawn(move || {
                    for _ in 0..20 {
                        write_private(path, bytes).unwrap();
                    }
                });
            }
        });
        let written = fs::read(&path).unwrap();
        assert!(contents.contains(&written));
        assert_eq!(leftovers(&folder.0), 0);
    }

    #[test]
    fn a_link_in_place_of_the_temporary_file_is_not_followed() {
        let folder = Folder::new("link");
        let outside = folder.0.join("outside");
        fs::write(&outside, "keep").unwrap();
        fs::set_permissions(&outside, Permissions::from_mode(0o644)).unwrap();
        let path = folder.0.join("token");
        let temporary = temporary_path(&path).unwrap();
        std::os::unix::fs::symlink(&outside, &temporary).unwrap();

        write_through(&temporary, &path, |file| file.write_all(b"secret")).unwrap();
        assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
        assert_eq!(mode(&outside), 0o644);
        assert_eq!(fs::read_to_string(&path).unwrap(), "secret");
        assert_eq!(mode(&path), 0o600);
    }

    #[test]
    fn makes_an_existing_folder_and_its_files_private() {
        let folder = Folder::new("existing");
        let dir = folder.0.join("typewhisper");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, Permissions::from_mode(0o755)).unwrap();
        let file = dir.join("settings.json");
        fs::write(&file, "{}").unwrap();
        fs::set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
        let inner = dir.join("plugins");
        fs::create_dir(&inner).unwrap();
        fs::set_permissions(&inner, Permissions::from_mode(0o755)).unwrap();
        let outside = folder.0.join("outside");
        fs::write(&outside, "").unwrap();
        fs::set_permissions(&outside, Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("link")).unwrap();

        assert!(make_tree_private(&dir).is_empty());
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(&inner), 0o755);
        assert_eq!(mode(&outside), 0o644);
        assert_eq!(mode(&folder.0), 0o755);
    }

    #[test]
    fn dates_files_in_utc() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(20_513), (2026, 3, 1));
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_005);
        assert_eq!(utc_stamp(time), "20270115T080005Z");
    }

    #[test]
    fn sets_a_file_aside_without_replacing_an_earlier_copy() {
        let folder = Folder::new("aside");
        let path = folder.0.join("settings.json");
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_005);
        let mut asides = Vec::new();
        for text in ["first", "second", "third"] {
            fs::write(&path, text).unwrap();
            fs::set_permissions(&path, Permissions::from_mode(0o600)).unwrap();
            asides.push(set_aside_at(&path, "broken", time).unwrap());
            assert!(!path.exists());
        }
        let names: Vec<_> = asides
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            names,
            [
                "settings.json.broken-20270115T080005Z",
                "settings.json.broken-20270115T080005Z-1",
                "settings.json.broken-20270115T080005Z-2",
            ]
        );
        assert_eq!(fs::read_to_string(&asides[0]).unwrap(), "first");
        assert_eq!(fs::read_to_string(&asides[2]).unwrap(), "third");
        assert_eq!(mode(&asides[1]), 0o600);
        assert!(set_aside(&path, "broken").is_err());
    }

    #[test]
    fn copies_a_file_aside_and_leaves_it() {
        let folder = Folder::new("copy-aside");
        let source = folder.0.join("dotfiles.json");
        fs::write(&source, "broken,").unwrap();
        fs::set_permissions(&source, Permissions::from_mode(0o640)).unwrap();
        let beside = folder.0.join("settings.json");
        let first = copy_aside(&source, &beside, "broken").unwrap();
        let second = copy_aside(&source, &beside, "broken").unwrap();
        assert_ne!(first, second);
        for aside in [&first, &second] {
            assert_eq!(aside.parent(), Some(folder.0.as_path()));
            assert!(
                aside
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("settings.json.broken-")
            );
            assert_eq!(fs::read_to_string(aside).unwrap(), "broken,");
            assert_eq!(mode(aside), 0o640);
        }
        assert_eq!(fs::read_to_string(&source).unwrap(), "broken,");
        assert!(copy_aside(&folder.0.join("gone"), &beside, "broken").is_err());
    }

    #[test]
    fn writes_through_a_link_to_its_target() {
        let folder = Folder::new("follow");
        let target = folder.0.join("dotfiles-settings.json");
        fs::write(&target, "old").unwrap();
        let path = folder.0.join("settings.json");
        std::os::unix::fs::symlink(&target, &path).unwrap();
        assert_eq!(link_target(&path), fs::canonicalize(&target).unwrap());
        write_private(&link_target(&path), b"new").unwrap();
        assert!(
            fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");

        // A link whose target is gone is replaced.
        fs::remove_file(&target).unwrap();
        assert_eq!(link_target(&path), path);
        let plain = folder.0.join("plain");
        assert_eq!(link_target(&plain), plain);
    }

    #[test]
    fn a_missing_folder_is_reported() {
        let folder = Folder::new("missing");
        let failures = make_tree_private(&folder.0.join("nothing"));
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].1.kind(), io::ErrorKind::NotFound);
    }
}
