//! Typing, the clipboard and hotkeys in X11 sessions.
//!
//! X11 desktops such as Cinnamon, MATE and XFCE have no RemoteDesktop or
//! GlobalShortcuts portal, and X11 needs none: any client may own the
//! clipboard, fake key presses through the XTEST extension and grab keys on
//! the root window. So in an X11 session the app does these itself:
//!
//! - [`offer`] owns the `CLIPBOARD` selection and answers the requests for
//!   it from a thread of its own, until another client takes it over.
//! - [`snapshot`] reads every type the clipboard holds, to restore it after a
//!   paste, as the portal and data-control paths do.
//! - [`press_paste`] presses Ctrl+V or Ctrl+Shift+V through XTEST.
//! - [`Grabs`] grabs the hotkeys' keys, follows changes of the keymap and
//!   reports their presses and releases.
//!
//! The calls block; [`unblock`] runs them off the main thread.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    self, Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask,
    GrabMode, ModMask, PropMode, SelectionNotifyEvent, Window, WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{CURRENT_TIME, NONE};

use crate::insert::PasteKeys;
use crate::shortcuts::{Binding, NewBinding, RepeatFilter, ShortcutEvent, Signal};

const XK_CONTROL_L: u32 = 0xffe3;
const XK_SHIFT_L: u32 = 0xffe1;
const XK_V: u32 = 0x76;
/// Gap between the faked key events, as the portal path keeps.
const KEY_GAP: Duration = Duration::from_millis(20);
/// How long a poll waits before it looks again.
const POLL: Duration = Duration::from_millis(5);
/// Clipboard types that are no content, which a snapshot leaves out.
const NOT_CONTENT: &[&str] = &[
    "TARGETS",
    "TIMESTAMP",
    "MULTIPLE",
    "SAVE_TARGETS",
    "DELETE",
    "INSERT_SELECTION",
    "INSERT_PROPERTY",
];

/// Whether the app runs in an X11 session: an X display and no Wayland one.
/// Inside Flatpak, `--socket=fallback-x11` gives the X display only there.
/// GTK also finds a compositor at `$XDG_RUNTIME_DIR/wayland-0` without
/// `WAYLAND_DISPLAY`, and the X display is then Xwayland's, so that socket
/// rules X11 out too.
pub fn is_session() -> bool {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let default_socket = var("XDG_RUNTIME_DIR")
        .map(|dir| std::path::Path::new(&dir).join("wayland-0"))
        .is_some_and(|socket| socket.exists());
    var("DISPLAY").is_some()
        && var("WAYLAND_DISPLAY").is_none()
        && var("XDG_SESSION_TYPE").is_none_or(|t| t != "wayland")
        && !default_socket
}

/// Runs the blocking `work` on a thread of its own and waits for it.
pub async fn unblock<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = sender.send_blocking(work());
    });
    receiver
        .recv()
        .await
        .expect("the worker thread sends its result")
}

fn connect() -> Result<(RustConnection, Window), String> {
    let (connection, screen) =
        x11rb::connect(None).map_err(|e| format!("no connection to the X server: {e}"))?;
    let root = connection
        .setup()
        .roots
        .get(screen)
        .ok_or("the X server has no such screen")?
        .root;
    Ok((connection, root))
}

fn failed(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn intern(connection: &RustConnection, name: &str) -> Result<Atom, String> {
    Ok(connection
        .intern_atom(false, name.as_bytes())
        .map_err(failed)?
        .reply()
        .map_err(failed)?
        .atom)
}

/// A window of the app's own that never shows, to own the clipboard, receive
/// a selection or wake a thread.
fn hidden_window(connection: &RustConnection, root: Window) -> Result<Window, String> {
    let window = connection.generate_id().map_err(failed)?;
    connection
        .create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .map_err(failed)?
        .check()
        .map_err(failed)?;
    Ok(window)
}

// The keyboard

/// The keysyms of each keycode, as the X server maps them.
struct Keymap {
    first: u8,
    per_keycode: usize,
    keysyms: Vec<u32>,
}

impl Keymap {
    fn read(connection: &RustConnection) -> Result<Self, String> {
        let setup = connection.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let reply = connection
            .get_keyboard_mapping(first, last - first + 1)
            .map_err(failed)?
            .reply()
            .map_err(failed)?;
        Ok(Self {
            first,
            per_keycode: usize::from(reply.keysyms_per_keycode).max(1),
            keysyms: reply.keysyms,
        })
    }

    /// The keycode that types `keysym`, preferring one that types it without
    /// Shift or another level. A Latin letter that the layout lacks, as a
    /// Cyrillic or Greek one does, is the key in its place on a US keyboard,
    /// which apps take for the letter in shortcuts.
    fn keycode(&self, keysym: u32) -> Option<u8> {
        (0..self.per_keycode)
            .find_map(|level| {
                self.keysyms
                    .chunks(self.per_keycode)
                    .position(|syms| syms.get(level) == Some(&keysym))
                    .and_then(|index| u8::try_from(usize::from(self.first) + index).ok())
            })
            .or_else(|| us_letter_keycode(keysym))
    }

    /// Every keysym of `keycode`, in all groups and levels.
    fn keysyms_of(&self, keycode: u8) -> &[u32] {
        let Some(index) = usize::from(keycode).checked_sub(usize::from(self.first)) else {
            return &[];
        };
        self.keysyms
            .chunks(self.per_keycode)
            .nth(index)
            .unwrap_or(&[])
    }
}

/// The X keycode of a letter key on a US keyboard (evdev code + 8).
fn us_letter_keycode(keysym: u32) -> Option<u8> {
    const ROWS: [(&str, u8); 3] = [("qwertyuiop", 24), ("asdfghjkl", 38), ("zxcvbnm", 52)];
    let letter = char::from_u32(keysym)?.to_ascii_lowercase();
    ROWS.iter().find_map(|(row, first)| {
        let index = row.find(letter)?;
        Some(first + u8::try_from(index).ok()?)
    })
}

/// Presses the paste keys in the focused window through XTEST.
pub fn press_paste(keys: PasteKeys) -> Result<(), String> {
    let (connection, root) = connect()?;
    connection
        .extension_information(x11rb::protocol::xtest::X11_EXTENSION_NAME)
        .map_err(failed)?
        .ok_or("the X server has no XTEST extension")?;
    let keymap = Keymap::read(&connection)?;
    let key = |keysym| {
        keymap
            .keycode(keysym)
            .ok_or_else(|| format!("no key for keysym {keysym:#x}"))
    };
    let mut held = vec![key(XK_CONTROL_L)?];
    if keys == PasteKeys::ControlShiftV {
        held.push(key(XK_SHIFT_L)?);
    }
    let v = key(XK_V)?;
    let fake = |kind: u8, keycode: u8| -> Result<(), String> {
        connection
            .xtest_fake_input(kind, keycode, CURRENT_TIME, root, 0, 0, 0)
            .map_err(failed)?;
        connection.flush().map_err(failed)?;
        std::thread::sleep(KEY_GAP);
        Ok(())
    };
    let mut down = Vec::new();
    let pressed = held.iter().chain([&v]).try_for_each(|&keycode| {
        fake(xproto::KEY_PRESS_EVENT, keycode)?;
        down.push(keycode);
        Ok::<(), String>(())
    });
    // Every key that went down goes up again, also after an error, so that
    // no Ctrl or Shift stays held for the user.
    let released = down
        .iter()
        .rev()
        .map(|&keycode| fake(xproto::KEY_RELEASE_EVENT, keycode))
        .fold(Ok(()), Result::and);
    pressed.and(released)?;
    // A round trip, so the server has handled the keys before the caller goes on.
    connection
        .get_input_focus()
        .map_err(failed)?
        .reply()
        .map_err(failed)?;
    Ok(())
}

// The clipboard

/// One type the clipboard holds: what a requestor asks for (`target`), the
/// type and format of the answer, and the answer itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    target: Atom,
    type_: Atom,
    format: u8,
    data: Vec<u8>,
}

/// What the clipboard held before a paste. Empty when nobody owned it.
pub type Snapshot = Vec<Item>;

