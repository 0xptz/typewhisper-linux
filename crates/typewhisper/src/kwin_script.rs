//! Focus reports on KDE Plasma. KWin names the active window only to its own
//! scripts, so TypeWhisper loads one that calls `WindowActivatedWithId` on the
//! app whenever another window becomes active, and unloads it when the app
//! quits.
//!
//! The app watches `org.kde.KWin` for as long as it runs and loads the script
//! each time the name gets an owner: at the start, when KWin starts after the
//! app, and when KWin restarts (a crash, `kwin_x11 --replace`), as a new KWin
//! has none of the old one's scripts. The calls go to the unique name the
//! watch reported, so a load meant for a KWin that went never reaches the
//! next one. KWin claims its name a moment before `/Scripting` exists, so the
//! first calls are tried again a few times, see [`ATTEMPTS`].
//!
//! KWin gives a new script the ID `scripts.size()` and exports it at
//! `/Scripting/Script<id>`, without checking that the path is free. Once
//! another client's script with a lower ID was unloaded, a new script can get
//! the ID of a script that still runs; `run` then reaches that script, which
//! ignores it, and ours never starts. The script reports the active window as
//! soon as it starts, so a missing first report gives that away: the dead
//! script stays loaded, which moves the next ID on, and the script is loaded
//! again under the next of [`NAMES`]. If none of them reports, the app runs
//! without KWin reports, as inside Flatpak.
//!
//! A script left over from a run that crashed is kept when it has one of
//! [`NAMES`]: it reports to whichever instance owns the app's bus name. It
//! sends no first report, so until the next window activation the app does
//! not know the window that was already active; and a leftover that never
//! started (a crash during the load, or one that hit the collision above)
//! stays silent until KWin restarts, which cannot be told from outside.
//! Unloading it first instead would open the hole that causes the collision.
//! Names of earlier versions of the script, in [`FORMER`], are unloaded once
//! the current one runs.
//!
//! A `loadScript` that times out may still load the script once KWin gets to
//! it, without running it. It counts as loaded, so the attempt unloads it
//! again. KWin only marks an unloaded script for deletion and drops it once
//! it is back in its event loop, so a check it handles right after the
//! unload may still find the script. The attempt therefore asks
//! `isScriptLoaded` until the script is gone, for up to [`TIMEOUT_MS`], and
//! the load never takes a name it may have loaded itself for a leftover: a
//! name still loaded after the wait is passed over for the next one.
//!
//! In a Plasma session the app trusts the owner of `org.kde.KWin`. Elsewhere,
//! where usually no KWin runs, any program on the session bus could claim the
//! name to report false windows, so there the owner counts only when its
//! program is `kwin_x11` or `kwin_wayland` and belongs to root, see
//! [`runs_kwin`]: KWin as the window manager of LXQt, for instance. A KWin
//! whose program the app may not read is not trusted there. Inside Flatpak
//! the app may not talk to KWin, so there are no reports there. The script
//! uses the Plasma 6 API.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gtk::gio;
use gtk::glib::{self, prelude::ToVariant};

use crate::shell_bridge;

pub const KWIN: &str = "org.kde.KWin";
const SCRIPTING_PATH: &str = "/Scripting";
const SCRIPTING: &str = "org.kde.kwin.Scripting";
/// The names KWin knows the script by, tried in turn when one does not start.
/// A change to [`source`] needs new names, and the old ones go to [`FORMER`],
/// so that an updated app replaces a leftover of the old script.
const NAMES: [&str; 4] = [
    "typewhisper-focus",
    "typewhisper-focus-2",
    "typewhisper-focus-3",
    "typewhisper-focus-4",
];
/// Names of earlier versions of the script.
const FORMER: &[&str] = &[];
/// Tests use a short one, so that a call KWin does not answer ends quickly.
const TIMEOUT_MS: i32 = if cfg!(test) { 500 } else { 2000 };
/// When the attempts to load the script start, counted from the moment KWin
/// claimed its name. Each call may take up to [`TIMEOUT_MS`] on top.
const ATTEMPTS: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_millis(250),
    Duration::from_secs(1),
    Duration::from_secs(2),
];
/// How long a script that started has to send its first report.
const FIRST_REPORT: Duration = Duration::from_secs(2);

fn source() -> String {
    format!(
        r#"// Reports the active window to TypeWhisper, which loaded this script.
function report(window) {{
    callDBus("{service}", "{path}", "{interface}", "WindowActivatedWithId",
        window ? String(window.desktopFileName || window.resourceClass || "") : "",
        window ? String(window.caption || "") : "",
        window ? String(window.internalId) : "");
}}
workspace.windowActivated.connect(report);
report(workspace.activeWindow);
"#,
        service = crate::APP_ID,
        path = shell_bridge::PATH,
        interface = shell_bridge::INTERFACE,
    )
}

/// KWin reads the file when the script starts, so it stays until the unload.
fn script_path() -> PathBuf {
    glib::user_runtime_dir()
        .join("typewhisper")
        .join("kwin-focus.js")
}

