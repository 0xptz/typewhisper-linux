//! Global shortcuts through the GlobalShortcuts portal.
//!
//! The desktop owns the key bindings: the app suggests a trigger, the user
//! confirms or changes it in a system dialog, and later sessions bind silently.
//! GNOME stores exactly the list a session binds and refuses a second bind in
//! the same session, so a session binds its whole list once.
//!
//! X11 sessions have no such portal; there the app grabs the keys itself,
//! see [`crate::x11::Grabs`], and records them in its own window, see
//! [`crate::keys`] and [`records_keys`].

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use ashpd::desktop::global_shortcuts::{
    BindShortcutsOptions, ConfigureShortcutsOptions, GlobalShortcuts, ListShortcutsOptions,
    NewShortcut, Shortcut,
};
use ashpd::desktop::{CreateSessionOptions, ResponseError, Session};
use ashpd::zbus::{self, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant};
use futures_util::{Stream, StreamExt, future, stream};

use crate::i18n::tr;

const PORTAL_NAME: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";

/// The dictation shortcut's ID since the first version, which kept one
/// shortcut. Keeping it keeps the key the user gave it.
pub const DICTATE: &str = "dictate";
/// XDG shortcuts format. KDE Plasma ignores GTK-style triggers such as
/// `<Control><Alt>d` and registers the shortcut without a key.
pub const DEFAULT_TRIGGER: &str = "CTRL+ALT+d";

/// A shortcut to bind: its ID, what the desktop's dialog and settings call it,
/// and its keys as triggers in the XDG shortcuts format. The portal gets the
/// first as the key the app suggests; an X11 session grabs every one.
#[derive(Debug, Clone)]
pub struct NewBinding {
    pub id: String,
    pub description: String,
    pub triggers: Vec<String>,
}

/// Why a key of a shortcut got no grab in an X11 session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyProblem {
    /// Another app holds the combination.
    Taken,
    /// No key of the keyboard layout types it.
    NotInLayout,
    /// The trigger cannot be read, or the X server refused the grab for
    /// another reason, which the log names.
    Unknown,
}

/// The app records the hotkeys' keys itself and grabs them: an X11 session,
/// whose desktop has no settings for the app's shortcuts.
pub fn records_keys() -> bool {
    crate::x11::is_session()
}

/// How the app shows a trigger such as `CTRL+ALT+d`: `Ctrl+Alt+D`, with the
/// modifiers translated as in the desktops' descriptions. `None` if it
/// cannot be read.
pub fn trigger_label(trigger: &str) -> Option<String> {
    crate::keys::Shortcut::parse(trigger).map(|shortcut| shortcut.label())
}

/// A shortcut the desktop has bound, with what it shows for the binding:
/// `Press <Control><Alt>d` on GNOME, `Ctrl+Alt+D` on KDE, empty without a
/// key. See [`trigger_keys`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub id: String,
    pub trigger_description: String,
}

impl From<&Shortcut> for Binding {
    fn from(shortcut: &Shortcut) -> Self {
        Self {
            id: shortcut.id().to_owned(),
            trigger_description: shortcut.trigger_description().to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutEvent {
    Pressed,
    Released,
}

/// What a session hears from the desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    /// A shortcut of the session went down or up.
    Key(String, ShortcutEvent),
    /// The user changed keys, for example in the desktop's settings.
    Changed(Vec<Binding>),
    /// The desktop closed the session, or the portal went away, as when it
    /// restarts after an update. The session's keys are gone, and nothing
    /// follows this signal.
    Closed,
}

#[derive(Debug)]
pub enum BindError {
    /// The user closed the desktop's dialog without adding the shortcuts.
    Cancelled,
    Portal(ashpd::Error),
    /// The keys could not be grabbed in an X11 session.
    X11(String),
}

impl std::fmt::Display for BindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BindError::Cancelled => f.write_str(&tr("Cancelled")),
            BindError::Portal(error) => error.fmt(f),
            BindError::X11(error) => f.write_str(error),
        }
    }
}

impl From<ashpd::Error> for BindError {
    fn from(error: ashpd::Error) -> Self {
        match error {
            // GNOME answers a closed dialog with "other", KDE with "cancelled".
            ashpd::Error::Response(ResponseError::Cancelled | ResponseError::Other) => {
                BindError::Cancelled
            }
            other => BindError::Portal(other),
        }
    }
}

impl From<zbus::Error> for BindError {
    fn from(error: zbus::Error) -> Self {
        BindError::Portal(error.into())
    }
}

/// An open portal session with its shortcuts. The keys stay taken until
/// [`ShortcutSession::close`] or until the app's bus connection ends.
pub struct ShortcutSession(Backend);

enum Backend {
    Portal {
        portal: GlobalShortcuts,
        session: Session<GlobalShortcuts>,
    },
    X11(crate::x11::Grabs),
}

/// What a session hears: from the portal, or from the X11 grabs.
type Signals<P> = future::Either<P, std::pin::Pin<Box<async_channel::Receiver<Signal>>>>;