/// The text types the app offers, as GTK and Qt ask for them.
fn text_items(server: &Server, text: &str) -> Vec<Item> {
    let atoms = &server.atoms;
    let utf8 = |target| Item {
        target,
        type_: atoms.utf8_string,
        format: 8,
        data: text.as_bytes().to_vec(),
    };
    let mut items = vec![
        utf8(atoms.utf8_string),
        Item {
            target: atoms.text_plain_utf8,
            type_: atoms.text_plain_utf8,
            format: 8,
            data: text.as_bytes().to_vec(),
        },
        utf8(atoms.text),
    ];
    // STRING is Latin-1; text beyond it goes as UTF8_STRING only.
    let latin1: Option<Vec<u8>> = text.chars().map(|c| u8::try_from(c).ok()).collect();
    if let Some(latin1) = latin1 {
        items.push(Item {
            target: AtomEnum::STRING.into(),
            type_: AtomEnum::STRING.into(),
            format: 8,
            data: latin1.clone(),
        });
        items.push(Item {
            target: atoms.text_plain,
            type_: atoms.text_plain,
            format: 8,
            data: latin1,
        });
    }
    items
}

struct Atoms {
    clipboard: Atom,
    targets: Atom,
    timestamp: Atom,
    incr: Atom,
    utf8_string: Atom,
    text: Atom,
    text_plain: Atom,
    text_plain_utf8: Atom,
    snapshot: Atom,
}

impl Atoms {
    fn intern(connection: &RustConnection) -> Result<Self, String> {
        Ok(Self {
            clipboard: intern(connection, "CLIPBOARD")?,
            targets: intern(connection, "TARGETS")?,
            timestamp: intern(connection, "TIMESTAMP")?,
            incr: intern(connection, "INCR")?,
            utf8_string: intern(connection, "UTF8_STRING")?,
            text: intern(connection, "TEXT")?,
            text_plain: intern(connection, "text/plain")?,
            text_plain_utf8: intern(connection, "text/plain;charset=utf-8")?,
            snapshot: intern(connection, "TYPEWHISPER_SNAPSHOT")?,
        })
    }
}

/// What the app offers on the clipboard while it owns it.
#[derive(Default)]
struct Offer {
    items: Vec<Item>,
    /// Counts the offers, so that a caller knows whether its own still stands.
    generation: u64,
    /// When the app took the clipboard; zero while it does not own it.
    since: u32,
}

/// The connection that owns the clipboard for the app, and the thread that
/// answers for it. One for the whole app, started on first use.
struct Server {
    connection: RustConnection,
    window: Window,
    atoms: Atoms,
    offer: Mutex<Offer>,
    /// The content requests answered for the app in front, to tell whether a
    /// paste fetched the text.
    served: AtomicU64,
    /// The client of the focused window, by the base of its resource IDs, whose
    /// requests count as `served`; 0 counts every requestor.
    focus_client: AtomicU32,
    /// The time of the last change to the server's window, for timestamps.
    time: Mutex<(u64, u32)>,
    time_changed: Condvar,
}

/// The running server. A server whose connection broke is replaced on the
/// next use, and a failed start is tried again then.
static SERVER: Mutex<Option<Arc<Server>>> = Mutex::new(None);