/// The app may talk to KWin: it does not run inside Flatpak.
pub fn available() -> bool {
    std::env::var_os("FLATPAK_ID").is_none()
}

fn in_plasma() -> bool {
    plasma(
        std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref(),
        std::env::var_os("KDE_FULL_SESSION").is_some(),
    )
}

/// Plasma names itself `KDE` in `XDG_CURRENT_DESKTOP` and sets
/// `KDE_FULL_SESSION`.
fn plasma(current_desktop: Option<&str>, full_session: bool) -> bool {
    full_session
        || current_desktop
            .is_some_and(|desktops| desktops.split(':').any(|d| d.eq_ignore_ascii_case("KDE")))
}

/// Calls `appeared` with KWin's unique bus name each time `org.kde.KWin` gets
/// an owner that is KWin, and `vanished` when it loses one, also right away
/// when no KWin runs. When one KWin replaces another, `vanished` comes first.
/// Outside Plasma `appeared` waits for [`runs_kwin`], and an owner that left
/// meanwhile is dropped. The watch lasts until [`gio::bus_unwatch_name`].
pub fn watch(
    connection: &gio::DBusConnection,
    appeared: impl Fn(gio::DBusConnection, String) + 'static,
    vanished: impl Fn() + 'static,
) -> gio::WatcherId {
    watch_with(connection, in_plasma(), kwin_program, appeared, vanished)
}

/// `program` tells whether a `/proc/<pid>/exe` is KWin's.
fn watch_with(
    connection: &gio::DBusConnection,
    plasma: bool,
    program: fn(&Path) -> bool,
    appeared: impl Fn(gio::DBusConnection, String) + 'static,
    vanished: impl Fn() + 'static,
) -> gio::WatcherId {
    // Counts the owners seen, so that a check that ends late can tell that
    // its owner went.
    let owners = Rc::new(Cell::new(0u64));
    let appeared = Rc::new(appeared);
    let seen = Rc::clone(&owners);
    gio::bus_watch_name_on_connection(
        connection,
        KWIN,
        gio::BusNameWatcherFlags::NONE,
        move |connection, _, owner| {
            owners.set(owners.get() + 1);
            if plasma {
                appeared(connection, owner.to_owned());
                return;
            }
            let (owners, number) = (Rc::clone(&owners), owners.get());
            // The watch drops `appeared` when it ends.
            let appeared = Rc::downgrade(&appeared);
            let owner = owner.to_owned();
            glib::spawn_future_local(async move {
                let kwin = runs_kwin(&connection, &owner, program).await;
                if owners.get() != number {
                    return;
                }
                match appeared.upgrade() {
                    Some(appeared) if kwin => appeared(connection, owner),
                    Some(_) => eprintln!(
                        "typewhisper: {KWIN} belongs to a program that is not KWin; its window \
                         reports are ignored"
                    ),
                    None => {}
                }
            });
        },
        move |_, _| {
            seen.set(seen.get() + 1);
            vanished();
        },
    )
}