impl ShortcutSession {
    /// Opens a session and binds `shortcuts`. The desktop shows its dialog
    /// for shortcuts it does not know yet: GNOME lists all of them again,
    /// KDE only the new ones. Returns the bound keys and the session's
    /// signals. In an X11 session the app grabs the keys itself, without a
    /// dialog.
    pub async fn bind(
        connection: &zbus::Connection,
        shortcuts: &[NewBinding],
    ) -> Result<
        (
            Self,
            Vec<Binding>,
            Signals<impl Stream<Item = Signal> + Unpin + use<>>,
        ),
        BindError,
    > {
        if crate::x11::is_session() {
            let shortcuts = shortcuts.to_vec();
            let (grabs, bindings, signals) =
                crate::x11::unblock(move || crate::x11::Grabs::bind(&shortcuts))
                    .await
                    .map_err(BindError::X11)?;
            return Ok((
                Self(Backend::X11(grabs)),
                bindings,
                future::Either::Right(Box::pin(signals)),
            ));
        }
        let portal = GlobalShortcuts::with_connection(connection.clone()).await?;
        let session = portal
            .create_session(CreateSessionOptions::default())
            .await?;
        // Subscribed before binding, so that no signal is missed.
        let signals = match session_signals(connection, &session, shortcuts).await {
            Ok(signals) => signals,
            Err(error) => {
                let _ = session.close().await;
                return Err(error.into());
            }
        };
        let new: Vec<NewShortcut> = shortcuts
            .iter()
            .map(|s| {
                NewShortcut::new(s.id.as_str(), s.description.as_str())
                    .preferred_trigger(s.triggers.first().map(String::as_str))
            })
            .collect();
        let response = match portal
            .bind_shortcuts(&session, &new, None, BindShortcutsOptions::default())
            .await
            .and_then(|request| request.response())
        {
            Ok(response) => response,
            Err(error) => {
                let _ = session.close().await;
                return Err(error.into());
            }
        };
        let bindings = response.shortcuts().iter().map(Binding::from).collect();
        Ok((
            Self(Backend::Portal { portal, session }),
            bindings,
            future::Either::Left(Box::pin(signals)),
        ))
    }

    /// The session's shortcuts and their keys as the desktop has them now.
    pub async fn list(&self) -> ashpd::Result<Vec<Binding>> {
        let (portal, session) = match &self.0 {
            Backend::Portal { portal, session } => (portal, session),
            Backend::X11(grabs) => return Ok(grabs.bindings()),
        };
        let response = portal
            .list_shortcuts(session, ListShortcutsOptions::default())
            .await?
            .response()?;
        Ok(response.shortcuts().iter().map(Binding::from).collect())
    }

    /// The desktop can show its settings for the session's shortcuts. X11
    /// desktops have none for the app's grabs.
    pub fn can_configure(&self) -> bool {
        match &self.0 {
            Backend::Portal { portal, .. } => portal.version() >= 2,
            Backend::X11(_) => false,
        }
    }

    /// Shows the desktop's settings for the session's shortcuts: a dialog on
    /// GNOME, System Settings on KDE. `token` lets the window take the focus.
    /// Changes come as [`Signal::Changed`].
    pub async fn configure(&self, token: Option<String>) -> ashpd::Result<()> {
        let Backend::Portal { portal, session } = &self.0 else {
            return Ok(());
        };
        let options =
            ConfigureShortcutsOptions::default().set_activation_token(token.map(Into::into));
        portal.configure_shortcuts(session, None, options).await
    }

    /// The keys of the session's shortcuts that got no grab, as shortcut ID,
    /// trigger and why, as they are now. Always empty on the portal, where
    /// the desktop assigns the keys.
    pub fn problems(&self) -> Vec<(String, String, KeyProblem)> {
        match &self.0 {
            Backend::Portal { .. } => Vec::new(),
            Backend::X11(grabs) => grabs.problems(),
        }
    }

    /// Frees the session's keys at once.
    pub async fn close(&self) -> ashpd::Result<()> {
        match &self.0 {
            Backend::Portal { session, .. } => session.close().await,
            Backend::X11(grabs) => {
                grabs.close();
                Ok(())
            }
        }
    }
}