fn server() -> Result<Arc<Server>, String> {
    let mut current = lock(&SERVER);
    if let Some(server) = current.as_ref() {
        return Ok(Arc::clone(server));
    }
    let (connection, root) = connect()?;
    let window = hidden_window(&connection, root)?;
    let atoms = Atoms::intern(&connection)?;
    let server = Arc::new(Server {
        connection,
        window,
        atoms,
        offer: Mutex::default(),
        served: AtomicU64::new(0),
        focus_client: AtomicU32::new(0),
        time: Mutex::default(),
        time_changed: Condvar::new(),
    });
    let serving = Arc::clone(&server);
    std::thread::Builder::new()
        .name("x11-clipboard".into())
        .spawn(move || {
            serving.serve();
            let mut current = lock(&SERVER);
            if current.as_ref().is_some_and(|s| Arc::ptr_eq(s, &serving)) {
                *current = None;
            }
        })
        .map_err(failed)?;
    *current = Some(Arc::clone(&server));
    Ok(server)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Server {
    fn serve(&self) {
        while let Ok(event) = self.connection.wait_for_event() {
            match event {
                Event::SelectionRequest(request) => {
                    let _ = self.answer(&request);
                }
                Event::SelectionClear(clear) if clear.selection == self.atoms.clipboard => {
                    let mut offer = lock(&self.offer);
                    // A clear from before the app took the clipboard again is old news.
                    if clear.time == CURRENT_TIME || clear.time >= offer.since {
                        offer.items.clear();
                        offer.since = 0;
                    }
                }
                Event::PropertyNotify(change) if change.window == self.window => {
                    let mut time = lock(&self.time);
                    *time = (time.0 + 1, change.time);
                    self.time_changed.notify_all();
                }
                _ => {}
            }
        }
    }

    /// The server's time now, from a change to the app's window: the
    /// timestamp ICCCM wants for taking a selection.
    fn now(&self) -> Result<u32, String> {
        let seen = lock(&self.time).0;
        self.connection
            .change_property8(
                PropMode::APPEND,
                self.window,
                self.atoms.timestamp,
                AtomEnum::INTEGER,
                &[],
            )
            .map_err(failed)?;
        self.connection.flush().map_err(failed)?;
        let time = lock(&self.time);
        let (time, timeout) = self
            .time_changed
            .wait_timeout_while(time, Duration::from_secs(1), |t| t.0 == seen)
            .unwrap_or_else(PoisonError::into_inner);
        if timeout.timed_out() {
            return Err("the X server did not answer".into());
        }
        Ok(time.1)
    }

    /// Takes the clipboard with `items` on offer, but with `replacing` only
    /// while the offer of that number still stands. Returns the new offer's
    /// number, or `None` when another app took the clipboard meanwhile.
    fn take(&self, items: Vec<Item>, replacing: Option<u64>) -> Result<Option<u64>, String> {
        let time = self.now()?;
        let generation = {
            let mut offer = lock(&self.offer);
            if let Some(replacing) = replacing
                && (offer.generation != replacing || offer.since == 0)
            {
                return Ok(None);
            }
            offer.items = items;
            offer.generation += 1;
            offer.since = time;
            offer.generation
        };
        self.connection
            .set_selection_owner(self.window, self.atoms.clipboard, time)
            .map_err(failed)?;
        let owner = self
            .connection
            .get_selection_owner(self.atoms.clipboard)
            .map_err(failed)?
            .reply()
            .map_err(failed)?
            .owner;
        if owner != self.window {
            lock(&self.offer).since = 0;
            return Err("another app keeps the clipboard".into());
        }
        Ok(Some(generation))
    }

    /// Whether the offer numbered `generation` still stands.
    fn holds(&self, generation: u64) -> bool {
        let offer = lock(&self.offer);
        offer.generation == generation && offer.since != 0
    }

    /// Answers a request for the clipboard and tells the requestor.
    fn answer(&self, request: &xproto::SelectionRequestEvent) -> Result<(), String> {
        // Old clients name no property; then the target is the property.
        let property = if request.property == NONE {
            request.target
        } else {
            request.property
        };
        let answered = (|| {
            let offer = lock(&self.offer);
            if request.selection != self.atoms.clipboard
                || offer.since == 0
                || (request.time != CURRENT_TIME && request.time < offer.since)
            {
                return Ok(false);
            }
            let connection = &self.connection;
            if request.target == self.atoms.targets {
                let mut targets = vec![self.atoms.targets, self.atoms.timestamp];
                targets.extend(offer.items.iter().map(|item| item.target));
                connection
                    .change_property32(
                        PropMode::REPLACE,
                        request.requestor,
                        property,
                        AtomEnum::ATOM,
                        &targets,
                    )
                    .map_err(failed)?;
                return Ok(true);
            }
            if request.target == self.atoms.timestamp {
                connection
                    .change_property32(
                        PropMode::REPLACE,
                        request.requestor,
                        property,
                        AtomEnum::INTEGER,
                        &[offer.since],
                    )
                    .map_err(failed)?;
                return Ok(true);
            }
            let Some(item) = offer.items.iter().find(|i| i.target == request.target) else {
                return Ok(false);
            };
            // Larger content would need the INCR protocol; such content is not
            // offered (see `snapshot`), and dictated text is far smaller.
            if item.data.len() > max_property_bytes(connection) {
                return Ok(false);
            }
            let unit = usize::from(item.format / 8).max(1);
            connection
                .change_property(
                    PropMode::REPLACE,
                    request.requestor,
                    property,
                    item.type_,
                    item.format,
                    u32::try_from(item.data.len() / unit).map_err(failed)?,
                    &item.data,
                )
                .map_err(failed)?;
            let focus = self.focus_client.load(Ordering::Acquire);
            if focus == 0 || client(connection, request.requestor) == focus {
                self.served.fetch_add(1, Ordering::AcqRel);
            }
            Ok::<bool, String>(true)
        })()?;
        let notify = SelectionNotifyEvent {
            response_type: xproto::SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: request.requestor,
            selection: request.selection,
            target: request.target,
            property: if answered { property } else { NONE },
        };
        self.connection
            .send_event(false, request.requestor, EventMask::NO_EVENT, notify)
            .map_err(failed)?;
        self.connection.flush().map_err(failed)?;
        Ok(())
    }
}

/// The client that created `window`: the base its resource IDs share.
fn client(connection: &RustConnection, window: Window) -> u32 {
    window & !connection.setup().resource_id_mask
}

/// The most bytes one request can carry, with room for the request header.
fn max_property_bytes(connection: &RustConnection) -> usize {
    connection.maximum_request_bytes().saturating_sub(64)
}

/// Owns the clipboard with `text` on offer. Returns the offer's number for
/// [`still_offered`].
pub fn offer(text: &str) -> Result<u64, String> {
    let server = server()?;
    let items = text_items(&server, text);
    server
        .take(items, None)?
        .ok_or_else(|| "another app keeps the clipboard".into())
}

/// Whether the app still owns the clipboard with the offer numbered
/// `generation`, so that no other app copied something since.
pub fn still_offered(generation: u64) -> bool {
    server().is_ok_and(|server| server.holds(generation))
}

/// How many content requests of the app in front the app has answered.
pub fn served() -> u64 {
    server().map_or(0, |server| server.served.load(Ordering::Acquire))
}

/// Counts only the requests of the app that has the focus now, for a paste
/// into it: a clipboard manager that fetches every new content would
/// otherwise count as the paste. Returns [`served`] as it stands.
pub fn watch_focus() -> u64 {
    let Ok(server) = server() else {
        return 0;
    };
    let focus = server
        .connection
        .get_input_focus()
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .map(|reply| reply.focus)
        // None and PointerRoot name no window.
        .filter(|&focus| focus > 1)
        .map_or(0, |focus| client(&server.connection, focus));
    server.focus_client.store(focus, Ordering::Release);
    server.served.load(Ordering::Acquire)
}

/// Puts `saved` back on the clipboard, or empties it when it held nothing,
/// provided the offer numbered `generation` still stands.
pub fn restore(saved: Snapshot, generation: u64) -> Result<(), String> {
    let server = server()?;
    server.focus_client.store(0, Ordering::Release);
    if saved.is_empty() {
        let time = server.now()?;
        {
            let mut offer = lock(&server.offer);
            if offer.generation != generation || offer.since == 0 {
                return Ok(());
            }
            offer.since = 0;
        }
        server
            .connection
            .set_selection_owner(NONE, server.atoms.clipboard, time)
            .map_err(failed)?;
        server.connection.flush().map_err(failed)?;
        return Ok(());
    }
    server.take(saved, Some(generation)).map(drop)
}

/// Reads every type the clipboard holds, `None` when that is more than
/// `limit` bytes, or a type cannot be read in one piece within `timeout`;
/// then nothing is restored.
pub fn snapshot(limit: u64, timeout: Duration) -> Option<Snapshot> {
    let (connection, root) = connect().ok()?;
    let atoms = Atoms::intern(&connection).ok()?;
    let window = hidden_window(&connection, root).ok()?;
    let owner = connection
        .get_selection_owner(atoms.clipboard)
        .ok()?
        .reply()
        .ok()?
        .owner;
    if owner == NONE {
        return Some(Vec::new());
    }
    let convert = |target: Atom| -> Option<Option<(Atom, u8, Vec<u8>)>> {
        connection
            .convert_selection(
                window,
                atoms.clipboard,
                target,
                atoms.snapshot,
                CURRENT_TIME,
            )
            .ok()?;
        connection.flush().ok()?;
        let deadline = Instant::now() + timeout;
        loop {
            match connection.poll_for_event().ok()? {
                Some(Event::SelectionNotify(notify)) if notify.target == target => {
                    if notify.property == NONE {
                        return Some(None);
                    }
                    let reply = connection
                        .get_property(true, window, atoms.snapshot, AtomEnum::ANY, 0, u32::MAX / 4)
                        .ok()?
                        .reply()
                        .ok()?;
                    // Too large to come in one piece: not preserved.
                    if reply.type_ == atoms.incr || reply.bytes_after > 0 {
                        return None;
                    }
                    return Some(Some((reply.type_, reply.format, reply.value)));
                }
                Some(_) => {}
                None if Instant::now() >= deadline => return None,
                None => std::thread::sleep(POLL),
            }
        }
    };
    let (_, _, list) = convert(atoms.targets)??;
    let not_content: HashSet<Atom> = NOT_CONTENT
        .iter()
        .filter_map(|name| intern(&connection, name).ok())
        .collect();
    let targets: Vec<Atom> = list
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| u32::from_ne_bytes(*bytes))
        .filter(|target| !not_content.contains(target))
        .collect();
    let mut items = Vec::new();
    let mut total = 0u64;
    for target in targets {
        // A type the owner turns down is left out, as it could not be pasted either.
        let Some((type_, format, data)) = convert(target)? else {
            continue;
        };
        total += data.len() as u64;
        if total > limit || data.len() > max_property_bytes(&connection) {
            return None;
        }
        items.push(Item {
            target,
            type_,
            format,
            data,
        });
    }
    let _ = connection.destroy_window(window);
    let _ = connection.flush();
    Some(items)
}

// Hotkeys

/// A modifier a trigger asks for. Which real modifier bit it is depends on
/// the keymap; see [`Modifiers`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Logical {
    Ctrl,
    Alt,
    Shift,
    Super,
}

impl Logical {
    fn shown(self) -> &'static str {
        match self {
            Self::Ctrl => "Ctrl",
            Self::Alt => "Alt",
            Self::Shift => "Shift",
            Self::Super => "Meta",
        }
    }
}

/// The modifiers a binding can ask for, by their XDG shortcut names.
fn modifier(name: &str) -> Option<Logical> {
    match name.to_ascii_uppercase().as_str() {
        "CTRL" | "CONTROL" => Some(Logical::Ctrl),
        "ALT" => Some(Logical::Alt),
        "SHIFT" => Some(Logical::Shift),
        "LOGO" | "SUPER" | "META" => Some(Logical::Super),
        _ => None,
    }
}

/// The keysym of a key in a trigger, such as `d`, `Escape` or `F9`.
fn keysym(name: &str) -> Option<u32> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_graphic() {
            return Some(u32::from(c));
        }
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok())
        && (1..=24).contains(&n)
    {
        return Some(0xffbe + n - 1);
    }
    Some(match name {
        "Escape" | "Esc" => 0xff1b,
        "Pause" => 0xff13,
        "space" | "Space" => 0x20,
        "Return" | "Enter" => 0xff0d,
        "Tab" => 0xff09,
        "Insert" => 0xff63,
        "Home" => 0xff50,
        "End" => 0xff57,
        "Print" => 0xff61,
        "Scroll_Lock" | "ScrollLock" => 0xff14,
        _ => return None,
    })
}