/// The process behind the unique bus name `owner` runs KWin's program,
/// installed by root, so not one a program of the user put there. KWin's
/// own process may forbid reading its program, which then counts as not.
async fn runs_kwin(
    connection: &gio::DBusConnection,
    owner: &str,
    program: fn(&Path) -> bool,
) -> bool {
    let reply = connection
        .call_future(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetConnectionUnixProcessID",
            Some(&(owner,).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            TIMEOUT_MS,
        )
        .await;
    let Some((pid,)) = reply.ok().and_then(|reply| reply.get::<(u32,)>()) else {
        return false;
    };
    program(Path::new(&format!("/proc/{pid}/exe")))
}

/// `exe` is a process's `/proc/<pid>/exe`.
fn kwin_program(exe: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let named = std::fs::read_link(exe).ok().is_some_and(|program| {
        program
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(kwin_name)
    });
    // The link leads to the program even once a package update replaced it.
    named && std::fs::metadata(exe).is_ok_and(|program| program.uid() == 0)
}

/// The file name of KWin's program, also as Nix wraps it and as the link
/// shows it once the file was replaced.
fn kwin_name(name: &str) -> bool {
    let name = name.strip_suffix(" (deleted)").unwrap_or(name);
    let name = name
        .strip_prefix('.')
        .and_then(|name| name.strip_suffix("-wrapped"))
        .unwrap_or(name);
    matches!(name, "kwin_x11" | "kwin_wayland")
}

/// Which knowledge of KWin is current. Each owner of `org.kde.KWin` starts a
/// generation; a load that finishes in a later one has nothing to say.
#[derive(Debug, Default)]
pub struct Tracker {
    generation: u64,
    loaded: bool,
}

impl Tracker {
    /// A new KWin owns the name. The script counts as loaded from now on, so
    /// that quitting during the load still unloads it.
    pub fn appeared(&mut self) -> u64 {
        self.generation += 1;
        self.loaded = true;
        self.generation
    }

    /// KWin went and took the script along. Gives whether it had one.
    pub fn vanished(&mut self) -> bool {
        self.generation += 1;
        std::mem::take(&mut self.loaded)
    }

    pub fn is_current(&self, generation: u64) -> bool {
        self.generation == generation
    }

    /// The load of `generation` failed.
    pub fn failed(&mut self, generation: u64) {
        if self.is_current(generation) {
            self.loaded = false;
        }
    }

    /// KWin may run the script, so the app unloads it when it quits.
    pub fn loaded(&self) -> bool {
        self.loaded
    }
}

/// How the script came to run.
#[derive(Debug, PartialEq, Eq)]
pub enum Loaded {
    /// Started under this name; its first report came.
    Started(&'static str),
    /// One from an earlier run was still loaded.
    Kept,
}

/// Loads and starts the script in the KWin with the unique bus name `kwin`.
/// `reports` counts the reports the bridge took from that KWin; `current`
/// turns false once the app no longer wants this load, which then stops.
pub async fn load(
    connection: &gio::DBusConnection,
    kwin: &str,
    reports: impl Fn() -> u64,
    current: impl Fn() -> bool,
) -> Result<Loaded, glib::Error> {
    load_with(
        connection,
        kwin,
        &reports,
        &current,
        &ATTEMPTS,
        FIRST_REPORT,
    )
    .await
}

async fn load_with(
    connection: &gio::DBusConnection,
    kwin: &str,
    reports: &dyn Fn() -> u64,
    current: &dyn Fn() -> bool,
    attempts: &[Duration],
    first_report: Duration,
) -> Result<Loaded, glib::Error> {
    let path = script_path();
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, source()));
    if let Err(error) = written {
        return Err(glib::Error::new(
            gio::IOErrorEnum::Failed,
            &format!("{}: {error}", path.display()),
        ));
    }
    let mut waited = Duration::ZERO;
    let mut result = Err(stopped());
    // Names this load may have left loaded in KWin. They are never taken for
    // a leftover of an earlier run.
    let mut ours = Vec::new();
    for (attempt, &at) in attempts.iter().enumerate() {
        glib::timeout_future(at.saturating_sub(waited)).await;
        waited = waited.max(at);
        if !current() {
            return Err(stopped());
        }
        result = attempt_load(
            connection,
            kwin,
            &path,
            &mut ours,
            reports,
            current,
            first_report,
        )
        .await;
        match &result {
            Err(error) if transient(error) && attempt + 1 < attempts.len() => {}
            _ => break,
        }
    }
    if result.is_err() && current() {
        let _ = std::fs::remove_file(&path);
    }
    result
}

/// One attempt. Scripts it loaded that do not run are unloaded again when it
/// gives up; `ours` holds the names that may still be loaded after that.
async fn attempt_load(
    connection: &gio::DBusConnection,
    kwin: &str,
    path: &Path,
    ours: &mut Vec<&'static str>,
    reports: &dyn Fn() -> u64,
    current: &dyn Fn() -> bool,
    first_report: Duration,
) -> Result<Loaded, glib::Error> {
    for name in NAMES {
        if ours.contains(&name) {
            continue;
        }
        if is_loaded(connection, kwin, name).await? {
            unload_former(connection, kwin).await;
            return Ok(Loaded::Kept);
        }
    }
    let mut loaded = Vec::new();
    let mut result = Err(glib::Error::new(
        gio::IOErrorEnum::Failed,
        "KWin did not start the focus script",
    ));
    for name in NAMES {
        if !current() {
            result = Err(stopped());
            break;
        }
        if ours.contains(&name) {
            // Unloaded by an earlier attempt, but perhaps not gone yet, in
            // which case KWin would refuse the name.
            if !matches!(is_loaded(connection, kwin, name).await, Ok(false)) {
                continue;
            }
            ours.retain(|&n| n != name);
        }
        let before = reports();
        let started = start(connection, kwin, path, name).await;
        if !matches!(started, Err((_, false))) {
            loaded.push(name);
            ours.push(name);
        }
        if let Err((error, _)) = started {
            result = Err(error);
            break;
        }
        if first_report_came(before, reports, first_report).await {
            unload_former(connection, kwin).await;
            return Ok(Loaded::Started(name));
        }
    }
    let left = unload_and_wait(connection, kwin, &loaded, current).await;
    ours.retain(|name| !loaded.contains(name) || left.contains(name));
    result
}

async fn is_loaded(
    connection: &gio::DBusConnection,
    kwin: &str,
    name: &str,
) -> Result<bool, glib::Error> {
    let reply = scripting(connection, kwin, "isScriptLoaded", (name,).to_variant()).await?;
    Ok(reply.get::<(bool,)>() == Some((true,)))
}