/// The session's signals. KDE sends `Activated` and `Deactivated` to every
/// session of the app, also for shortcuts another session bound, so a signal
/// counts only with this session's handle and one of its shortcuts' IDs.
async fn session_signals(
    connection: &zbus::Connection,
    session: &Session<GlobalShortcuts>,
    shortcuts: &[NewBinding],
) -> zbus::Result<impl Stream<Item = Signal> + use<>> {
    let path = session_path(session)?;
    let ids: HashSet<String> = shortcuts.iter().map(|s| s.id.clone()).collect();
    // One stream for all signals keeps them in the order the bus delivered
    // them. Two merged streams could hand over a release before an older
    // auto-repeat, which would then count as a new press.
    let owner = zbus::fdo::DBusProxy::new(connection)
        .await?
        .get_name_owner(PORTAL_NAME.try_into()?)
        .await?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(owner.as_str())
        .path(PORTAL_PATH)
        .interface(INTERFACE)
        .build()?;
    let messages = MessageStream::for_match_rule(rule, connection, None).await?;
    // The match rule above names the portal by its unique name, so a portal
    // that restarts is never heard again, and the session went with the old
    // one. The bus tells when the name changes hands, the portal when it
    // closes the session itself.
    let owner_changed = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.DBus")
        .interface("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .add_arg(PORTAL_NAME)
        .build()?;
    let session_closed = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(owner.as_str())
        .path(path.as_str())
        .interface("org.freedesktop.portal.Session")
        .member("Closed")
        .build()?;
    let gone = stream::select(
        MessageStream::for_match_rule(owner_changed, connection, None).await?,
        MessageStream::for_match_rule(session_closed, connection, None).await?,
    );
    let incoming = stream::select(
        messages.map(move |message| Some(message.ok().and_then(|m| parse_signal(&m, &path, &ids)))),
        gone.map(|_| None),
    );
    Ok(signals_until_closed(incoming))
}

/// The session's signals from what arrives: `Some` is a message of the
/// session, parsed if it is one of its signals, and `None` says that the
/// session is gone. Nothing follows [`Signal::Closed`].
fn signals_until_closed(
    incoming: impl Stream<Item = Option<Option<Parsed>>>,
) -> impl Stream<Item = Signal> {
    let mut repeats = RepeatFilter::default();
    let mut closed = false;
    incoming.flat_map(move |parsed| {
        if closed {
            return stream::iter(Vec::new());
        }
        let Some(parsed) = parsed else {
            // A key held at that moment sends no `Deactivated` any more.
            closed = true;
            let signals: Vec<Signal> = repeats
                .release_all()
                .into_iter()
                .map(|id| Signal::Key(id, ShortcutEvent::Released))
                .chain([Signal::Closed])
                .collect();
            return stream::iter(signals);
        };
        let signals: Vec<Signal> = match parsed {
            Some(Parsed::Key(id, event, timestamp)) => repeats
                .filter(
                    &id,
                    event == ShortcutEvent::Pressed,
                    timestamp,
                    Instant::now(),
                )
                .map(|event| Signal::Key(id, event))
                .into_iter()
                .collect(),
            // GNOME rebinds by taking every key of the session away and
            // grabbing the new ones, so a key held meanwhile sends no
            // `Deactivated`: it counts as released here.
            Some(Parsed::Changed(bindings)) => repeats
                .release_all()
                .into_iter()
                .map(|id| Signal::Key(id, ShortcutEvent::Released))
                .chain([Signal::Changed(bindings)])
                .collect(),
            None => Vec::new(),
        };
        stream::iter(signals)
    })
}

/// A signal of the session, with the time the desktop stamped on a key's.
enum Parsed {
    Key(String, ShortcutEvent, u64),
    Changed(Vec<Binding>),
}

/// The session's object path, which its signals carry first. ashpd keeps it
/// to itself, but writes it out as the session's D-Bus value.
fn session_path(session: &Session<GlobalShortcuts>) -> zbus::Result<OwnedObjectPath> {
    let context = zbus::wire::serialized::Context::new(zbus::wire::LE, 0);
    let data = zbus::wire::to_bytes(context, session)?;
    Ok(data.deserialize::<OwnedObjectPath>()?.0)
}

fn parse_signal(
    message: &zbus::Message,
    path: &OwnedObjectPath,
    ids: &HashSet<String>,
) -> Option<Parsed> {
    let header = message.header();
    let member = header.member()?.as_str();
    let body = message.body();
    match member {
        "Activated" | "Deactivated" => {
            let (session, id, timestamp, _options): (
                OwnedObjectPath,
                String,
                u64,
                HashMap<String, OwnedVariant>,
            ) = body.deserialize().ok()?;
            if session != *path || !ids.contains(&id) {
                return None;
            }
            let event = if member == "Activated" {
                ShortcutEvent::Pressed
            } else {
                ShortcutEvent::Released
            };
            Some(Parsed::Key(id, event, timestamp))
        }
        "ShortcutsChanged" => {
            let (session, shortcuts): (OwnedObjectPath, Vec<Shortcut>) = body.deserialize().ok()?;
            (session == *path)
                .then(|| Parsed::Changed(shortcuts.iter().map(Binding::from).collect()))
        }
        _ => None,
    }
}

/// GNOME repeats `Activated` while a key is held, every 30 ms after half a
/// second; KDE sends one. Only the first of a run counts as a press.
///
/// The portal does not promise a `Deactivated` for every `Activated`: the
/// lock screen, the overview or a restart of the shell can take a held key
/// away. A held shortcut therefore counts as released once no `Activated`
/// came for it for [`RELEASE_LOST_AFTER`], so a lost release costs at most
/// the press within that time and not every press after it.
#[derive(Debug, Default)]
pub struct RepeatFilter {
    held: HashMap<String, Held>,
    /// The last signal of any shortcut, to learn the timestamps' unit.
    last: Option<Held>,
    /// Whether the desktop's timestamps have shown they count milliseconds.
    millis: bool,
}

/// How long a held shortcut may go without an `Activated` before the next
/// one counts as a new press. GNOME repeats a held key after the repeat
/// delay and then at the repeat interval; GNOME Settings lets the user set
/// at most 2 s for either, so a held key's `Activated` never lie further
/// apart than that. The second on top covers delays on the bus.
pub const RELEASE_LOST_AFTER: Duration = Duration::from_secs(3);

/// Two signals at least this far apart by arrival show the unit of the
/// desktop's timestamps; closer ones drown in the jitter of the bus.
const UNIT_CHECK_AFTER: Duration = Duration::from_millis(100);

/// A shortcut's signal, such as the last `Activated` of a held one: the
/// desktop's timestamp and when the app took it.
#[derive(Debug, Clone, Copy)]
struct Held {
    timestamp: u64,
    at: Instant,
}

impl RepeatFilter {
    /// `down` is true for `Activated`, false for `Deactivated`. `timestamp`
    /// is the one the signal carries, from an undefined base and in a unit
    /// the portal leaves open, 0 for none; `at` is when the app took the
    /// signal.
    ///
    /// The gap since the last `Activated` is measured with the desktop's
    /// timestamps, which a busy main loop does not stretch, once they have
    /// shown that they count milliseconds: two signals at least
    /// [`UNIT_CHECK_AFTER`] apart whose timestamps differ by about as much
    /// as their arrival. The portal gives no unit; GNOME counts
    /// milliseconds, xdg-desktop-portal-hyprland whole seconds. Until then,
    /// and where the timestamp is 0 (KDE) or does not grow (wrapped, or
    /// standing still), the gap is measured with `at`.
    pub fn filter(
        &mut self,
        id: &str,
        down: bool,
        timestamp: u64,
        at: Instant,
    ) -> Option<ShortcutEvent> {
        let now = Held { timestamp, at };
        if let Some(last) = self.last.replace(now) {
            self.millis |= counts_millis(last, now);
        }
        if !down {
            self.held.remove(id);
            return Some(ShortcutEvent::Released);
        }
        match self.held.insert(id.to_owned(), now) {
            Some(last) if gap(last, now, self.millis) <= RELEASE_LOST_AFTER => None,
            _ => Some(ShortcutEvent::Pressed),
        }
    }

    /// Forgets every held shortcut and returns their IDs.
    pub fn release_all(&mut self) -> Vec<String> {
        let mut ids: Vec<String> = self.held.drain().map(|(id, _)| id).collect();
        ids.sort();
        ids
    }
}

/// Whether two signals' timestamps grew by about as many milliseconds as
/// passed between their arrival, within a factor of two. Seconds or
/// microseconds miss that by a factor of a thousand.
fn counts_millis(last: Held, now: Held) -> bool {
    let arrival = now.at.saturating_duration_since(last.at);
    if last.timestamp == 0 || now.timestamp <= last.timestamp || arrival < UNIT_CHECK_AFTER {
        return false;
    }
    let stamped = Duration::from_millis(now.timestamp - last.timestamp);
    stamped >= arrival / 2 && stamped <= arrival * 2
}

/// The time between two `Activated` of one shortcut, on one clock.
/// `millis` says whether the desktop's timestamps count milliseconds.
fn gap(last: Held, now: Held, millis: bool) -> Duration {
    if millis && last.timestamp > 0 && now.timestamp > last.timestamp {
        Duration::from_millis(now.timestamp - last.timestamp)
    } else {
        now.at.saturating_duration_since(last.at)
    }
}

/// The keys of a binding, readable and one by one. GNOME describes a
/// binding as `Press <Control><Alt>d or Pause`, KDE as `Ctrl+Alt+D, Pause`;
/// both give `["Ctrl+Alt+D", "Pause"]`. A description in another form, such
/// as one GNOME translated, comes back whole. Empty means no key.
pub fn trigger_keys(description: &str) -> Vec<String> {
    let description = description.trim();
    if description.is_empty() {
        return Vec::new();
    }
    let keys: Vec<&str> = match description.strip_prefix("Press ") {
        Some(keys) => keys.split(" or ").collect(),
        None => description.split(", ").collect(),
    };
    keys.into_iter()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(readable_trigger)
        .collect()
}

/// Makes the desktop's trigger description readable.
///
/// GNOME describes the binding in GTK accelerator syntax, for example
/// `Press <Control><Alt>d`; this turns it into `Press Ctrl+Alt+D`, and a key
/// name such as `Control_R` into `Ctrl R`, as GNOME's dialog writes it.
/// Descriptions without accelerators, such as KDE's, pass through unchanged.
pub fn readable_trigger(description: &str) -> String {
    description
        .split(' ')
        .map(|word| {
            readable_accelerator(word)
                .or_else(|| readable_key_name(word))
                .unwrap_or_else(|| word.to_owned())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn modifier_name(name: &str) -> Option<String> {
    Some(match name.to_ascii_lowercase().as_str() {
        "control" | "ctrl" | "primary" => tr("Ctrl"),
        "alt" | "mod1" => "Alt".to_owned(),
        "shift" => tr("Shift"),
        "super" | "mod4" | "logo" => "Super".to_owned(),
        "meta" => "Meta".to_owned(),
        "hyper" => "Hyper".to_owned(),
        _ => return None,
    })
}

fn readable_accelerator(word: &str) -> Option<String> {
    let mut rest = word.strip_prefix('<')?;
    let mut parts = Vec::new();
    loop {
        let (modifier, after) = rest.split_once('>')?;
        parts.push(modifier_name(modifier)?);
        match after.strip_prefix('<') {
            Some(next) => rest = next,
            None => {
                rest = after;
                break;
            }
        }
    }
    if rest.is_empty() {
        return None;
    }
    let mut chars = rest.chars();
    let key = match (chars.next(), chars.next()) {
        (Some(c), None) => c.to_uppercase().collect(),
        _ => rest.to_owned(),
    };
    parts.push(key);
    Some(parts.join("+"))
}

/// A modifier key on its own, such as `Control_R`.
fn readable_key_name(word: &str) -> Option<String> {
    let (modifier, side) = word.split_once('_')?;
    if !matches!(side, "L" | "R") {
        return None;
    }
    Some(format!("{} {side}", modifier_name(modifier)?))
}

/// How a dictation shortcut's presses start and stop a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// A short press toggles, holding records until release.
    Hybrid,
    /// Records while held.
    PushToTalk,
    /// A press starts, the next press stops.
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Start,
    Stop,
}

/// A press shorter than this keeps recording after release.
pub const TAP_THRESHOLD: Duration = Duration::from_millis(400);

/// Turns the presses and releases of the dictation shortcuts into start and
/// stop commands.
///
/// Any of them ends a recording that runs, however it started. A release
/// ends it only for the shortcut whose press started it: always for
/// push-to-talk, after a hold for hybrid, never for toggle. The app passes
/// whether a recording runs, so a recording that started or ended elsewhere,
/// such as from the menu, needs no bookkeeping here.
#[derive(Debug, Default)]
pub struct PressInterpreter {
    /// The shortcut whose press started the recording, and when, until its
    /// release.
    holder: Option<(Trigger, Instant)>,
}

impl PressInterpreter {
    /// Forgets the shortcut that started a recording. Call when a recording
    /// ends or starts without a dictation shortcut, such as from the menu or
    /// by a cancel, so that a key still held does not end the next one.
    pub fn reset(&mut self) {
        self.holder = None;
    }

    /// A push-to-talk or hybrid shortcut is held for the recording, which
    /// then ends with its release. A recording that runs without one is in
    /// toggle mode: started by the toggle shortcut, a short hybrid press or
    /// the menu.
    pub fn holds_recording(&self) -> bool {
        self.holder.is_some()
    }

    pub fn on_event(
        &mut self,
        trigger: Trigger,
        event: ShortcutEvent,
        recording: bool,
        now: Instant,
    ) -> Option<Command> {
        match event {
            ShortcutEvent::Pressed if recording => {
                self.holder = None;
                Some(Command::Stop)
            }
            ShortcutEvent::Pressed => {
                self.holder = (trigger != Trigger::Toggle).then_some((trigger, now));
                Some(Command::Start)
            }
            ShortcutEvent::Released => {
                let (holder, at) = self.holder.take_if(|(holder, _)| *holder == trigger)?;
                let ends = match holder {
                    Trigger::PushToTalk => true,
                    Trigger::Hybrid => now.duration_since(at) >= TAP_THRESHOLD,
                    Trigger::Toggle => false,
                };
                (recording && ends).then_some(Command::Stop)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Command::{Start, Stop};
    use ShortcutEvent::{Pressed, Released};
    use Trigger::{Hybrid, PushToTalk, Toggle};

    #[test]
    fn a_closed_session_lets_held_keys_go_and_ends_the_signals() {
        let key = |id: &str, event| Some(Some(Parsed::Key(id.into(), event, 0)));
        let incoming = stream::iter(vec![
            key("dictate", Pressed),
            // The portal restarted, or the desktop closed the session.
            None,
            // What still arrives afterwards belongs to no session.
            key("dictate", Pressed),
            None,
        ]);
        let signals: Vec<Signal> =
            async_io::block_on(signals_until_closed(incoming).collect::<Vec<_>>());
        assert_eq!(
            signals,
            vec![
                Signal::Key("dictate".into(), Pressed),
                Signal::Key("dictate".into(), Released),
                Signal::Closed,
            ]
        );
    }

    /// Plays key signals as GNOME or KDE send them through the repeat filter
    /// and the interpreter, with the app's recording state in between.
    struct Desk {
        filter: RepeatFilter,
        interpreter: PressInterpreter,
        recording: bool,
        start: Instant,
        commands: Vec<(u64, Command)>,
    }

    impl Desk {
        fn new() -> Self {
            Self {
                filter: RepeatFilter::default(),
                interpreter: PressInterpreter::default(),
                recording: false,
                start: Instant::now(),
                commands: Vec::new(),
            }
        }

        /// A signal as GNOME sends it, stamped with the time of the key.
        fn signal(&mut self, ms: u64, trigger: Trigger, down: bool) {
            self.stamped(ms, GNOME_CLOCK + ms, trigger, down);
        }

        /// A signal stamped with `timestamp`, taken at `ms`.
        fn stamped(&mut self, ms: u64, timestamp: u64, trigger: Trigger, down: bool) {
            let id = format!("{trigger:?}");
            let now = self.start + Duration::from_millis(ms);
            let Some(event) = self.filter.filter(&id, down, timestamp, now) else {
                return;
            };
            self.event(ms, trigger, event);
        }

        fn event(&mut self, ms: u64, trigger: Trigger, event: ShortcutEvent) {
            let now = self.start + Duration::from_millis(ms);
            if let Some(command) = self
                .interpreter
                .on_event(trigger, event, self.recording, now)
            {
                self.recording = command == Start;
                self.commands.push((ms, command));
            }
        }

        /// `ShortcutsChanged` at `ms`, as the session's stream hands it on.
        fn changed(&mut self, ms: u64) {
            for id in self.filter.release_all() {
                let trigger = [Hybrid, PushToTalk, Toggle]
                    .into_iter()
                    .find(|t| format!("{t:?}") == id)
                    .expect("a trigger's id");
                self.event(ms, trigger, Released);
            }
        }

        /// GNOME: Activated on the press, again every 30 ms after half a
        /// second, Deactivated on the release.
        fn gnome_hold(&mut self, from: u64, to: u64, trigger: Trigger) {
            self.signal(from, trigger, true);
            let mut at = from + 500;
            while at < to {
                self.signal(at, trigger, true);
                at += 30;
            }
            self.signal(to, trigger, false);
        }

        /// KDE: one Activated and one Deactivated, both stamped 0.
        fn kde_hold(&mut self, from: u64, to: u64, trigger: Trigger) {
            self.stamped(from, 0, trigger, true);
            self.stamped(to, 0, trigger, false);
        }
    }

    /// Where GNOME's clock stands when a test begins; its base is undefined.
    const GNOME_CLOCK: u64 = 81_000_000;

    #[test]
    fn hybrid_hold_records_until_release_on_both_desktops() {
        let mut gnome = Desk::new();
        gnome.gnome_hold(0, 2000, Hybrid);
        let mut kde = Desk::new();
        kde.kde_hold(0, 2000, Hybrid);
        for desk in [gnome, kde] {
            assert_eq!(desk.commands, [(0, Start), (2000, Stop)]);
        }
    }

    #[test]
    fn hybrid_tap_toggles_on_both_desktops() {
        let mut gnome = Desk::new();
        gnome.gnome_hold(0, 150, Hybrid);
        gnome.gnome_hold(3000, 3100, Hybrid);
        gnome.gnome_hold(5000, 5100, Hybrid);
        let mut kde = Desk::new();
        kde.kde_hold(0, 150, Hybrid);
        kde.kde_hold(3000, 3100, Hybrid);
        kde.kde_hold(5000, 5100, Hybrid);
        for desk in [gnome, kde] {
            assert_eq!(desk.commands, [(0, Start), (3000, Stop), (5000, Start)]);
        }
    }

    #[test]
    fn push_to_talk_records_while_held_also_for_a_short_press() {
        let mut gnome = Desk::new();
        gnome.gnome_hold(0, 1500, PushToTalk);
        gnome.gnome_hold(2000, 2100, PushToTalk);
        let mut kde = Desk::new();
        kde.kde_hold(0, 1500, PushToTalk);
        kde.kde_hold(2000, 2100, PushToTalk);
        for desk in [gnome, kde] {
            assert_eq!(
                desk.commands,
                [(0, Start), (1500, Stop), (2000, Start), (2100, Stop)]
            );
        }
    }

    #[test]
    fn toggle_ignores_releases_and_holds() {
        let mut gnome = Desk::new();
        gnome.gnome_hold(0, 1500, Toggle);
        gnome.gnome_hold(4000, 4100, Toggle);
        let mut kde = Desk::new();
        kde.kde_hold(0, 1500, Toggle);
        kde.kde_hold(4000, 4100, Toggle);
        for desk in [gnome, kde] {
            assert_eq!(desk.commands, [(0, Start), (4000, Stop)]);
        }
    }

    #[test]
    fn any_dictation_shortcut_ends_a_recording_another_started() {
        let mut desk = Desk::new();
        desk.kde_hold(0, 100, Toggle);
        desk.kde_hold(2000, 2100, PushToTalk);
        assert_eq!(desk.commands, [(0, Start), (2000, Stop)]);

        // Holding hybrid while push-to-talk ends it: hybrid's release does
        // not start or stop anything.
        let mut desk = Desk::new();
        desk.signal(0, PushToTalk, true);
        desk.signal(500, Hybrid, true);
        desk.signal(1200, Hybrid, false);
        desk.signal(1300, PushToTalk, false);
        assert_eq!(desk.commands, [(0, Start), (500, Stop)]);
    }

    #[test]
    fn a_press_ends_a_recording_started_elsewhere() {
        let mut desk = Desk::new();
        // The menu started it.
        desk.recording = true;
        desk.kde_hold(0, 2000, Hybrid);
        desk.kde_hold(3000, 3100, Hybrid);
        assert_eq!(desk.commands, [(0, Stop), (3000, Start)]);
    }

    #[test]
    fn a_release_after_the_recording_ended_elsewhere_does_nothing() {
        let t = Instant::now();
        let mut p = PressInterpreter::default();
        assert_eq!(p.on_event(PushToTalk, Pressed, false, t), Some(Start));
        // The menu or a cancel ended it while the key was held.
        assert_eq!(
            p.on_event(PushToTalk, Released, false, t + Duration::from_secs(2)),
            None
        );
        // A refused start leaves no holder behind either.
        assert_eq!(p.on_event(Hybrid, Pressed, false, t), Some(Start));
        assert_eq!(
            p.on_event(Hybrid, Released, false, t + Duration::from_secs(2)),
            None
        );
        assert_eq!(p.on_event(Toggle, Pressed, false, t), Some(Start));
    }

    #[test]
    fn a_key_held_past_a_cancel_does_not_end_the_next_recording() {
        let t = Instant::now();
        let mut p = PressInterpreter::default();
        assert_eq!(p.on_event(PushToTalk, Pressed, false, t), Some(Start));
        // The recording is cancelled while the key stays down, and the menu
        // starts the next one.
        p.reset();
        assert_eq!(
            p.on_event(PushToTalk, Released, true, t + Duration::from_secs(3)),
            None
        );
        // Without the cancel, the release ends the recording it started.
        assert_eq!(p.on_event(PushToTalk, Pressed, false, t), Some(Start));
        assert_eq!(
            p.on_event(PushToTalk, Released, true, t + Duration::from_secs(1)),
            Some(Stop)
        );
    }

    #[test]
    fn only_a_recording_without_a_held_shortcut_is_in_toggle_mode() {
        let t = Instant::now();
        let ms = |ms| t + Duration::from_millis(ms);
        let mut p = PressInterpreter::default();
        p.on_event(Toggle, Pressed, false, t);
        assert!(!p.holds_recording());
        p.on_event(Toggle, Pressed, true, ms(500));

        // A short hybrid press turns into toggle mode at its release.
        p.on_event(Hybrid, Pressed, false, t);
        assert!(p.holds_recording());
        assert_eq!(p.on_event(Hybrid, Released, true, ms(200)), None);
        assert!(!p.holds_recording());
        p.on_event(Hybrid, Pressed, true, ms(900));

        // Push-to-talk and a held hybrid press hold it until the release.
        p.on_event(PushToTalk, Pressed, false, t);
        assert!(p.holds_recording());
        p.on_event(PushToTalk, Released, true, ms(5000));
        p.on_event(Hybrid, Pressed, false, t);
        assert!(p.on_event(Hybrid, Released, true, ms(800)).is_some());
        assert!(!p.holds_recording());
    }

    #[test]
    fn the_repeat_filter_keeps_shortcuts_apart() {
        let mut filter = RepeatFilter::default();
        let t = Instant::now();
        assert_eq!(filter.filter("a", true, 10, t), Some(Pressed));
        assert_eq!(filter.filter("b", true, 11, t), Some(Pressed));
        assert_eq!(filter.filter("a", true, 12, t), None);
        assert_eq!(filter.filter("a", false, 13, t), Some(Released));
        assert_eq!(filter.filter("b", true, 14, t), None);
        assert_eq!(filter.filter("a", true, 15, t), Some(Pressed));
    }

    #[test]
    fn a_lost_release_costs_no_press_after_the_window() {
        // GNOME: the release of the first press never comes.
        let mut gnome = Desk::new();
        gnome.signal(0, Toggle, true);
        gnome.signal(5000, Toggle, true);
        gnome.signal(5100, Toggle, false);
        // KDE stamps 0, so the time the signals came counts.
        let mut kde = Desk::new();
        kde.stamped(0, 0, Toggle, true);
        kde.stamped(5000, 0, Toggle, true);
        kde.stamped(5100, 0, Toggle, false);
        for desk in [gnome, kde] {
            assert_eq!(desk.commands, [(0, Start), (5000, Stop)]);
        }
        // Within the window the second press still passes for a repeat.
        let mut desk = Desk::new();
        desk.signal(0, Toggle, true);
        desk.signal(2900, Toggle, true);
        assert_eq!(desk.commands, [(0, Start)]);
    }

    #[test]
    fn gnome_repeats_at_the_slowest_settings_stay_one_press() {
        // A repeat delay and interval of 2 s, the most GNOME Settings allow.
        let mut desk = Desk::new();
        for at in [0, 2000, 4000, 6000] {
            desk.signal(at, Hybrid, true);
        }
        desk.signal(7000, Hybrid, false);
        assert_eq!(desk.commands, [(0, Start), (7000, Stop)]);
    }

    #[test]
    fn a_busy_main_loop_does_not_split_a_held_key() {
        // The repeats are taken late, all at once, but GNOME stamped them
        // 30 ms apart.
        // The first repeat came in time and showed the unit.
        let mut desk = Desk::new();
        desk.stamped(0, GNOME_CLOCK, PushToTalk, true);
        desk.stamped(500, GNOME_CLOCK + 500, PushToTalk, true);
        desk.stamped(4000, GNOME_CLOCK + 530, PushToTalk, true);
        desk.stamped(4000, GNOME_CLOCK + 560, PushToTalk, true);
        desk.stamped(4100, GNOME_CLOCK + 4100, PushToTalk, false);
        assert_eq!(desk.commands, [(0, Start), (4100, Stop)]);
    }

    #[test]
    fn timestamps_in_seconds_do_not_stretch_the_window() {
        // xdg-desktop-portal-hyprland stamps whole seconds: a release lost
        // for 5 s is 5 apart, which must not read as 5 ms.
        const SECONDS: u64 = 1_764_500_000;
        let mut desk = Desk::new();
        desk.stamped(0, SECONDS, Toggle, true);
        desk.stamped(5000, SECONDS + 5, Toggle, true);
        desk.stamped(5100, SECONDS + 5, Toggle, false);
        assert_eq!(desk.commands, [(0, Start), (5000, Stop)]);
        // Presses and releases in seconds never pass for milliseconds.
        for (at, down) in [(5500, true), (6700, false), (9000, true), (12_400, false)] {
            desk.stamped(at, SECONDS + at / 1000, Hybrid, down);
        }
        assert!(!desk.filter.millis);
        // GNOME's first repeat shows its milliseconds.
        let mut desk = Desk::new();
        desk.signal(0, Hybrid, true);
        desk.signal(500, Hybrid, true);
        assert!(desk.filter.millis);
    }

    #[test]
    fn timestamps_in_microseconds_do_not_split_a_held_key() {
        // A held key repeated every 30 ms, stamped in microseconds: 30 000
        // apart, which must not read as 30 s.
        const MICROS: u64 = 1_764_500_000_000_000;
        let mut desk = Desk::new();
        desk.stamped(0, MICROS, PushToTalk, true);
        let mut at = 500;
        while at < 2000 {
            desk.stamped(at, MICROS + at * 1000, PushToTalk, true);
            at += 30;
        }
        desk.stamped(2000, MICROS + 2_000_000, PushToTalk, false);
        assert_eq!(desk.commands, [(0, Start), (2000, Stop)]);
    }

    #[test]
    fn a_timestamp_that_does_not_grow_falls_back_to_arrival() {
        // Backwards, as after a wrap: within the window by arrival.
        let mut filter = RepeatFilter::default();
        let t = Instant::now();
        assert_eq!(filter.filter("a", true, 5000, t), Some(Pressed));
        assert_eq!(
            filter.filter("a", true, 10, t + Duration::from_millis(30)),
            None
        );
        // A timestamp that stands still does not hold the key forever.
        let mut filter = RepeatFilter::default();
        assert_eq!(filter.filter("a", true, 7, t), Some(Pressed));
        assert_eq!(
            filter.filter("a", true, 7, t + Duration::from_secs(1)),
            None
        );
        assert_eq!(
            filter.filter("a", true, 7, t + Duration::from_secs(5)),
            Some(Pressed)
        );
    }

    #[test]
    fn changed_keys_release_every_held_shortcut() {
        // Push-to-talk held while the user rebinds: GNOME takes the key
        // away and sends no Deactivated.
        let mut desk = Desk::new();
        desk.signal(0, PushToTalk, true);
        desk.signal(500, PushToTalk, true);
        desk.changed(800);
        // The next press is a press again, at once.
        desk.signal(1000, PushToTalk, true);
        desk.signal(1500, PushToTalk, false);
        assert_eq!(
            desk.commands,
            [(0, Start), (800, Stop), (1000, Start), (1500, Stop)]
        );
        assert!(desk.filter.release_all().is_empty());
    }

    #[test]
    fn readable_trigger_rewrites_gtk_accelerators() {
        assert_eq!(
            readable_trigger("Press <Control><Alt>d"),
            "Press Ctrl+Alt+D"
        );
        assert_eq!(readable_trigger("<Shift><Super>space"), "Shift+Super+space");
        assert_eq!(readable_trigger("Ctrl+Alt+D"), "Ctrl+Alt+D");
        assert_eq!(readable_trigger("Press <Unknown>d"), "Press <Unknown>d");
        assert_eq!(readable_trigger("Press Control_R"), "Press Ctrl R");
        assert_eq!(readable_trigger("Print_Screen"), "Print_Screen");
        assert_eq!(readable_trigger(""), "");
    }

    #[test]
    fn trigger_keys_lists_each_key() {
        assert_eq!(trigger_keys("Press <Control><Alt>d"), ["Ctrl+Alt+D"]);
        assert_eq!(
            trigger_keys("Press <Control><Alt>d or Pause"),
            ["Ctrl+Alt+D", "Pause"]
        );
        assert_eq!(trigger_keys("Ctrl+Alt+D, Pause"), ["Ctrl+Alt+D", "Pause"]);
        assert_eq!(trigger_keys("Ctrl+Alt+D"), ["Ctrl+Alt+D"]);
        assert_eq!(trigger_keys("Press Control_R"), ["Ctrl R"]);
        assert_eq!(
            trigger_keys("Drücken Sie <Control>d"),
            ["Drücken Sie Ctrl+D"]
        );
        assert!(trigger_keys("").is_empty());
        assert!(trigger_keys("  ").is_empty());
    }
}