/// A trigger in the XDG shortcuts format, such as `CTRL+ALT+d`: its
/// modifiers, its key's keysym and how the app shows it, `Ctrl+Alt+D`.
fn parse_trigger(trigger: &str) -> Option<(Vec<Logical>, u32, String)> {
    let mut parts: Vec<&str> = trigger.split('+').collect();
    let key = parts.pop()?;
    let mut modifiers = Vec::new();
    let mut shown = Vec::new();
    for part in parts {
        let logical = modifier(part)?;
        modifiers.push(logical);
        shown.push(logical.shown());
    }
    let sym = keysym(key)?;
    let key_shown = match key {
        "Escape" => "Esc".to_owned(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => k.to_owned(),
    };
    shown.push(&key_shown);
    Some((modifiers, sym, shown.join("+")))
}

const XK_NUM_LOCK: u32 = 0xff7f;
const XK_SCROLL_LOCK: u32 = 0xff14;
const XK_ALT_L: u32 = 0xffe9;
const XK_ALT_R: u32 = 0xffea;
const XK_META_L: u32 = 0xffe7;
const XK_META_R: u32 = 0xffe8;
const XK_SUPER_L: u32 = 0xffeb;
const XK_SUPER_R: u32 = 0xffec;

/// Which real modifier bit the lock keys, Alt and Super set, from the
/// modifier map. X gives Mod1 to Mod5 no fixed meaning; most layouts put Alt
/// on Mod1, Num Lock on Mod2 and Super on Mod4, and those are the fallbacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Modifiers {
    num_lock: u16,
    scroll_lock: u16,
    alt: u16,
    super_: u16,
    /// Mod2 when no key sets it any more, as after `xmodmap` moved Num Lock
    /// elsewhere: the server keeps a lock taken before the change, which
    /// would otherwise stop every hotkey until Num Lock is pressed again.
    stale: u16,
}

impl Modifiers {
    /// `modmap` is what GetModifierMapping returns: eight rows (Shift, Lock,
    /// Control, Mod1 to Mod5) of keycodes, 0 for none.
    fn find(keymap: &Keymap, modmap: &[u8]) -> Self {
        let per_modifier = modmap.len() / 8;
        // Only Mod1 to Mod5: Shift, Lock and Control mean themselves.
        let bit_of = |keysyms: &[u32]| -> u16 {
            if per_modifier == 0 {
                return 0;
            }
            (3..8)
                .find(|&row| {
                    modmap[row * per_modifier..(row + 1) * per_modifier]
                        .iter()
                        .filter(|&&keycode| keycode != 0)
                        .any(|&keycode| {
                            keymap
                                .keysyms_of(keycode)
                                .iter()
                                .any(|sym| keysyms.contains(sym))
                        })
                })
                .map_or(0, |row| 1 << row)
        };
        let or = |bit: u16, fallback: u16| if bit == 0 { fallback } else { bit };
        let m1 = u16::from(ModMask::M1);
        let m2 = u16::from(ModMask::M2);
        let alt = or(
            or(
                bit_of(&[XK_ALT_L, XK_ALT_R]),
                bit_of(&[XK_META_L, XK_META_R]),
            ),
            m1,
        );
        let super_ = or(bit_of(&[XK_SUPER_L, XK_SUPER_R]), u16::from(ModMask::M4));
        // Without a Num Lock key in the map, Mod2 is still ignored as before,
        // unless Alt or Super sits there.
        let m2_free = alt != m2 && super_ != m2;
        let num_lock = or(bit_of(&[XK_NUM_LOCK]), if m2_free { m2 } else { 0 });
        let row_empty = |row: usize| {
            modmap
                .get(row * per_modifier..(row + 1) * per_modifier)
                .is_none_or(|keycodes| keycodes.iter().all(|&keycode| keycode == 0))
        };
        Self {
            num_lock,
            scroll_lock: bit_of(&[XK_SCROLL_LOCK]),
            alt,
            super_,
            stale: if m2_free && num_lock != m2 && row_empty(4) {
                m2
            } else {
                0
            },
        }
    }

    /// The real modifier bit of a logical one.
    fn real(&self, logical: Logical) -> u16 {
        match logical {
            Logical::Ctrl => u16::from(ModMask::CONTROL),
            Logical::Shift => u16::from(ModMask::SHIFT),
            Logical::Alt => self.alt,
            Logical::Super => self.super_,
        }
    }

    /// Caps Lock, Num Lock and Scroll Lock (and a stale Mod2): the bits a
    /// grab ignores, so that a hotkey works with them on.
    fn locks(&self) -> u16 {
        u16::from(ModMask::LOCK) | self.num_lock | self.scroll_lock | self.stale
    }
}

/// Every combination of the bits in `ignored`, each once: 2 to the number of bits.
fn lock_variants(ignored: u16) -> Vec<u16> {
    let mut variants = Vec::new();
    let mut subset = ignored;
    loop {
        variants.push(subset);
        if subset == 0 {
            return variants;
        }
        subset = (subset - 1) & ignored;
    }
}

/// What a shortcut grabs under one keymap: a keycode, the real modifiers and
/// the lock bits ignored on top of them. Equal targets need no regrab.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    keycode: u8,
    modifiers: u16,
    ignored: u16,
    shown: String,
}

impl Target {
    /// Every keycode and modifier combination the target grabs.
    fn combos(&self) -> Vec<(u8, u16)> {
        lock_variants(self.ignored)
            .into_iter()
            .map(|lock| (self.keycode, self.modifiers | lock))
            .collect()
    }

    /// Whether a key event with the modifier `state` is this target's key.
    fn matches(&self, keycode: u8, state: u16) -> bool {
        // The XKB group sits above the eight modifier bits.
        self.keycode == keycode && state & 0xff & !self.ignored == self.modifiers
    }
}

/// Why a trigger gets no key under a keymap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unbound {
    /// The trigger cannot be read, or no key types its keysym.
    NoKey,
    /// The modifier, Alt or Super, sits on the same bit as a lock key, so a
    /// grab could never tell them apart.
    OnLock(Logical),
}

/// What `trigger` grabs under `keymap` and `mods`.
fn resolve(keymap: &Keymap, mods: &Modifiers, trigger: &str) -> Result<Target, Unbound> {
    let (logical, sym, shown) = parse_trigger(trigger).ok_or(Unbound::NoKey)?;
    let keycode = keymap.keycode(sym).ok_or(Unbound::NoKey)?;
    let mut modifiers = 0;
    for logical in logical {
        let bit = mods.real(logical);
        if bit & mods.locks() != 0 {
            return Err(Unbound::OnLock(logical));
        }
        modifiers |= bit;
    }
    Ok(Target {
        keycode,
        modifiers,
        ignored: mods.locks() & !modifiers,
        shown,
    })
}

/// Logs why `trigger` of shortcut `id` gets no key.
fn log_unbound(id: &str, trigger: &str, problem: Unbound) {
    match problem {
        Unbound::NoKey => {
            eprintln!(
                "typewhisper: no key for {trigger} in this keyboard layout, {id} gets no key"
            );
        }
        Unbound::OnLock(logical) => eprintln!(
            "typewhisper: {} shares its modifier with a lock key in this keyboard layout, \
             {id} gets no key",
            logical.shown()
        ),
    }
}

/// The keymap and the modifiers it puts the lock keys, Alt and Super on.
fn read_keyboard(connection: &RustConnection) -> Result<(Keymap, Modifiers), String> {
    let keymap = Keymap::read(connection)?;
    let modmap = connection
        .get_modifier_mapping()
        .map_err(failed)?
        .reply()
        .map_err(failed)?;
    let mods = Modifiers::find(&keymap, &modmap.keycodes);
    Ok((keymap, mods))
}

/// Turns on detectable auto-repeat and asks for the keymap's changes.
/// Without the first, a held key repeats as releases and presses, which
/// would end push-to-talk at once. A client that uses XKB gets no core
/// MappingNotify for `setxkbmap` and only gets one for other changes when it
/// asks for XkbMapNotify, so it asks for both XKB events. Without XKB, the
/// core MappingNotify comes anyway.
fn watch_keyboard(connection: &RustConnection) -> Result<(), String> {
    if connection
        .extension_information(xkb::X11_EXTENSION_NAME)
        .map_err(failed)?
        .is_none()
    {
        return Ok(());
    }
    let supported = connection
        .xkb_use_extension(1, 0)
        .map_err(failed)?
        .reply()
        .map_err(failed)?
        .supported;
    if !supported {
        return Ok(());
    }
    connection
        .xkb_per_client_flags(
            xkb::ID::USE_CORE_KBD.into(),
            xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT,
            xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT,
            xkb::BoolCtrl::from(0u32),
            xkb::BoolCtrl::from(0u32),
            xkb::BoolCtrl::from(0u32),
        )
        .map_err(failed)?
        .reply()
        .map_err(failed)?;
    let parts = xkb::MapPart::KEY_TYPES | xkb::MapPart::KEY_SYMS | xkb::MapPart::MODIFIER_MAP;
    // MapNotify goes in `select_all`: x11rb builds the request's affectWhich
    // from the aux (which has no MapNotify field) and `clear | select_all`,
    // and the server ignores `affect_map` without that bit.
    let selected = connection
        .xkb_select_events(
            xkb::ID::USE_CORE_KBD.into(),
            xkb::EventType::from(0u16),
            xkb::EventType::NEW_KEYBOARD_NOTIFY | xkb::EventType::MAP_NOTIFY,
            parts,
            parts,
            &xkb::SelectEventsAux::new(),
        )
        .map_err(failed)
        .and_then(|cookie| cookie.check().map_err(failed));
    if let Err(error) = selected {
        eprintln!("typewhisper: the hotkeys do not follow keyboard layout changes: {error}");
    }
    Ok(())
}