/// Unloads `names` and waits up to [`TIMEOUT_MS`] until KWin dropped them.
/// KWin deletes a script only once it is back in its event loop, so a call it
/// handles right after the unload, such as the next attempt's
/// `isScriptLoaded`, may still find it. Gives the names still loaded.
async fn unload_and_wait(
    connection: &gio::DBusConnection,
    kwin: &str,
    names: &[&'static str],
    current: &dyn Fn() -> bool,
) -> Vec<&'static str> {
    const STEP: Duration = Duration::from_millis(50);
    for name in names {
        let _ = scripting(connection, kwin, "unloadScript", (*name,).to_variant()).await;
    }
    let start = std::time::Instant::now();
    let within = Duration::from_millis(TIMEOUT_MS.unsigned_abs().into());
    let mut left = names.to_vec();
    loop {
        let mut still = Vec::new();
        for name in left {
            // An error says nothing; the name counts as loaded.
            if !matches!(is_loaded(connection, kwin, name).await, Ok(false)) {
                still.push(name);
            }
        }
        left = still;
        if left.is_empty() || !current() || start.elapsed() >= within {
            return left;
        }
        glib::timeout_future(STEP).await;
    }
}

/// Loads the script as `name` and runs it. The flag in the error tells
/// whether KWin may have loaded it: also when `loadScript` got no answer in
/// time, as KWin may still be busy with it.
async fn start(
    connection: &gio::DBusConnection,
    kwin: &str,
    path: &Path,
    name: &str,
) -> Result<(), (glib::Error, bool)> {
    let reply = scripting(
        connection,
        kwin,
        "loadScript",
        (path.to_string_lossy().as_ref(), name).to_variant(),
    )
    .await
    .map_err(|error| {
        let may_be_loaded = unanswered(&error);
        (error, may_be_loaded)
    })?;
    let id = reply.get::<(i32,)>().map_or(-1, |(id,)| id);
    if id < 0 {
        return Err((
            glib::Error::new(gio::IOErrorEnum::Failed, "KWin did not load the script"),
            false,
        ));
    }
    // Answered once KWin read the file; the script runs after that.
    connection
        .call_future(
            Some(kwin),
            &format!("{SCRIPTING_PATH}/Script{id}"),
            "org.kde.kwin.Script",
            "run",
            None,
            None,
            gio::DBusCallFlags::NONE,
            TIMEOUT_MS,
        )
        .await
        .map_err(|error| (error, true))?;
    Ok(())
}

async fn first_report_came(before: u64, reports: &dyn Fn() -> u64, within: Duration) -> bool {
    const STEP: Duration = Duration::from_millis(50);
    let mut waited = Duration::ZERO;
    loop {
        if reports() != before {
            return true;
        }
        if waited >= within {
            return false;
        }
        glib::timeout_future(STEP).await;
        waited += STEP;
    }
}

async fn unload_former(connection: &gio::DBusConnection, kwin: &str) {
    for name in FORMER {
        let _ = scripting(connection, kwin, "unloadScript", (*name,).to_variant()).await;
    }
}

/// KWin, or its `/Scripting`, is not there yet, or did not answer in time.
fn transient(error: &glib::Error) -> bool {
    use gio::DBusError as E;
    [
        E::UnknownObject,
        E::UnknownMethod,
        E::UnknownInterface,
        E::ServiceUnknown,
        E::NameHasNoOwner,
        E::NoReply,
        E::Timeout,
        E::TimedOut,
    ]
    .into_iter()
    .any(|kind| error.matches(kind))
        || error.matches(gio::IOErrorEnum::TimedOut)
}

/// The call may have reached KWin, which did not answer in time.
fn unanswered(error: &glib::Error) -> bool {
    use gio::DBusError as E;
    [E::NoReply, E::Timeout, E::TimedOut]
        .into_iter()
        .any(|kind| error.matches(kind))
        || error.matches(gio::IOErrorEnum::TimedOut)
}

fn stopped() -> glib::Error {
    glib::Error::new(gio::IOErrorEnum::Cancelled, "KWin changed meanwhile")
}

/// KWin went; the file was only for it.
pub fn forget() {
    let _ = std::fs::remove_file(script_path());
}

/// Unloads the script under each name it may have. Runs while the app quits,
/// so it waits for no answer: the calls only have to leave.
pub fn unload(connection: &gio::DBusConnection) {
    for name in NAMES.iter().chain(FORMER) {
        let message = gio::DBusMessage::new_method_call(
            Some(KWIN),
            SCRIPTING_PATH,
            Some(SCRIPTING),
            "unloadScript",
        );
        message.set_body(&(*name,).to_variant());
        message.set_flags(gio::DBusMessageFlags::NO_REPLY_EXPECTED);
        let _ = connection.send_message(&message, gio::DBusSendMessageFlags::NONE);
    }
    let _ = connection.flush_sync(None::<&gio::Cancellable>);
    forget();
}