/// Grabs every one of `combos`, or none: when one fails because another app
/// holds it, the ones taken are given back.
fn grab_all(connection: &RustConnection, root: Window, combos: &[(u8, u16)]) -> bool {
    let mut taken = Vec::new();
    for &(keycode, modifiers) in combos {
        let ok = connection
            .grab_key(
                false,
                root,
                ModMask::from(modifiers),
                keycode,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )
            .is_ok_and(|cookie| cookie.check().is_ok());
        if !ok {
            ungrab_all(connection, root, &taken);
            return false;
        }
        taken.push((keycode, modifiers));
    }
    true
}

fn ungrab_all(connection: &RustConnection, root: Window, combos: &[(u8, u16)]) {
    for &(keycode, modifiers) in combos {
        let _ = connection.ungrab_key(keycode, root, ModMask::from(modifiers));
    }
}

/// A shortcut of a session and what it has grabbed now.
struct Held {
    id: String,
    trigger: Option<&'static str>,
    target: Option<Target>,
}

/// The grabs of a session, which the listening thread changes when the
/// keymap changes.
struct State {
    closed: bool,
    shortcuts: Vec<Held>,
}

impl State {
    fn bindings(&self) -> Vec<Binding> {
        self.shortcuts
            .iter()
            .map(|held| Binding {
                id: held.id.clone(),
                trigger_description: held
                    .target
                    .as_ref()
                    .map(|target| target.shown.clone())
                    .unwrap_or_default(),
            })
            .collect()
    }

    /// Puts the session's keys without modifiers, such as Esc, in
    /// [`BARE_KEYS`], in place of the ones there. Callers hold the state's
    /// lock, which comes before that of `BARE_KEYS`.
    fn publish_bare(&self, session: u64, signals: &async_channel::Sender<Signal>) {
        let mut bare = lock(&BARE_KEYS);
        bare.retain(|key| key.session != session);
        if self.closed {
            return;
        }
        bare.extend(self.shortcuts.iter().filter_map(|held| {
            let target = held.target.as_ref().filter(|t| t.modifiers == 0)?;
            Some(BareKey {
                session,
                keycode: target.keycode,
                id: held.id.clone(),
                signals: signals.clone(),
            })
        }));
    }
}

/// The hotkeys' keys, grabbed on the root window. They stay taken until
/// [`Grabs::close`] or until the value is dropped, and move with changes of
/// the keymap.
pub struct Grabs {
    session: u64,
    connection: Arc<RustConnection>,
    root: Window,
    window: Window,
    state: Arc<Mutex<State>>,
}

impl Grabs {
    /// Grabs the suggested keys of `shortcuts`. A shortcut without one, or
    /// whose key another app holds, gets no key. Returns the bindings and the
    /// presses and releases.
    pub fn bind(
        shortcuts: &[NewBinding],
    ) -> Result<(Self, Vec<Binding>, async_channel::Receiver<Signal>), String> {
        let (connection, root) = connect()?;
        let window = hidden_window(&connection, root)?;
        watch_keyboard(&connection)?;
        let (keymap, mods) = read_keyboard(&connection)?;
        let held = shortcuts
            .iter()
            .map(|shortcut| {
                let target = shortcut.trigger.and_then(|trigger| {
                    let target = resolve(&keymap, &mods, trigger)
                        .inspect_err(|&problem| log_unbound(&shortcut.id, trigger, problem))
                        .ok()?;
                    if grab_all(&connection, root, &target.combos()) {
                        Some(target)
                    } else {
                        eprintln!(
                            "typewhisper: {} is taken by another app, {} gets no key",
                            target.shown, shortcut.id
                        );
                        None
                    }
                });
                Held {
                    id: shortcut.id.clone(),
                    trigger: shortcut.trigger,
                    target,
                }
            })
            .collect();
        connection.flush().map_err(failed)?;
        let connection = Arc::new(connection);
        let (sender, receiver) = async_channel::unbounded();
        let session = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        let state = State {
            closed: false,
            shortcuts: held,
        };
        state.publish_bare(session, &sender);
        let bindings = state.bindings();
        let state = Arc::new(Mutex::new(state));
        let listener = Listener {
            connection: Arc::clone(&connection),
            root,
            session,
            window,
            state: Arc::clone(&state),
            signals: sender,
        };
        std::thread::Builder::new()
            .name("x11-hotkeys".into())
            .spawn(move || listener.listen())
            .map_err(failed)?;
        let this = Self {
            session,
            connection,
            root,
            window,
            state,
        };
        Ok((this, bindings, receiver))
    }

    /// The keys as they are grabbed now; they follow changes of the keyboard
    /// layout.
    pub fn bindings(&self) -> Vec<Binding> {
        lock(&self.state).bindings()
    }

    /// Gives the keys back and ends the listening thread.
    pub fn close(&self) {
        {
            let mut state = lock(&self.state);
            if state.closed {
                return;
            }
            state.closed = true;
            for target in state.shortcuts.iter().filter_map(|h| h.target.as_ref()) {
                ungrab_all(&self.connection, self.root, &target.combos());
            }
            lock(&BARE_KEYS).retain(|key| key.session != self.session);
        }
        let wake = ClientMessageEvent::new(32, self.window, AtomEnum::NOTICE, [0u32; 5]);
        let _ = self
            .connection
            .send_event(false, self.window, EventMask::NO_EVENT, wake);
        // A round trip, so the keys are free before a new session grabs them.
        let _ = self
            .connection
            .get_input_focus()
            .map(|cookie| cookie.reply());
    }
}

impl Drop for Grabs {
    fn drop(&mut self) {
        self.close();
    }
}

/// A key grabbed without modifiers, such as Esc, by session.
struct BareKey {
    session: u64,
    keycode: u8,
    id: String,
    signals: async_channel::Sender<Signal>,
}

static NEXT_SESSION: AtomicU64 = AtomicU64::new(0);
/// While a session's key is held, X sends that session every key, so Esc
/// pressed during push-to-talk reaches the hotkeys' session, not the one that
/// grabbed Esc. Sessions hand such keys on through this list.
static BARE_KEYS: Mutex<Vec<BareKey>> = Mutex::new(Vec::new());

/// Hands a key that another session grabbed without modifiers on to it.
fn hand_on(session: u64, keycode: u8, event: ShortcutEvent) {
    for key in lock(&BARE_KEYS).iter() {
        if key.session != session && key.keycode == keycode {
            let _ = key.signals.try_send(Signal::Key(key.id.clone(), event));
        }
    }
}

/// The thread of a session that hears its keys and the keymap's changes.
struct Listener {
    connection: Arc<RustConnection>,
    root: Window,
    session: u64,
    window: Window,
    state: Arc<Mutex<State>>,
    signals: async_channel::Sender<Signal>,
}

impl Listener {
    /// Reports the grabbed keys going down and up and regrabs them when the
    /// keymap changes, until [`Grabs::close`].
    fn listen(self) {
        let connection = &*self.connection;
        let mut repeats = RepeatFilter::default();
        let mut held: Vec<(u8, String)> = Vec::new();
        // A keymap change comes as a burst of events: the ones queued are
        // handled first, then the grabs follow once.
        let mut dirty = false;
        loop {
            let event = if dirty {
                match connection.poll_for_event() {
                    Ok(Some(event)) => event,
                    Ok(None) => {
                        dirty = false;
                        if self.refresh().is_err() {
                            break;
                        }
                        continue;
                    }
                    Err(_) => break,
                }
            } else {
                match connection.wait_for_event() {
                    Ok(event) => event,
                    Err(_) => break,
                }
            };
            let signal = match event {
                Event::MappingNotify(notify) if notify.request != xproto::Mapping::POINTER => {
                    dirty = true;
                    None
                }
                Event::XkbNewKeyboardNotify(_) | Event::XkbMapNotify(_) => {
                    dirty = true;
                    None
                }
                Event::KeyPress(press) => {
                    let state = u16::from(press.state);
                    let id = lock(&self.state)
                        .shortcuts
                        .iter()
                        .find(|h| {
                            h.target
                                .as_ref()
                                .is_some_and(|t| t.matches(press.detail, state))
                        })
                        .map(|h| h.id.clone());
                    if id.is_none() {
                        hand_on(self.session, press.detail, ShortcutEvent::Pressed);
                    }
                    id.and_then(|id| {
                        if !held.iter().any(|(k, _)| *k == press.detail) {
                            held.push((press.detail, id.clone()));
                        }
                        repeats
                            .filter(&id, true)
                            .map(|event| Signal::Key(id, event))
                    })
                }
                // A release counts whatever modifiers went up first, and the
                // key it was pressed on, also after a regrab.
                Event::KeyRelease(release) => {
                    let index = held
                        .iter()
                        .position(|(keycode, _)| *keycode == release.detail);
                    if index.is_none() {
                        hand_on(self.session, release.detail, ShortcutEvent::Released);
                    }
                    index.map(|index| held.remove(index).1).and_then(|id| {
                        repeats
                            .filter(&id, false)
                            .map(|event| Signal::Key(id, event))
                    })
                }
                Event::ClientMessage(message) if message.window == self.window => break,
                _ => None,
            };
            if let Some(signal) = signal
                && self.signals.send_blocking(signal).is_err()
            {
                break;
            }
        }
        let _ = connection.destroy_window(self.window);
        let _ = connection.flush();
    }