async fn scripting(
    connection: &gio::DBusConnection,
    kwin: &str,
    method: &str,
    parameters: glib::Variant,
) -> Result<glib::Variant, glib::Error> {
    connection
        .call_future(
            Some(kwin),
            SCRIPTING_PATH,
            SCRIPTING,
            method,
            Some(&parameters),
            None,
            gio::DBusCallFlags::NONE,
            TIMEOUT_MS,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[test]
    fn script_calls_the_bridge() {
        let source = source();
        assert!(source.contains(r#"callDBus("com.typewhisper.TypeWhisper", "/com/typewhisper/TypeWhisper", "com.typewhisper.TypeWhisper.Shell", "WindowActivatedWithId","#));
        assert!(source.contains("String(window.internalId)"));
    }

    #[test]
    fn former_names_are_not_current() {
        assert!(FORMER.iter().all(|name| !NAMES.contains(name)));
    }

    #[test]
    fn a_new_kwin_starts_a_new_generation() {
        let mut tracker = Tracker::default();
        // GIO reports no KWin right away; there was no script to lose.
        assert!(!tracker.vanished());
        let first = tracker.appeared();
        assert!(tracker.loaded());
        // Restart: vanished, then appeared with the new owner.
        assert!(tracker.vanished());
        let second = tracker.appeared();
        assert_ne!(first, second);
        // The first load ends late and fails: that says nothing about now.
        assert!(!tracker.is_current(first));
        tracker.failed(first);
        assert!(tracker.loaded());
        tracker.failed(second);
        assert!(!tracker.loaded());
    }

    #[test]
    fn only_passing_errors_are_tried_again() {
        assert!(transient(&glib::Error::new(
            gio::DBusError::UnknownObject,
            ""
        )));
        assert!(transient(&glib::Error::new(
            gio::DBusError::ServiceUnknown,
            ""
        )));
        assert!(transient(&glib::Error::new(gio::IOErrorEnum::TimedOut, "")));
        assert!(!transient(&glib::Error::new(
            gio::DBusError::AccessDenied,
            ""
        )));
        assert!(!transient(&glib::Error::new(gio::IOErrorEnum::Failed, "")));
    }

    #[test]
    fn only_unanswered_calls_may_have_loaded_the_script() {
        assert!(unanswered(&glib::Error::new(gio::DBusError::NoReply, "")));
        assert!(unanswered(&glib::Error::new(
            gio::IOErrorEnum::TimedOut,
            ""
        )));
        assert!(!unanswered(&glib::Error::new(
            gio::DBusError::UnknownObject,
            ""
        )));
    }

    #[test]
    fn only_kwins_program_is_kwin() {
        assert!(kwin_name("kwin_x11"));
        assert!(kwin_name("kwin_wayland"));
        assert!(kwin_name("kwin_x11 (deleted)"));
        assert!(kwin_name(".kwin_wayland-wrapped"));
        assert!(!kwin_name("kwin"));
        assert!(!kwin_name("kwin_x11.sh"));
        assert!(!kwin_name("python3"));
        // The test runs a program of the user, not KWin.
        assert!(!kwin_program(Path::new("/proc/self/exe")));
        assert!(!kwin_program(Path::new("/proc/0/exe")));
    }

    #[test]
    fn a_plasma_session_names_itself() {
        assert!(plasma(Some("KDE"), false));
        assert!(plasma(Some("ubuntu:KDE"), false));
        assert!(plasma(None, true));
        assert!(!plasma(Some("X-Cinnamon"), false));
        assert!(!plasma(Some("ubuntu:GNOME"), false));
        assert!(!plasma(None, false));
    }

    const FAKE_XML: &str = r#"<node>
  <interface name="org.kde.kwin.Scripting">
    <method name="loadScript"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="i" direction="out"/></method>
    <method name="isScriptLoaded"><arg type="s" direction="in"/><arg type="b" direction="out"/></method>
    <method name="unloadScript"><arg type="s" direction="in"/><arg type="b" direction="out"/></method>
  </interface>
  <interface name="org.kde.kwin.Script">
    <method name="run"/>
  </interface>
</node>"#;

    /// A KWin script as the fake knows it.
    struct FakeScript {
        name: String,
        running: bool,
    }

    /// KWin's scripting as far as the loader sees it, with its flaw: a new
    /// script gets the ID `scripts.len()`, and its path keeps the script that
    /// held it first.
    #[derive(Default)]
    struct Kwin {
        scripts: Vec<Rc<RefCell<FakeScript>>>,
        paths: HashMap<u32, (Rc<RefCell<FakeScript>>, gio::RegistrationId)>,
        loads: Vec<String>,
        /// How many of the next loads KWin carries out without answering.
        unanswered: u32,
        held: Vec<gio::DBusMethodInvocation>,
        /// How long an unloaded script stays loaded, as KWin deletes it only
        /// once it is back in its event loop.
        delete_after: Duration,
        /// Reports of running TypeWhisper scripts, as the bridge counts them.
        reports: u64,
    }

    fn fake_kwin(connection: &gio::DBusConnection, kwin: &Rc<RefCell<Kwin>>, scripting: bool) {
        let node = gio::DBusNodeInfo::for_xml(FAKE_XML).unwrap();
        if scripting {
            let interface = node.lookup_interface(SCRIPTING).unwrap();
            let state = Rc::clone(kwin);
            connection
                .register_object(SCRIPTING_PATH, &interface)
                .method_call(move |connection, _, _, _, method, params, invocation| {
                    let mut kwin = state.borrow_mut();
                    match method {
                        "loadScript" => {
                            let (_, name) = params.get::<(String, String)>().unwrap();
                            if kwin.scripts.iter().any(|s| s.borrow().name == name) {
                                invocation.return_value(Some(&(-1i32,).to_variant()));
                                return;
                            }
                            kwin.loads.push(name.clone());
                            let id = u32::try_from(kwin.scripts.len()).unwrap();
                            let script = Rc::new(RefCell::new(FakeScript {
                                name,
                                running: false,
                            }));
                            kwin.scripts.push(Rc::clone(&script));
                            kwin.paths.entry(id).or_insert_with(|| {
                                let registration =
                                    register_script(&connection, id, &script, &state);
                                (script, registration)
                            });
                            if kwin.unanswered > 0 {
                                kwin.unanswered -= 1;
                                kwin.held.push(invocation);
                            } else {
                                invocation.return_value(Some(&(id as i32,).to_variant()));
                            }
                        }
                        "isScriptLoaded" => {
                            let (name,) = params.get::<(String,)>().unwrap();
                            let loaded = kwin.scripts.iter().any(|s| s.borrow().name == name);
                            invocation.return_value(Some(&(loaded,).to_variant()));
                        }
                        "unloadScript" => {
                            let (name,) = params.get::<(String,)>().unwrap();
                            let found = kwin.scripts.iter().any(|s| s.borrow().name == name);
                            // KWin only calls deleteLater; the script leaves
                            // its list once KWin is back in its event loop.
                            let (state, connection) = (Rc::clone(&state), connection.clone());
                            let delay = kwin.delete_after;
                            glib::MainContext::ref_thread_default().spawn_local(async move {
                                glib::timeout_future(delay).await;
                                let mut kwin = state.borrow_mut();
                                kwin.scripts.retain(|s| s.borrow().name != name);
                                // An unloaded script frees its path.
                                let freed: Vec<u32> = kwin
                                    .paths
                                    .iter()
                                    .filter(|(_, (script, _))| script.borrow().name == name)
                                    .map(|(id, _)| *id)
                                    .collect();
                                for id in freed {
                                    let (_, registration) = kwin.paths.remove(&id).unwrap();
                                    connection.unregister_object(registration).unwrap();
                                }
                            });
                            invocation.return_value(Some(&(found,).to_variant()));
                        }
                        _ => unreachable!(),
                    }
                })
                .build()
                .unwrap();
        }
    }

    fn register_script(
        connection: &gio::DBusConnection,
        id: u32,
        script: &Rc<RefCell<FakeScript>>,
        kwin: &Rc<RefCell<Kwin>>,
    ) -> gio::RegistrationId {
        let node = gio::DBusNodeInfo::for_xml(FAKE_XML).unwrap();
        let interface = node.lookup_interface("org.kde.kwin.Script").unwrap();
        let script = Rc::clone(script);
        let kwin = Rc::clone(kwin);
        connection
            .register_object(&format!("{SCRIPTING_PATH}/Script{id}"), &interface)
            .method_call(move |_, _, _, _, _, _, invocation| {
                let mut script = script.borrow_mut();
                if !script.running {
                    script.running = true;
                    if script.name.starts_with("typewhisper") {
                        kwin.borrow_mut().reports += 1;
                    }
                }
                invocation.return_value(None);
            })
            .build()
            .unwrap()
    }

    /// A script of another client, already running.
    fn foreign(kwin: &Rc<RefCell<Kwin>>, connection: &gio::DBusConnection, name: &str) {
        let script = Rc::new(RefCell::new(FakeScript {
            name: name.to_owned(),
            running: true,
        }));
        kwin.borrow_mut().scripts.push(Rc::clone(&script));
        let id = u32::try_from(kwin.borrow().scripts.len() - 1).unwrap();
        let registration = register_script(connection, id, &script, kwin);
        kwin.borrow_mut().paths.insert(id, (script, registration));
    }

    async fn connect(address: &str) -> gio::DBusConnection {
        gio::DBusConnection::for_address_future(
            address,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
            None,
        )
        .await
        .unwrap()
    }

    /// A `dbus-daemon` of its own, which goes with the test. `gio::TestDBus`
    /// would set `DBUS_SESSION_BUS_ADDRESS`, which races with the tests that
    /// run on other threads.
    struct Bus {
        daemon: std::process::Child,
        config: PathBuf,
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
            let _ = std::fs::remove_file(&self.config);
        }
    }

    /// Runs `test` against a private bus, or skips it without `dbus-daemon`.
    fn on_a_bus<F: std::future::Future<Output = ()>>(test: impl FnOnce(String) -> F) {
        use std::io::BufRead;
        use std::sync::atomic::{AtomicU32, Ordering};
        static BUSES: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir();
        let config = dir.join(format!(
            "typewhisper-test-bus-{}-{}.conf",
            std::process::id(),
            BUSES.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(
            &config,
            format!(
                r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir={}</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#,
                dir.display()
            ),
        )
        .unwrap();
        let spawned = std::process::Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .spawn();
        let mut bus = match spawned {
            Ok(daemon) => Bus { daemon, config },
            Err(error) => {
                let _ = std::fs::remove_file(&config);
                eprintln!("skipped: no dbus-daemon: {error}");
                return;
            }
        };
        let mut address = String::new();
        std::io::BufReader::new(bus.daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let address = address.trim().to_owned();
        assert!(!address.is_empty(), "dbus-daemon gave no address");
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| context.block_on(test(address)))
            .unwrap();
        drop(bus);
    }

    const QUICK: [Duration; 4] = [
        Duration::ZERO,
        Duration::from_millis(20),
        Duration::from_millis(100),
        Duration::from_millis(300),
    ];
    const REPORT: Duration = Duration::from_millis(300);

    async fn owner_of(connection: &gio::DBusConnection, name: &str) -> String {
        let reply = connection
            .call_future(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetNameOwner",
                Some(&(name,).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                TIMEOUT_MS,
            )
            .await
            .unwrap();
        reply.get::<(String,)>().unwrap().0
    }

    async fn own_kwin(connection: &gio::DBusConnection) {
        connection
            .call_future(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "RequestName",
                Some(&(KWIN, 4u32).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                TIMEOUT_MS,
            )
            .await
            .unwrap();
    }

    #[test]
    fn a_restarted_kwin_gets_the_script_again() {
        on_a_bus(|address| async move {
            let app = connect(&address).await;
            let kwins = Rc::new(RefCell::new(Vec::<Rc<RefCell<Kwin>>>::new()));
            let owners = Rc::new(RefCell::new(Vec::<Option<String>>::new()));
            let tracker = Rc::new(RefCell::new(Tracker::default()));
            let done = Rc::new(Cell::new(0));
            let watch = {
                let (kwins, owners, tracker, done) = (
                    Rc::clone(&kwins),
                    Rc::clone(&owners),
                    Rc::clone(&tracker),
                    Rc::clone(&done),
                );
                let (gone_owners, gone_tracker) = (Rc::clone(&owners), Rc::clone(&tracker));
                watch_with(
                    &app,
                    true,
                    kwin_program,
                    move |connection, owner| {
                        owners.borrow_mut().push(Some(owner.clone()));
                        let generation = tracker.borrow_mut().appeared();
                        let kwin = Rc::clone(kwins.borrow().last().unwrap());
                        let (tracker, done) = (Rc::clone(&tracker), Rc::clone(&done));
                        glib::spawn_future_local(async move {
                            let reports = || kwin.borrow().reports;
                            let current = || tracker.borrow().is_current(generation);
                            let loaded =
                                load_with(&connection, &owner, &reports, &current, &QUICK, REPORT)
                                    .await;
                            assert_eq!(loaded.unwrap(), Loaded::Started(NAMES[0]));
                            done.set(done.get() + 1);
                        });
                    },
                    move || {
                        gone_owners.borrow_mut().push(None);
                        gone_tracker.borrow_mut().vanished();
                    },
                )
            };

            // The first KWin claims its name before /Scripting exists.
            let first = connect(&address).await;
            let state = Rc::new(RefCell::new(Kwin::default()));
            kwins.borrow_mut().push(Rc::clone(&state));
            own_kwin(&first).await;
            glib::timeout_future(Duration::from_millis(50)).await;
            fake_kwin(&first, &state, true);
            while done.get() < 1 {
                glib::timeout_future(Duration::from_millis(10)).await;
            }
            assert_eq!(state.borrow().reports, 1);

            // It restarts: a new connection, a new unique name, no scripts.
            let second = connect(&address).await;
            let restarted = Rc::new(RefCell::new(Kwin::default()));
            fake_kwin(&second, &restarted, true);
            kwins.borrow_mut().push(Rc::clone(&restarted));
            first.close_future().await.unwrap();
            own_kwin(&second).await;
            while done.get() < 2 {
                glib::timeout_future(Duration::from_millis(10)).await;
            }
            assert_eq!(restarted.borrow().loads, [NAMES[0]]);
            assert_eq!(restarted.borrow().reports, 1);
            let second_name = second.unique_name().unwrap().to_string();
            assert_eq!(owner_of(&app, KWIN).await, second_name);
            assert_eq!(
                owners.borrow().last().unwrap().as_deref(),
                Some(&*second_name)
            );
            assert!(owners.borrow().contains(&None));
            gio::bus_unwatch_name(watch);
        });
    }

    /// Outside Plasma, the owner counts only when it runs KWin's program.
    #[test]
    fn outside_plasma_only_kwins_program_is_trusted() {
        on_a_bus(|address| async move {
            let app = connect(&address).await;
            let owners = Rc::new(RefCell::new(Vec::<String>::new()));
            let watch_for = |program: fn(&Path) -> bool| {
                let owners = Rc::clone(&owners);
                watch_with(
                    &app,
                    false,
                    program,
                    move |_, owner| owners.borrow_mut().push(owner),
                    || {},
                )
            };
            // The test's own program owns the name: not KWin.
            let impostor = watch_for(kwin_program);
            let host = connect(&address).await;
            own_kwin(&host).await;
            let trusted = watch_for(|exe| exe.starts_with("/proc"));
            let owner = host.unique_name().unwrap().to_string();
            for _ in 0..100 {
                if !owners.borrow().is_empty() {
                    break;
                }
                glib::timeout_future(Duration::from_millis(10)).await;
            }
            glib::timeout_future(Duration::from_millis(100)).await;
            assert_eq!(*owners.borrow(), [owner]);
            gio::bus_unwatch_name(impostor);
            gio::bus_unwatch_name(trusted);
        });
    }

    #[test]
    fn a_script_that_does_not_start_is_loaded_under_the_next_name() {
        on_a_bus(|address| async move {
            let app = connect(&address).await;
            let host = connect(&address).await;
            own_kwin(&host).await;
            let kwin = Rc::new(RefCell::new(Kwin::default()));
            fake_kwin(&host, &kwin, true);
            // IDs 0 and 2 are taken; 1 was unloaded, so the next load gets 2.
            foreign(&kwin, &host, "a");
            foreign(&kwin, &host, "b");
            foreign(&kwin, &host, "c");
            kwin.borrow_mut().scripts.remove(1);
            let owner = host.unique_name().unwrap().to_string();
            let reports = || kwin.borrow().reports;
            let loaded = load_with(&app, &owner, &reports, &|| true, &QUICK, REPORT).await;
            assert_eq!(loaded.unwrap(), Loaded::Started(NAMES[1]));
            assert_eq!(kwin.borrow().loads, [NAMES[0], NAMES[1]]);
            // The dead one stays, so the running one keeps its ID.
            let loaded: Vec<_> = kwin
                .borrow()
                .scripts
                .iter()
                .map(|s| s.borrow().name.clone())
                .collect();
            assert_eq!(loaded, ["a", "c", NAMES[0], NAMES[1]]);
        });
    }

    #[test]
    fn a_leftover_is_kept() {
        on_a_bus(|address| async move {
            let app = connect(&address).await;
            let host = connect(&address).await;
            own_kwin(&host).await;
            let kwin = Rc::new(RefCell::new(Kwin::default()));
            fake_kwin(&host, &kwin, true);
            foreign(&kwin, &host, NAMES[0]);
            let owner = host.unique_name().unwrap().to_string();
            let reports = || kwin.borrow().reports;
            let loaded = load_with(&app, &owner, &reports, &|| true, &QUICK, REPORT).await;
            assert_eq!(loaded.unwrap(), Loaded::Kept);
            assert!(kwin.borrow().loads.is_empty());
        });
    }

    #[test]
    fn a_load_without_answer_is_not_taken_for_a_leftover() {
        on_a_bus(|address| async move {
            let app = connect(&address).await;
            let host = connect(&address).await;
            own_kwin(&host).await;
            let kwin = Rc::new(RefCell::new(Kwin::default()));
            fake_kwin(&host, &kwin, true);
            // KWin loads the script but answers too late, as while it starts,
            // and is still busy when the unload comes.
            kwin.borrow_mut().unanswered = 1;
            kwin.borrow_mut().delete_after = Duration::from_millis(200);
            let owner = host.unique_name().unwrap().to_string();
            let reports = || kwin.borrow().reports;
            let loaded = load_with(&app, &owner, &reports, &|| true, &QUICK, REPORT).await;
            assert_eq!(loaded.unwrap(), Loaded::Started(NAMES[0]));
            assert_eq!(kwin.borrow().loads, [NAMES[0], NAMES[0]]);
            assert_eq!(kwin.borrow().reports, 1);
        });
    }

    #[test]
    fn a_load_without_answer_that_stays_loaded_is_passed_over() {
        on_a_bus(|address| async move {
            let app = connect(&address).await;
            let host = connect(&address).await;
            own_kwin(&host).await;
            let kwin = Rc::new(RefCell::new(Kwin::default()));
            fake_kwin(&host, &kwin, true);
            // KWin drops the unloaded script only after the attempt stopped
            // waiting for it.
            kwin.borrow_mut().unanswered = 1;
            kwin.borrow_mut().delete_after = Duration::from_millis(1500);
            let owner = host.unique_name().unwrap().to_string();
            let reports = || kwin.borrow().reports;
            let loaded = load_with(&app, &owner, &reports, &|| true, &QUICK, REPORT).await;
            assert_eq!(loaded.unwrap(), Loaded::Started(NAMES[1]));
            assert_eq!(kwin.borrow().loads, [NAMES[0], NAMES[1]]);
            assert_eq!(kwin.borrow().reports, 1);
        });
    }

    #[test]
    fn without_scripting_the_load_gives_up_after_its_attempts() {
        on_a_bus(|address| async move {
            let app = connect(&address).await;
            let host = connect(&address).await;
            own_kwin(&host).await;
            let kwin = Rc::new(RefCell::new(Kwin::default()));
            fake_kwin(&host, &kwin, false);
            let owner = host.unique_name().unwrap().to_string();
            let reports = || kwin.borrow().reports;
            let error = load_with(&app, &owner, &reports, &|| true, &QUICK, REPORT)
                .await
                .unwrap_err();
            assert!(
                error.matches(gio::DBusError::UnknownMethod)
                    || error.matches(gio::DBusError::UnknownObject)
            );
        });
    }
}