    /// Grabs the keys the shortcuts have under the keymap now, and tells the
    /// app when one moved. Errs when the app no longer listens.
    fn refresh(&self) -> Result<(), ()> {
        let connection = &*self.connection;
        let (keymap, mods) = match read_keyboard(connection) {
            Ok(keyboard) => keyboard,
            Err(error) => {
                eprintln!("typewhisper: cannot read the changed keyboard layout: {error}");
                return Ok(());
            }
        };
        let changed = {
            let mut state = lock(&self.state);
            if state.closed {
                return Ok(());
            }
            let before = state.bindings();
            let mut regrabbed = false;
            for held in &mut state.shortcuts {
                let Some(trigger) = held.trigger else {
                    continue;
                };
                let resolved = resolve(&keymap, &mods, trigger);
                let new = resolved.as_ref().ok().cloned();
                if new == held.target {
                    continue;
                }
                regrabbed = true;
                let old_combos = held.target.as_ref().map(Target::combos).unwrap_or_default();
                let new_combos = new.as_ref().map(Target::combos).unwrap_or_default();
                // The new keys first: grabbing a combination again only
                // replaces it, and no other app can take the key in between.
                let fresh: Vec<_> = new_combos
                    .iter()
                    .filter(|combo| !old_combos.contains(combo))
                    .copied()
                    .collect();
                let old_keycode = held.target.as_ref().map(|t| t.keycode);
                if let Some(target) = &new
                    && !grab_all(connection, self.root, &fresh)
                {
                    // The old keycode types something else now: let it go too.
                    ungrab_all(connection, self.root, &old_combos);
                    held.target = None;
                    eprintln!(
                        "typewhisper: the keyboard changed, {} is taken by another app, {} gets no key",
                        target.shown, held.id
                    );
                    continue;
                }
                let stale: Vec<_> = old_combos
                    .iter()
                    .filter(|combo| !new_combos.contains(combo))
                    .copied()
                    .collect();
                ungrab_all(connection, self.root, &stale);
                let keycode =
                    |k: Option<u8>| k.map_or_else(|| "none".to_owned(), |k| k.to_string());
                match (&new, resolved) {
                    (Some(target), _) if old_keycode == Some(target.keycode) => eprintln!(
                        "typewhisper: the lock keys moved, {} stays on {}",
                        held.id, target.shown
                    ),
                    (Some(target), _) => eprintln!(
                        "typewhisper: the keyboard changed, {} is now on {} (keycode {} → {})",
                        held.id,
                        target.shown,
                        keycode(old_keycode),
                        target.keycode
                    ),
                    (None, Err(problem)) => log_unbound(&held.id, trigger, problem),
                    (None, Ok(_)) => {}
                }
                held.target = new;
            }
            if regrabbed {
                state.publish_bare(self.session, &self.signals);
                let _ = connection.flush();
            }
            let after = state.bindings();
            (after != before).then_some(after)
        };
        match changed {
            Some(bindings) => self
                .signals
                .send_blocking(Signal::Changed(bindings))
                .map_err(drop),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xdg_triggers() {
        let (modifiers, sym, shown) = parse_trigger("CTRL+ALT+d").unwrap();
        assert_eq!(modifiers, [Logical::Ctrl, Logical::Alt]);
        assert_eq!(sym, u32::from(b'd'));
        assert_eq!(shown, "Ctrl+Alt+D");
        let (modifiers, sym, shown) = parse_trigger("Escape").unwrap();
        assert!(modifiers.is_empty());
        assert_eq!(sym, 0xff1b);
        assert_eq!(shown, "Esc");
        assert_eq!(parse_trigger("SHIFT+F9").unwrap().1, 0xffc6);
        assert_eq!(parse_trigger("LOGO+d").unwrap().2, "Meta+D");
        assert!(parse_trigger("HYPER+d").is_none());
        assert!(parse_trigger("CTRL+Nonsense").is_none());
    }

    /// A keymap of keycodes 8 to 15 with two columns each: Alt_L, Num_Lock,
    /// Super_L, Scroll_Lock, `d`, `e`, Meta_L and nothing.
    fn keymap_with_modifier_keys() -> Keymap {
        Keymap {
            first: 8,
            per_keycode: 2,
            keysyms: vec![
                XK_ALT_L,
                XK_META_L,
                XK_NUM_LOCK,
                0,
                XK_SUPER_L,
                0,
                XK_SCROLL_LOCK,
                0,
                0x64,
                0x44,
                0x65,
                0x45,
                XK_META_L,
                0,
                0,
                0,
            ],
        }
    }

    /// A modifier map with two keycodes per modifier and `rows` filled in.
    fn modmap(rows: &[(usize, u8)]) -> Vec<u8> {
        let mut map = vec![0; 16];
        for &(row, keycode) in rows {
            let slot = if map[row * 2] == 0 {
                row * 2
            } else {
                row * 2 + 1
            };
            map[slot] = keycode;
        }
        map
    }

    const M: [u16; 6] = [0, 1 << 3, 1 << 4, 1 << 5, 1 << 6, 1 << 7];

    #[test]
    fn finds_num_lock_on_its_modifier() {
        let keymap = keymap_with_modifier_keys();
        // The usual map: Alt on Mod1, Num Lock on Mod2, Super on Mod4.
        let usual = Modifiers::find(&keymap, &modmap(&[(3, 8), (4, 9), (6, 10)]));
        assert_eq!(
            usual,
            Modifiers {
                num_lock: M[2],
                scroll_lock: 0,
                alt: M[1],
                super_: M[4],
                stale: 0,
            }
        );
        // Num Lock on Mod3, Scroll Lock on Mod5, Super on Mod4.
        let moved = Modifiers::find(&keymap, &modmap(&[(5, 9), (7, 11), (6, 10)]));
        assert_eq!(moved.num_lock, M[3]);
        assert_eq!(moved.scroll_lock, M[5]);
        assert_eq!(moved.super_, M[4]);
        // No key sets Mod2 any more: a lock from before still counts as one.
        assert_eq!(moved.stale, M[2]);
        assert_eq!(moved.locks(), u16::from(ModMask::LOCK) | M[2] | M[3] | M[5]);
        // No Alt in the map: Mod1. No Num Lock: Mod2.
        assert_eq!(moved.alt, M[1]);
        let empty = Modifiers::find(&keymap, &modmap(&[]));
        assert_eq!(
            (empty.num_lock, empty.alt, empty.super_, empty.stale),
            (M[2], M[1], M[4], 0)
        );
        // Meta only counts without Alt; Alt in another column of its key counts.
        let meta = Modifiers::find(&keymap, &modmap(&[(5, 14)]));
        assert_eq!(meta.alt, M[3]);
        let alt_first = Modifiers::find(&keymap, &modmap(&[(5, 14), (7, 8)]));
        assert_eq!(alt_first.alt, M[5]);
        // Shift, Lock and Control rows never count.
        let low = Modifiers::find(&keymap, &modmap(&[(0, 8), (1, 9), (2, 10)]));
        assert_eq!((low.alt, low.num_lock, low.super_), (M[1], M[2], M[4]));
        // Alt on Mod2 and no Num Lock key: Mod2 is not ignored then.
        let alt_on_m2 = Modifiers::find(&keymap, &modmap(&[(4, 8)]));
        assert_eq!(
            (alt_on_m2.alt, alt_on_m2.num_lock, alt_on_m2.stale),
            (M[2], 0, 0)
        );
    }

    #[test]
    fn lock_variants_combines_each_lock_once() {
        let lock = u16::from(ModMask::LOCK);
        let mut two = lock_variants(lock | M[2]);
        two.sort_unstable();
        assert_eq!(two, [0, lock, M[2], lock | M[2]]);
        let three: HashSet<u16> = lock_variants(lock | M[2] | M[5]).into_iter().collect();
        assert_eq!(three.len(), 8);
        assert!(three.iter().all(|v| v & !(lock | M[2] | M[5]) == 0));
        assert_eq!(lock_variants(0), [0]);
    }

    #[test]
    fn resolve_changes_with_the_keymap() {
        let keymap = keymap_with_modifier_keys();
        let usual = Modifiers::find(&keymap, &modmap(&[(3, 8), (4, 9), (6, 10)]));
        let target = resolve(&keymap, &usual, "CTRL+ALT+d").unwrap();
        assert_eq!(
            target,
            Target {
                keycode: 12,
                modifiers: u16::from(ModMask::CONTROL) | M[1],
                ignored: u16::from(ModMask::LOCK) | M[2],
                shown: "Ctrl+Alt+D".into(),
            }
        );
        assert_eq!(target.combos().len(), 4);
        assert_eq!(resolve(&keymap, &usual, "CTRL+ALT+d"), Ok(target.clone()));
        // `d` moves to keycode 13.
        let mut moved = keymap_with_modifier_keys();
        moved.keysyms.swap(8, 10);
        moved.keysyms.swap(9, 11);
        let other = resolve(&moved, &usual, "CTRL+ALT+d").unwrap();
        assert_eq!(other.keycode, 13);
        assert_ne!(other, target);
        // Num Lock on another modifier changes only what is ignored.
        // (Keycode 15 keeps Mod2 in use.)
        let num_lock_m3 = Modifiers::find(&keymap, &modmap(&[(3, 8), (4, 15), (5, 9), (6, 10)]));
        let target_m3 = resolve(&keymap, &num_lock_m3, "CTRL+ALT+d").unwrap();
        assert_eq!(target_m3.ignored, u16::from(ModMask::LOCK) | M[3]);
        assert!(target_m3.matches(12, u16::from(ModMask::CONTROL) | M[1] | M[3]));
        assert!(!target_m3.matches(12, u16::from(ModMask::CONTROL) | M[1] | M[2]));
        // Without a key on Mod2, a Mod2 still locked from before is ignored too.
        let stale = Modifiers::find(&keymap, &modmap(&[(3, 8), (5, 9), (6, 10)]));
        let target_stale = resolve(&keymap, &stale, "CTRL+ALT+d").unwrap();
        assert!(target_stale.matches(12, u16::from(ModMask::CONTROL) | M[1] | M[2] | M[3]));
        assert_eq!(target_stale.combos().len(), 8);
        // The XKB group in bits 13 and 14 does not count.
        assert!(target.matches(12, u16::from(ModMask::CONTROL) | M[1] | (1 << 13)));
        // Alt on the Num Lock bit can never be told apart: no key.
        let alt_on_lock = Modifiers::find(&keymap, &modmap(&[(4, 8), (4, 9)]));
        assert_eq!(
            resolve(&keymap, &alt_on_lock, "CTRL+ALT+d"),
            Err(Unbound::OnLock(Logical::Alt))
        );
        assert_eq!(
            resolve(&keymap, &alt_on_lock, "CTRL+d").unwrap().keycode,
            12
        );
        assert_eq!(resolve(&keymap, &usual, "CTRL+F13"), Err(Unbound::NoKey));
    }

    #[test]
    fn finds_the_keycode_of_the_lowest_level() {
        // Keycodes 10 to 12, two levels each: v/V, Cyrillic, then a key with v on level 2.
        let keymap = Keymap {
            first: 10,
            per_keycode: 2,
            keysyms: vec![0x30, 0x76, 0x76, 0x56, 0x6c6, 0x6e6],
        };
        assert_eq!(keymap.keycode(0x76), Some(11));
        assert_eq!(keymap.keycode(0x30), Some(10));
        assert_eq!(keymap.keycode(0xffe3), None);
    }

    /// Against the X server of the session: `cargo test -p tw-platform -- --ignored x11`.
    #[test]
    #[ignore = "needs an X11 display"]
    fn offers_reads_back_and_restores_the_clipboard() {
        let before = snapshot(1 << 20, Duration::from_millis(500)).expect("readable clipboard");
        let generation = offer("Grüße 🎙").unwrap();
        let mine = snapshot(1 << 20, Duration::from_millis(500)).unwrap();
        let utf8 = intern(&connect().unwrap().0, "UTF8_STRING").unwrap();
        let text = mine.iter().find(|item| item.target == utf8).unwrap();
        assert_eq!(text.data, "Grüße 🎙".as_bytes());
        // No STRING: the text is not Latin-1.
        assert!(
            !mine
                .iter()
                .any(|item| item.target == u32::from(AtomEnum::STRING))
        );
        assert!(still_offered(generation));
        restore(before.clone(), generation).unwrap();
        let after = snapshot(1 << 20, Duration::from_millis(500)).unwrap();
        let data = |items: &Snapshot| {
            let mut data: Vec<_> = items.iter().map(|i| (i.target, i.data.clone())).collect();
            data.sort();
            data
        };
        assert_eq!(data(&after), data(&before));
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn hears_a_grabbed_key_go_down_and_up() {
        let shortcut = NewBinding {
            id: "test".into(),
            description: "test".into(),
            trigger: Some("CTRL+SHIFT+Pause"),
        };
        let (grabs, bindings, signals) = Grabs::bind(&[shortcut]).unwrap();
        assert_eq!(bindings[0].trigger_description, "Ctrl+Shift+Pause");
        let (connection, root) = connect().unwrap();
        let keymap = Keymap::read(&connection).unwrap();
        let fake = |kind, keysym| {
            let keycode = keymap.keycode(keysym).unwrap();
            connection
                .xtest_fake_input(kind, keycode, CURRENT_TIME, root, 0, 0, 0)
                .unwrap();
            connection.flush().unwrap();
            std::thread::sleep(KEY_GAP);
        };
        fake(xproto::KEY_PRESS_EVENT, XK_CONTROL_L);
        fake(xproto::KEY_PRESS_EVENT, XK_SHIFT_L);
        fake(xproto::KEY_PRESS_EVENT, 0xff13);
        fake(xproto::KEY_RELEASE_EVENT, XK_SHIFT_L);
        fake(xproto::KEY_RELEASE_EVENT, XK_CONTROL_L);
        fake(xproto::KEY_RELEASE_EVENT, 0xff13);
        let next = || {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                match signals.try_recv() {
                    Ok(signal) => return Some(signal),
                    Err(_) if Instant::now() >= deadline => return None,
                    Err(_) => std::thread::sleep(POLL),
                }
            }
        };
        let event = |event| Some(Signal::Key("test".into(), event));
        assert_eq!(next(), event(crate::shortcuts::ShortcutEvent::Pressed));
        assert_eq!(next(), event(crate::shortcuts::ShortcutEvent::Released));
        grabs.close();
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn esc_reaches_its_session_while_a_hotkey_is_held() {
        let binding = |id: &str, trigger| NewBinding {
            id: id.into(),
            description: id.into(),
            trigger: Some(trigger),
        };
        let (hotkey, _, _hotkey_signals) =
            Grabs::bind(&[binding("hold", "CTRL+SHIFT+Pause")]).unwrap();
        let (escape, bindings, escape_signals) = Grabs::bind(&[binding("esc", "Escape")]).unwrap();
        assert_eq!(bindings[0].trigger_description, "Esc");
        let (connection, root) = connect().unwrap();
        let keymap = Keymap::read(&connection).unwrap();
        let fake = |kind, keysym| {
            let keycode = keymap.keycode(keysym).unwrap();
            connection
                .xtest_fake_input(kind, keycode, CURRENT_TIME, root, 0, 0, 0)
                .unwrap();
            connection.flush().unwrap();
            std::thread::sleep(KEY_GAP);
        };
        let held = [XK_CONTROL_L, XK_SHIFT_L, 0xff13];
        for keysym in held {
            fake(xproto::KEY_PRESS_EVENT, keysym);
        }
        fake(xproto::KEY_PRESS_EVENT, 0xff1b);
        fake(xproto::KEY_RELEASE_EVENT, 0xff1b);
        for keysym in held.into_iter().rev() {
            fake(xproto::KEY_RELEASE_EVENT, keysym);
        }
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            escape_signals.try_recv().ok(),
            Some(Signal::Key("esc".into(), ShortcutEvent::Pressed))
        );
        hotkey.close();
        escape.close();
    }

    /// Waits up to two seconds for the next signal.
    fn next_signal(signals: &async_channel::Receiver<Signal>) -> Option<Signal> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match signals.try_recv() {
                Ok(signal) => return Some(signal),
                Err(_) if Instant::now() >= deadline => return None,
                Err(_) => std::thread::sleep(POLL),
            }
        }
    }

    /// Presses or releases `keycode` through XTEST.
    fn fake_key(connection: &RustConnection, root: Window, kind: u8, keycode: u8) {
        connection
            .xtest_fake_input(kind, keycode, CURRENT_TIME, root, 0, 0, 0)
            .unwrap();
        connection.flush().unwrap();
        std::thread::sleep(KEY_GAP);
    }

    /// Gives a keycode its keysyms back when a test ends, also on a failure.
    struct Restore<'a> {
        connection: &'a RustConnection,
        keycode: u8,
        keysyms: Vec<u32>,
    }

    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            let per_keycode = u8::try_from(self.keysyms.len()).unwrap();
            let _ = self.connection.change_keyboard_mapping(
                1,
                self.keycode,
                per_keycode,
                &self.keysyms,
            );
            let _ = self.connection.flush();
        }
    }

    /// Puts a keysym on a keycode that types nothing and takes it off again;
    /// the grab follows both changes.
    #[test]
    #[ignore = "needs an X11 display"]
    fn regrabs_when_a_key_moves() {
        let (connection, root) = connect().unwrap();
        let keymap = Keymap::read(&connection).unwrap();
        // F20 to F24: a keysym the layout lacks.
        let (number, sym) = (20..=24)
            .map(|n| (n, 0xffbe + n - 1))
            .find(|&(_, sym)| keymap.keycode(sym).is_none())
            .expect("a free keysym among F20 to F24");
        let free = (keymap.first..=connection.setup().max_keycode)
            .rev()
            .find(|&keycode| keymap.keysyms_of(keycode).iter().all(|&s| s == 0))
            .expect("a keycode without keysyms");
        let trigger: &'static str = format!("CTRL+SHIFT+F{number}").leak();
        let shortcut = NewBinding {
            id: "moving".into(),
            description: "moving".into(),
            trigger: Some(trigger),
        };
        let (grabs, bindings, signals) = Grabs::bind(&[shortcut]).unwrap();
        assert_eq!(bindings[0].trigger_description, "");
        let per_keycode = keymap.per_keycode;
        let restore = Restore {
            connection: &connection,
            keycode: free,
            keysyms: vec![0; per_keycode],
        };
        let mut keysyms = vec![0; per_keycode];
        keysyms[0] = sym;
        connection
            .change_keyboard_mapping(1, free, u8::try_from(per_keycode).unwrap(), &keysyms)
            .unwrap()
            .check()
            .unwrap();
        let shown = format!("Ctrl+Shift+F{number}");
        let changed = |description: &str| {
            Some(Signal::Changed(vec![Binding {
                id: "moving".into(),
                trigger_description: description.into(),
            }]))
        };
        assert_eq!(next_signal(&signals), changed(&shown));
        assert_eq!(grabs.bindings()[0].trigger_description, shown);
        let control = keymap.keycode(XK_CONTROL_L).unwrap();
        let shift = keymap.keycode(XK_SHIFT_L).unwrap();
        for keycode in [control, shift, free] {
            fake_key(&connection, root, xproto::KEY_PRESS_EVENT, keycode);
        }
        for keycode in [free, shift, control] {
            fake_key(&connection, root, xproto::KEY_RELEASE_EVENT, keycode);
        }
        let key = |event| Some(Signal::Key("moving".into(), event));
        assert_eq!(next_signal(&signals), key(ShortcutEvent::Pressed));
        assert_eq!(next_signal(&signals), key(ShortcutEvent::Released));
        drop(restore);
        assert_eq!(next_signal(&signals), changed(""));
        assert_eq!(grabs.bindings()[0].trigger_description, "");
        grabs.close();
    }

    /// Turns Num Lock on for the test, whichever modifier it sets, and back
    /// off afterwards. The Num Lock light of the desktop blinks briefly.
    #[test]
    #[ignore = "needs an X11 display"]
    fn hears_a_hotkey_with_num_lock_on() {
        struct Toggle<'a>(&'a RustConnection, Window, u8);
        impl Drop for Toggle<'_> {
            fn drop(&mut self) {
                fake_key(self.0, self.1, xproto::KEY_PRESS_EVENT, self.2);
                fake_key(self.0, self.1, xproto::KEY_RELEASE_EVENT, self.2);
            }
        }
        let (connection, root) = connect().unwrap();
        let (keymap, mods) = read_keyboard(&connection).unwrap();
        let num_lock = keymap.keycode(XK_NUM_LOCK).expect("a Num Lock key");
        let state = || {
            let pointer = connection.query_pointer(root).unwrap().reply().unwrap();
            u16::from(pointer.mask)
        };
        let _toggle = (state() & mods.num_lock == 0).then(|| {
            let toggle = Toggle(&connection, root, num_lock);
            fake_key(&connection, root, xproto::KEY_PRESS_EVENT, num_lock);
            fake_key(&connection, root, xproto::KEY_RELEASE_EVENT, num_lock);
            toggle
        });
        assert_ne!(state() & mods.num_lock, 0, "Num Lock is on");
        let shortcut = NewBinding {
            id: "test".into(),
            description: "test".into(),
            trigger: Some("CTRL+SHIFT+Pause"),
        };
        let (grabs, _, signals) = Grabs::bind(&[shortcut]).unwrap();
        let keys = [XK_CONTROL_L, XK_SHIFT_L, 0xff13].map(|sym| keymap.keycode(sym).unwrap());
        for keycode in keys {
            fake_key(&connection, root, xproto::KEY_PRESS_EVENT, keycode);
        }
        for keycode in keys.into_iter().rev() {
            fake_key(&connection, root, xproto::KEY_RELEASE_EVENT, keycode);
        }
        let key = |event| Some(Signal::Key("test".into(), event));
        assert_eq!(next_signal(&signals), key(ShortcutEvent::Pressed));
        assert_eq!(next_signal(&signals), key(ShortcutEvent::Released));
        grabs.close();
    }

    #[test]
    fn types_a_latin_letter_that_the_layout_lacks() {
        // A Cyrillic layout: no Latin letters at all.
        let keymap = Keymap {
            first: 8,
            per_keycode: 1,
            keysyms: vec![0x6c6; 100],
        };
        assert_eq!(keymap.keycode(u32::from(b'v')), Some(55));
        assert_eq!(keymap.keycode(u32::from(b'd')), Some(40));
        assert_eq!(keymap.keycode(0xff1b), None);
    }
}
