//! Typing, the clipboard and hotkeys in X11 sessions.
//!
//! X11 desktops such as Cinnamon, MATE and XFCE have no RemoteDesktop or
//! GlobalShortcuts portal, and X11 needs none: any client may own the
//! clipboard, fake key presses through the XTEST extension and grab keys on
//! the root window. So in an X11 session the app does these itself:
//!
//! - [`offer`] owns the `CLIPBOARD` selection and answers the requests for
//!   it from a thread of its own, until another client takes it over. A
//!   dictation that is only on the clipboard for the paste carries
//!   `x-kde-passwordManagerHint`, which keeps it out of the histories of
//!   Klipper, CopyQ and GPaste.
//!   Content larger than [`INCR_CHUNK`] goes in pieces through the INCR
//!   protocol of ICCCM 2.7.2, and a request for `MULTIPLE` fetches several
//!   types at once, as clipboard managers do.
//! - [`snapshot`] reads the types the clipboard holds, to restore them after a
//!   paste, as the portal and data-control paths do. It reads INCR transfers
//!   too, and leaves out the copies a toolkit encodes from an image it also
//!   offers as `image/png` (see [`crate::insert::read_order`]).
//! - [`hand_off`] asks the desktop's clipboard manager to take over what the
//!   app offers before it quits (SAVE_TARGETS), so that it outlives the app.
//! - [`press_paste`] presses Ctrl+V or Ctrl+Shift+V through XTEST.
//! - [`Grabs`] grabs the hotkeys' keys, any number for each, follows changes
//!   of the keymap, reports their presses and releases and which keys it
//!   could not take: one another app holds (BadAccess) or the layout lacks.
//!   [`probe`] tells whether a key could be taken, before the app's key
//!   recorder keeps it.
//!
//! The calls block; [`unblock`] runs them off the main thread.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::ReplyError;
use x11rb::protocol::ErrorKind;
use x11rb::protocol::Event;
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    self, Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _,
    CreateWindowAux, EventMask, GrabMode, ModMask, PropMode, Property, SelectionNotifyEvent,
    Window, WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{CURRENT_TIME, NONE};

use crate::insert::PasteKeys;
use crate::shortcuts::{Binding, KeyProblem, NewBinding, ShortcutEvent, Signal};

const XK_CONTROL_L: u32 = 0xffe3;
const XK_SHIFT_L: u32 = 0xffe1;
const XK_V: u32 = 0x76;
/// Gap between the faked key events, so the app in front has taken the
/// modifiers before V arrives. Apps that follow the modifiers themselves, as
/// browsers and Java do, are said to miss keys that come back to back; this
/// is above xdotool's default of 12 ms.
const KEY_GAP: Duration = Duration::from_millis(20);
/// The longest [`next_event`] sleeps before it looks at x11rb's queue again.
const WAKE: Duration = Duration::from_millis(100);
/// Content up to this size goes in one property, larger content in pieces of
/// this size (INCR), as GTK sends them.
pub const INCR_CHUNK: usize = 256 * 1024;
/// How long a requestor may take to fetch one piece of an INCR transfer
/// before the app gives the transfer up, as Qt waits.
const SEND_IDLE: Duration = Duration::from_secs(5);
/// Clipboard types that are no content, which a snapshot leaves out.
/// `PIXMAP`, `BITMAP`, `DRAWABLE` and `COLORMAP` are IDs of the owner's
/// resources, which point at nothing once that owner is gone.
const NOT_CONTENT: [&str; 12] = [
    "TARGETS",
    "TIMESTAMP",
    "MULTIPLE",
    "SAVE_TARGETS",
    "TARGET_SIZES",
    "DELETE",
    "INSERT_SELECTION",
    "INSERT_PROPERTY",
    "PIXMAP",
    "BITMAP",
    "DRAWABLE",
    "COLORMAP",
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

#[cfg(test)]
fn intern(connection: &RustConnection, name: &str) -> Result<Atom, String> {
    Ok(connection
        .intern_atom(false, name.as_bytes())
        .map_err(failed)?
        .reply()
        .map_err(failed)?
        .atom)
}

/// Interns `names` with one round trip for all of them.
fn intern_all<const N: usize>(
    connection: &RustConnection,
    names: [&str; N],
) -> Result<[Atom; N], String> {
    let cookies = names.map(|name| connection.intern_atom(false, name.as_bytes()));
    let mut atoms = [NONE; N];
    for (atom, cookie) in atoms.iter_mut().zip(cookies) {
        *atom = cookie.map_err(failed)?.reply().map_err(failed)?.atom;
    }
    Ok(atoms)
}

/// The next event, or `None` once `until` has passed. Looks at what x11rb
/// has queued first, then sleeps in poll(2) on the socket. Only for the
/// app's private connections, which no other thread reads.
fn next_event(connection: &RustConnection, until: Instant) -> Result<Option<Event>, String> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    loop {
        if let Some(event) = connection.poll_for_event().map_err(failed)? {
            return Ok(Some(event));
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        let timeout = Timespec::try_from(left.min(WAKE)).map_err(failed)?;
        let mut fds = [PollFd::new(connection.stream(), PollFlags::IN)];
        match poll(&mut fds, Some(&timeout)) {
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(failed(error)),
        }
    }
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

/// Presses the paste keys in the focused window through XTEST. Returns
/// [`served`] as it stood right before V went down: a fetch counted until
/// then cannot have been the paste, such as an app in front that reads the
/// new clipboard content as soon as the owner changes.
pub fn press_paste(keys: PasteKeys) -> Result<u64, String> {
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
    // The gap goes before every event but the first: after the last, the
    // round trip below follows.
    let first = std::cell::Cell::new(true);
    let before_v = std::cell::Cell::new(0);
    let fake = |kind: u8, keycode: u8| -> Result<(), String> {
        if !first.replace(false) {
            std::thread::sleep(KEY_GAP);
        }
        if kind == xproto::KEY_PRESS_EVENT && keycode == v {
            before_v.set(served());
        }
        connection
            .xtest_fake_input(kind, keycode, CURRENT_TIME, root, 0, 0, 0)
            .map_err(failed)?;
        connection.flush().map_err(failed)?;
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
    Ok(before_v.get())
}

// The clipboard

/// One type the clipboard holds: what a requestor asks for (`target`), the
/// type and format of the answer, and the answer itself.
///
/// The bytes are shared: an INCR transfer keeps its own handle on them, also
/// after the offer changed, and restoring copies nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    target: Atom,
    type_: Atom,
    format: u8,
    data: Arc<[u8]>,
}

/// What the clipboard held before a paste. Empty when nobody owned it.
pub type Snapshot = Vec<Item>;

/// What tells clipboard managers with a history (Klipper, CopyQ, GPaste) not
/// to keep the content, as wl-clipboard-rs sets it on Wayland.
const PASSWORD_HINT: &str = "x-kde-passwordManagerHint";

/// The text types the app offers, as GTK and Qt ask for them, and with
/// `sensitive` the hint that keeps the text out of clipboard histories.
fn text_items(server: &Server, text: &str, sensitive: bool) -> Vec<Item> {
    let atoms = &server.atoms;
    let bytes: Arc<[u8]> = Arc::from(text.as_bytes());
    let utf8 = |target| Item {
        target,
        type_: atoms.utf8_string,
        format: 8,
        data: Arc::clone(&bytes),
    };
    let mut items = vec![
        utf8(atoms.utf8_string),
        Item {
            target: atoms.text_plain_utf8,
            type_: atoms.text_plain_utf8,
            format: 8,
            data: Arc::clone(&bytes),
        },
        utf8(atoms.text),
    ];
    // STRING is Latin-1; text beyond it goes as UTF8_STRING only.
    let latin1: Option<Arc<[u8]>> = text.chars().map(|c| u8::try_from(c).ok()).collect();
    if let Some(latin1) = latin1 {
        items.push(Item {
            target: AtomEnum::STRING.into(),
            type_: AtomEnum::STRING.into(),
            format: 8,
            data: Arc::clone(&latin1),
        });
        items.push(Item {
            target: atoms.text_plain,
            type_: atoms.text_plain,
            format: 8,
            data: latin1,
        });
    }
    if sensitive {
        // As Qt serves any MIME type: the type is the target.
        items.push(Item {
            target: atoms.password_hint,
            type_: atoms.password_hint,
            format: 8,
            data: Arc::from(&b"secret"[..]),
        });
    }
    items
}

struct Atoms {
    clipboard: Atom,
    targets: Atom,
    timestamp: Atom,
    incr: Atom,
    multiple: Atom,
    atom_pair: Atom,
    save_targets: Atom,
    null: Atom,
    utf8_string: Atom,
    text: Atom,
    text_plain: Atom,
    text_plain_utf8: Atom,
    password_hint: Atom,
    snapshot: Atom,
}

impl Atoms {
    fn intern(connection: &RustConnection) -> Result<Self, String> {
        let [
            clipboard,
            targets,
            timestamp,
            incr,
            multiple,
            atom_pair,
            save_targets,
            null,
            utf8_string,
            text,
            text_plain,
            text_plain_utf8,
            password_hint,
            snapshot,
        ] = intern_all(
            connection,
            [
                "CLIPBOARD",
                "TARGETS",
                "TIMESTAMP",
                "INCR",
                "MULTIPLE",
                "ATOM_PAIR",
                "SAVE_TARGETS",
                "NULL",
                "UTF8_STRING",
                "TEXT",
                "text/plain",
                "text/plain;charset=utf-8",
                PASSWORD_HINT,
                "TYPEWHISPER_SNAPSHOT",
            ],
        )?;
        Ok(Self {
            clipboard,
            targets,
            timestamp,
            incr,
            multiple,
            atom_pair,
            save_targets,
            null,
            utf8_string,
            text,
            text_plain,
            text_plain_utf8,
            password_hint,
            snapshot,
        })
    }
}

/// Content that goes to a requestor in pieces (INCR, ICCCM 2.7.2): the next
/// piece is written each time the requestor deleted the last one.
struct Transfer {
    requestor: Window,
    property: Atom,
    type_: Atom,
    format: u8,
    data: Arc<[u8]>,
    /// How many bytes went out so far.
    offset: usize,
    /// When the transfer is given up unless the requestor fetches a piece.
    until: Instant,
}

impl Transfer {
    fn unit(&self) -> usize {
        usize::from(self.format / 8).max(1)
    }

    /// The bytes of the next piece, at most `size` and whole units of the
    /// format; empty once everything went out.
    fn next_chunk(&mut self, size: usize) -> Range<usize> {
        let unit = self.unit();
        let size = (size / unit).max(1) * unit;
        let start = self.offset.min(self.data.len());
        let end = start + (self.data.len() - start).min(size) / unit * unit;
        self.offset = end;
        start..end
    }
}

/// The (target, property) pairs of a `MULTIPLE` request; an odd atom at the
/// end is no pair and is left out.
fn atom_pairs(values: &[u32]) -> Vec<(Atom, Atom)> {
    values
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[target, property]| (target, property))
        .collect()
}

/// Server time `time` is `since` or later. The 32-bit millisecond times
/// wrap after about 49.7 days, so, as ICCCM clients do, the later of two
/// times is the one less than half the range ahead.
fn not_before(time: u32, since: u32) -> bool {
    time.wrapping_sub(since) < 1 << 31
}

/// What the app offers on the clipboard while it owns it.
#[derive(Default)]
struct Offer {
    items: Vec<Item>,
    /// Counts the offers, so that a caller knows whether its own still stands.
    generation: u64,
    /// When the app took the clipboard; zero while it does not own it.
    since: u32,
    /// The dictation of a paste whose previous content comes back right
    /// after it: not handed to the clipboard manager when the app quits.
    transient: bool,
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
        // Errors of requests whose answer nobody waits for, such as BadWindow
        // for a requestor that went away, arrive as events and are ignored.
        let mut transfers: Vec<Transfer> = Vec::new();
        while let Ok(event) = self.connection.wait_for_event() {
            self.drop_stalled(&mut transfers);
            match event {
                Event::SelectionRequest(request) => {
                    let _ = self.answer(&request, &mut transfers);
                }
                Event::SelectionClear(clear) if clear.selection == self.atoms.clipboard => {
                    let mut offer = lock(&self.offer);
                    // A clear from before the app took the clipboard again is old news.
                    if clear.time == CURRENT_TIME || not_before(clear.time, offer.since) {
                        offer.items.clear();
                        offer.since = 0;
                    }
                }
                Event::PropertyNotify(change) if change.window == self.window => {
                    let mut time = lock(&self.time);
                    *time = (time.0 + 1, change.time);
                    self.time_changed.notify_all();
                }
                // A requestor fetched a piece of an INCR transfer. The new
                // values on its window are the app's own writes.
                Event::PropertyNotify(change) if change.state == Property::DELETE => {
                    let _ = self.send_next(&mut transfers, change.window, change.atom);
                }
                Event::DestroyNotify(destroyed) => {
                    transfers.retain(|t| t.requestor != destroyed.window);
                }
                _ => {}
            }
        }
    }

    /// Gives up the transfers whose requestor stopped fetching.
    fn drop_stalled(&self, transfers: &mut Vec<Transfer>) {
        let now = Instant::now();
        let stalled: Vec<Window> = transfers
            .iter()
            .filter(|t| t.until <= now)
            .map(|t| t.requestor)
            .collect();
        if stalled.is_empty() {
            return;
        }
        transfers.retain(|t| t.until > now);
        for window in stalled {
            self.release(transfers, window);
        }
        let _ = self.connection.flush();
    }

    /// Stops listening to `window` once no transfer goes to it any more.
    fn release(&self, transfers: &[Transfer], window: Window) {
        if !transfers.iter().any(|t| t.requestor == window) {
            let _ = self.connection.change_window_attributes(
                window,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
            );
        }
    }

    /// Writes the next piece of the transfer to `property` of `window`, or
    /// the empty property that ends it.
    fn send_next(
        &self,
        transfers: &mut Vec<Transfer>,
        window: Window,
        property: Atom,
    ) -> Result<(), String> {
        let Some(index) = transfers
            .iter()
            .position(|t| t.requestor == window && t.property == property)
        else {
            return Ok(());
        };
        let size = incr_threshold(&self.connection);
        let transfer = &mut transfers[index];
        let range = transfer.next_chunk(size);
        let done = range.is_empty();
        let unit = transfer.unit();
        transfer.until = Instant::now() + SEND_IDLE;
        self.connection
            .change_property(
                PropMode::REPLACE,
                window,
                property,
                transfer.type_,
                transfer.format,
                u32::try_from(range.len() / unit).map_err(failed)?,
                &transfer.data[range],
            )
            .map_err(failed)?;
        if done {
            transfers.remove(index);
            self.release(transfers, window);
        }
        self.connection.flush().map_err(failed)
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
    fn take(
        &self,
        items: Vec<Item>,
        replacing: Option<u64>,
        transient: bool,
    ) -> Result<Option<u64>, String> {
        let time = self.now()?;
        let generation = {
            let mut offer = lock(&self.offer);
            if let Some(replacing) = replacing
                && (offer.generation != replacing || offer.since == 0)
            {
                return Ok(None);
            }
            offer.items = items;
            offer.transient = transient;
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
    fn answer(
        &self,
        request: &xproto::SelectionRequestEvent,
        transfers: &mut Vec<Transfer>,
    ) -> Result<(), String> {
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
                || (request.time != CURRENT_TIME && !not_before(request.time, offer.since))
            {
                return Ok(false);
            }
            if request.target == self.atoms.multiple {
                // MULTIPLE names its pairs in the property, so it needs one.
                if request.property == NONE {
                    return Ok(false);
                }
                return self.convert_multiple(&offer, request.requestor, property, transfers);
            }
            self.convert(
                &offer,
                request.requestor,
                request.target,
                property,
                transfers,
            )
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

    /// Answers a request for several targets at once, as clipboard managers
    /// send them: `property` holds (target, property) pairs, converted in
    /// order. A pair that fails gets None as its property, as GTK and Xt do.
    fn convert_multiple(
        &self,
        offer: &Offer,
        requestor: Window,
        property: Atom,
        transfers: &mut Vec<Transfer>,
    ) -> Result<bool, String> {
        let reply = self
            .connection
            .get_property(false, requestor, property, AtomEnum::ANY, 0, u32::MAX / 4)
            .map_err(failed)?
            .reply()
            .map_err(failed)?;
        let Some(values) = reply.value32() else {
            return Ok(false);
        };
        let values: Vec<u32> = values.collect();
        let mut answered = Vec::new();
        for (target, target_property) in atom_pairs(&values) {
            let converted = target_property != NONE
                && target != self.atoms.multiple
                && self
                    .convert(offer, requestor, target, target_property, transfers)
                    .unwrap_or(false);
            answered.extend([target, if converted { target_property } else { NONE }]);
        }
        self.connection
            .change_property32(
                PropMode::REPLACE,
                requestor,
                property,
                self.atoms.atom_pair,
                &answered,
            )
            .map_err(failed)?;
        Ok(true)
    }

    /// Writes `target` of `offer` to `property` of `requestor`: in one piece
    /// up to [`incr_threshold`], larger content in pieces (INCR). False when
    /// the offer has no such target.
    fn convert(
        &self,
        offer: &Offer,
        requestor: Window,
        target: Atom,
        property: Atom,
        transfers: &mut Vec<Transfer>,
    ) -> Result<bool, String> {
        let connection = &self.connection;
        let atoms = &self.atoms;
        if target == atoms.targets {
            let mut targets = vec![
                atoms.targets,
                atoms.timestamp,
                atoms.multiple,
                atoms.save_targets,
            ];
            targets.extend(offer.items.iter().map(|item| item.target));
            connection
                .change_property32(
                    PropMode::REPLACE,
                    requestor,
                    property,
                    AtomEnum::ATOM,
                    &targets,
                )
                .map_err(failed)?;
            return Ok(true);
        }
        if target == atoms.timestamp {
            connection
                .change_property32(
                    PropMode::REPLACE,
                    requestor,
                    property,
                    AtomEnum::INTEGER,
                    &[offer.since],
                )
                .map_err(failed)?;
            return Ok(true);
        }
        // A target with a side effect, listed in TARGETS as the freedesktop
        // clipboard manager specification asks. Its answer is empty.
        if target == atoms.save_targets {
            connection
                .change_property32(PropMode::REPLACE, requestor, property, atoms.null, &[])
                .map_err(failed)?;
            return Ok(true);
        }
        let Some(item) = offer.items.iter().find(|i| i.target == target) else {
            return Ok(false);
        };
        // A new request for the same property replaces a transfer still running.
        let before = transfers.len();
        transfers.retain(|t| !(t.requestor == requestor && t.property == property));
        let unit = usize::from(item.format / 8).max(1);
        if item.data.len() <= incr_threshold(connection) {
            connection
                .change_property(
                    PropMode::REPLACE,
                    requestor,
                    property,
                    item.type_,
                    item.format,
                    u32::try_from(item.data.len() / unit).map_err(failed)?,
                    &item.data,
                )
                .map_err(failed)?;
            if transfers.len() < before {
                self.release(transfers, requestor);
            }
        } else {
            // The app's own window takes no transfers: it listens to its
            // property changes for the time already.
            if requestor == self.window {
                return Ok(false);
            }
            // Listening first, so that no delete of the requestor goes unseen.
            connection
                .change_window_attributes(
                    requestor,
                    &ChangeWindowAttributesAux::new()
                        .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY),
                )
                .map_err(failed)?;
            // The size is a lower bound; larger content says the most it can.
            let size = u32::try_from(item.data.len()).unwrap_or(u32::MAX);
            connection
                .change_property32(PropMode::REPLACE, requestor, property, atoms.incr, &[size])
                .map_err(failed)?;
            transfers.push(Transfer {
                requestor,
                property,
                type_: item.type_,
                format: item.format,
                data: Arc::clone(&item.data),
                offset: 0,
                until: Instant::now() + SEND_IDLE,
            });
        }
        let focus = self.focus_client.load(Ordering::Acquire);
        if focus == 0 || client(connection, requestor) == focus {
            self.served.fetch_add(1, Ordering::AcqRel);
        }
        Ok(true)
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

/// Content up to this size goes in one property; larger content goes in
/// pieces of this size.
fn incr_threshold(connection: &RustConnection) -> usize {
    max_property_bytes(connection).min(INCR_CHUNK)
}

/// How long text the app offers is meant to stay on the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stay {
    /// Copied text: it stays, and clipboard histories may keep it.
    Kept,
    /// A dictation with "Preserve clipboard content" on whose previous
    /// content could not be read: it stays, but marked for clipboard
    /// histories not to keep it.
    Marked,
    /// A dictation that is on the clipboard only for the paste, before the
    /// previous content comes back: marked, and not handed to the clipboard
    /// manager when the app quits meanwhile (see [`hand_off`]).
    Transient,
}

/// Owns the clipboard with `text` on offer. Returns the offer's number for
/// [`still_offered`].
pub fn offer(text: &str, stay: Stay) -> Result<u64, String> {
    let server = server()?;
    let items = text_items(&server, text, stay != Stay::Kept);
    server
        .take(items, None, stay == Stay::Transient)?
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
/// otherwise count as the paste.
pub fn watch_focus() {
    let Ok(server) = server() else {
        return;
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
    server.take(saved, Some(generation), false).map(drop)
}

/// What reading one target of a selection gave.
#[derive(Debug)]
enum Read {
    /// The owner turned the target down.
    Refused,
    Data {
        type_: Atom,
        format: u8,
        data: Vec<u8>,
    },
    /// More than the budget; whatever arrived is dropped.
    TooLarge,
    /// No answer in time, the connection failed or the owner broke off an
    /// INCR transfer; whatever arrived is dropped.
    Failed,
}

/// Whether a property read back holds content: one that was never written
/// (or was deleted) has type None and format 0, and only 8, 16 and 32 can be
/// served again.
fn is_content(type_: Atom, format: u8) -> bool {
    type_ != NONE && matches!(format, 8 | 16 | 32)
}

/// Asks the owner of `selection` for `target` into `property` of `window`
/// and reads the answer, see [`read_reply`]. `idle` bounds each wait,
/// `until` the whole read.
#[allow(clippy::too_many_arguments)]
fn read_target(
    connection: &RustConnection,
    window: Window,
    atoms: &Atoms,
    selection: Atom,
    target: Atom,
    budget: u64,
    idle: Duration,
    until: Instant,
) -> Read {
    let property = atoms.snapshot;
    // A leftover would look like the answer, as Qt also guards against.
    let _ = connection.delete_property(window, property);
    let sent = connection
        .convert_selection(window, selection, target, property, CURRENT_TIME)
        .is_ok()
        && connection.flush().is_ok();
    if !sent {
        return Read::Failed;
    }
    let wait = (Instant::now() + idle).min(until);
    loop {
        match next_event(connection, wait) {
            Ok(Some(Event::SelectionNotify(notify)))
                if notify.requestor == window
                    && notify.selection == selection
                    && notify.target == target =>
            {
                if notify.property == NONE {
                    return Read::Refused;
                }
                return read_reply(
                    connection,
                    window,
                    notify.property,
                    atoms,
                    budget,
                    idle,
                    until,
                );
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => return Read::Failed,
        }
    }
}

/// Reads the answer an owner wrote to `property` of `window`, deleting it as
/// ICCCM asks. Content of type INCR comes in pieces (ICCCM 2.7.2): each
/// delete asks for the next one, and an empty piece ends it. Each piece
/// must come within `idle`, and all of them by `until`.
fn read_reply(
    connection: &RustConnection,
    window: Window,
    property: Atom,
    atoms: &Atoms,
    budget: u64,
    idle: Duration,
    until: Instant,
) -> Read {
    let get = || {
        connection
            .get_property(true, window, property, AtomEnum::ANY, 0, u32::MAX / 4)
            .ok()?
            .reply()
            .ok()
    };
    let Some(reply) = get() else {
        return Read::Failed;
    };
    if reply.type_ != atoms.incr {
        // An owner that names a property but never writes it gave nothing,
        // as if it had refused.
        if !is_content(reply.type_, reply.format) {
            return Read::Refused;
        }
        if reply.bytes_after > 0 {
            return Read::Failed;
        }
        if reply.value.len() as u64 > budget {
            return Read::TooLarge;
        }
        return Read::Data {
            type_: reply.type_,
            format: reply.format,
            data: reply.value,
        };
    }
    // The size is a lower bound, so above the budget there is no point.
    let announced = reply.value32().and_then(|mut v| v.next()).unwrap_or(0);
    if u64::from(announced) > budget {
        return Read::TooLarge;
    }
    let mut data = Vec::new();
    let mut kind = None;
    loop {
        let wait = (Instant::now() + idle).min(until);
        loop {
            match next_event(connection, wait) {
                Ok(Some(Event::PropertyNotify(change)))
                    if change.window == window
                        && change.atom == property
                        && change.state == Property::NEW_VALUE =>
                {
                    break;
                }
                // Among them the deletes of the pieces read.
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => return Read::Failed,
            }
        }
        let Some(piece) = get() else {
            return Read::Failed;
        };
        // A piece that is gone again, or of no format, breaks the transfer;
        // read as the empty last piece it would cut the content short.
        if !is_content(piece.type_, piece.format) {
            return Read::Failed;
        }
        let (type_, format) = *kind.get_or_insert((piece.type_, piece.format));
        if piece.value.is_empty() {
            return Read::Data {
                type_,
                format,
                data,
            };
        }
        data.extend_from_slice(&piece.value);
        if data.len() as u64 > budget {
            return Read::TooLarge;
        }
    }
}

/// The app's own offer, while it owns the clipboard: a snapshot of it needs
/// no round trip through the X server. Never starts a server.
fn own_offer() -> Option<Snapshot> {
    let server = lock(&SERVER).clone()?;
    let owner = server
        .connection
        .get_selection_owner(server.atoms.clipboard)
        .ok()?
        .reply()
        .ok()?
        .owner;
    let offer = lock(&server.offer);
    (owner == server.window && offer.since != 0).then(|| offer.items.clone())
}

/// Reads what the clipboard holds, to restore it after a paste, `limit`
/// bytes at most. `Some(empty)` when nobody owns it.
///
/// Types are left out only as a whole: one the owner refuses, one that does
/// not fit in what is left of `limit`, and the copies a toolkit encodes from
/// an image it also offers as `image/png` (see
/// [`crate::insert::read_order`]). Each wait may take `idle`, the whole read
/// `total`; after the first wait that runs out, the types read so far are
/// kept. A restored clipboard may therefore lack a rich format. `None`, so
/// that nothing is restored, when the list of types cannot be read or none
/// of them could.
pub fn snapshot(limit: u64, idle: Duration, total: Duration) -> Option<Snapshot> {
    own_offer().or_else(|| read_clipboard(limit, idle, total))
}

/// [`snapshot`] through the X server.
fn read_clipboard(limit: u64, idle: Duration, total: Duration) -> Option<Snapshot> {
    let until = Instant::now() + total;
    let (connection, root) = connect().ok()?;
    let atoms = Atoms::intern(&connection).ok()?;
    let owner = connection
        .get_selection_owner(atoms.clipboard)
        .ok()?
        .reply()
        .ok()?
        .owner;
    if owner == NONE {
        return Some(Vec::new());
    }
    let mut window = hidden_window(&connection, root).ok()?;
    let read = |window, target, budget| {
        read_target(
            &connection,
            window,
            &atoms,
            atoms.clipboard,
            target,
            budget,
            idle,
            until,
        )
    };
    let Read::Data { data: list, .. } = read(window, atoms.targets, limit) else {
        return None;
    };
    let not_content: HashSet<Atom> = intern_all(&connection, NOT_CONTENT)
        .map(HashSet::from)
        .ok()?;
    let mut targets: Vec<Atom> = Vec::new();
    for target in list
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_ne_bytes(*b))
    {
        if target != NONE && !not_content.contains(&target) && !targets.contains(&target) {
            targets.push(target);
        }
    }
    if targets.is_empty() {
        return Some(Vec::new());
    }
    let names = atom_names(&connection, &targets);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut items = Vec::new();
    let mut dropped = Vec::new();
    let mut png_read = false;
    let mut used = 0u64;
    let mut order = crate::insert::read_order(&names).into_iter();
    for index in order.by_ref() {
        let name = names[index];
        if crate::insert::skips(name, png_read) {
            continue;
        }
        match read(window, targets[index], limit - used) {
            Read::Data {
                type_,
                format,
                data,
            } => {
                used += data.len() as u64;
                png_read |= name.eq_ignore_ascii_case(crate::insert::PNG);
                items.push((
                    index,
                    Item {
                        target: targets[index],
                        type_,
                        format,
                        data: data.into(),
                    },
                ));
            }
            // A type the owner turns down could not be pasted either.
            Read::Refused => {}
            Read::TooLarge => {
                dropped.push(name);
                // Pieces of the transfer given up may still arrive; the next
                // type goes to a fresh window.
                let _ = connection.destroy_window(window);
                window = hidden_window(&connection, root).ok()?;
            }
            Read::Failed => {
                dropped.push(name);
                break;
            }
        }
    }
    // What remains after a failed wait is not asked for.
    dropped.extend(
        order
            .map(|index| names[index])
            .filter(|name| !crate::insert::skips(name, png_read)),
    );
    let _ = connection.destroy_window(window);
    let _ = connection.flush();
    if items.is_empty() {
        return None;
    }
    if !dropped.is_empty() {
        eprintln!(
            "typewhisper: the clipboard is restored without {}",
            dropped.join(", ")
        );
    }
    // In the order the owner offered them.
    items.sort_by_key(|&(index, _)| index);
    Some(items.into_iter().map(|(_, item)| item).collect())
}

/// How long quitting waits for the clipboard manager to take the clipboard
/// over. Qt waits 5 s; csd-clipboard takes well under a second for 32 MB.
pub const HAND_OFF_TIMEOUT: Duration = Duration::from_secs(3);

/// What became of the app's clipboard content at [`hand_off`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandOff {
    /// The app does not own the clipboard.
    NotOwner,
    /// No clipboard manager runs; the content goes with the app.
    NoManager,
    /// The dictation of a paste that was to be replaced by the previous
    /// content again; it goes with the app, and the clipboard ends up empty.
    Transient,
    /// The clipboard manager has the content and owns the clipboard.
    Saved,
    /// The clipboard manager turned the request down.
    Refused,
    TimedOut,
    Failed(String),
}

/// Before the app quits: asks the desktop's clipboard manager to take over
/// what the app offers on the clipboard, as GTK and Qt apps do (freedesktop
/// clipboard manager specification), so that it outlives the app. Blocks up
/// to `timeout`, while the app's clipboard thread serves the manager. Does
/// nothing when the app never owned the clipboard, so also outside X11.
pub fn hand_off(timeout: Duration) -> HandOff {
    hand_off_to("CLIPBOARD_MANAGER", timeout)
}

/// [`hand_off`] to the owner of the selection `manager`.
fn hand_off_to(manager: &str, timeout: Duration) -> HandOff {
    let until = Instant::now() + timeout;
    // Never starts a server: without one, the app owns nothing.
    let Some(server) = lock(&SERVER).clone() else {
        return HandOff::NotOwner;
    };
    let (targets, transient) = {
        let offer = lock(&server.offer);
        if offer.since == 0 {
            return HandOff::NotOwner;
        }
        let targets: Vec<Atom> = offer.items.iter().map(|item| item.target).collect();
        (targets, offer.transient)
    };
    let owner = server
        .connection
        .get_selection_owner(server.atoms.clipboard)
        .map_err(failed)
        .and_then(|cookie| cookie.reply().map_err(failed));
    match owner {
        Ok(owner) if owner.owner == server.window => {}
        Ok(_) => return HandOff::NotOwner,
        Err(error) => return HandOff::Failed(error),
    }
    if transient {
        return HandOff::Transient;
    }
    ask_manager(&server, manager, &targets, until).unwrap_or_else(HandOff::Failed)
}

/// Sends the clipboard manager SAVE_TARGETS for `targets` and waits for its
/// answer, which it gives once it has fetched them (through MULTIPLE).
fn ask_manager(
    server: &Server,
    manager: &str,
    targets: &[Atom],
    until: Instant,
) -> Result<HandOff, String> {
    let (connection, root) = connect()?;
    let [manager, save_targets, property] =
        intern_all(&connection, [manager, "SAVE_TARGETS", "TYPEWHISPER_SAVE"])?;
    let owner = connection
        .get_selection_owner(manager)
        .map_err(failed)?
        .reply()
        .map_err(failed)?
        .owner;
    if owner == NONE {
        return Ok(HandOff::NoManager);
    }
    let window = hidden_window(&connection, root)?;
    connection
        .change_property32(PropMode::REPLACE, window, property, AtomEnum::ATOM, targets)
        .map_err(failed)?;
    // A real time at or after the offer's, which the manager passes on to
    // its MULTIPLE request.
    let time = server.now()?;
    connection
        .convert_selection(window, manager, save_targets, property, time)
        .map_err(failed)?;
    connection.flush().map_err(failed)?;
    let result = loop {
        match next_event(&connection, until)? {
            Some(Event::SelectionNotify(notify))
                if notify.requestor == window
                    && notify.selection == manager
                    && notify.target == save_targets =>
            {
                break if notify.property == NONE {
                    HandOff::Refused
                } else {
                    HandOff::Saved
                };
            }
            Some(_) => {}
            None => break HandOff::TimedOut,
        }
    };
    // Only now: csd-clipboard drops what it fetched when the requestor's
    // window goes away before its answer.
    let _ = connection.destroy_window(window);
    let _ = connection.flush();
    Ok(result)
}

/// The names of `atoms`, with one round trip for all; empty for an unknown one.
fn atom_names(connection: &RustConnection, atoms: &[Atom]) -> Vec<String> {
    let cookies: Vec<_> = atoms
        .iter()
        .map(|&atom| connection.get_atom_name(atom))
        .collect();
    cookies
        .into_iter()
        .map(|cookie| {
            cookie
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .map(|reply| String::from_utf8_lossy(&reply.name).into_owned())
                .unwrap_or_default()
        })
        .collect()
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
            Self::Super => "Super",
        }
    }
}

/// A trigger in the XDG shortcuts format, such as `CTRL+ALT+d`: its
/// modifiers, its key's keysym and how the app shows it, `Ctrl+Alt+D`. See
/// [`crate::keys`] for the keys it may name.
fn parse_trigger(trigger: &str) -> Option<(Vec<Logical>, u32, String)> {
    let shortcut = crate::keys::Shortcut::parse(trigger)?;
    let mods = shortcut.mods;
    let modifiers = [
        (mods.ctrl, Logical::Ctrl),
        (mods.alt, Logical::Alt),
        (mods.shift, Logical::Shift),
        (mods.logo, Logical::Super),
    ]
    .into_iter()
    .filter_map(|(on, logical)| on.then_some(logical))
    .collect();
    Some((modifiers, shortcut.key.keysym, shortcut.label()))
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
    /// The trigger cannot be read.
    Unreadable,
    /// No key types its keysym.
    NoKey,
    /// The modifier, Alt or Super, sits on the same bit as a lock key, so a
    /// grab could never tell them apart.
    OnLock(Logical),
}

/// What `trigger` grabs under `keymap` and `mods`.
fn resolve(keymap: &Keymap, mods: &Modifiers, trigger: &str) -> Result<Target, Unbound> {
    let (logical, sym, shown) = parse_trigger(trigger).ok_or(Unbound::Unreadable)?;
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

impl Unbound {
    fn problem(self) -> KeyProblem {
        match self {
            Unbound::NoKey => KeyProblem::NotInLayout,
            Unbound::Unreadable | Unbound::OnLock(_) => KeyProblem::Unknown,
        }
    }
}

/// Logs why `trigger` of shortcut `id` gets no key.
fn log_unbound(id: &str, trigger: &str, problem: Unbound) {
    match problem {
        Unbound::Unreadable => {
            eprintln!("typewhisper: cannot read the key {trigger:?}, {id} does not get it");
        }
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

/// Grabs every one of `combos`, or none: when one fails, the ones taken are
/// given back. BadAccess means that another app holds the combination; any
/// other error is logged and counts as [`KeyProblem::Unknown`].
fn grab_all(
    connection: &RustConnection,
    root: Window,
    combos: &[(u8, u16)],
) -> Result<(), KeyProblem> {
    let mut taken = Vec::new();
    for &(keycode, modifiers) in combos {
        let grabbed = connection
            .grab_key(
                false,
                root,
                ModMask::from(modifiers),
                keycode,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )
            .map_err(ReplyError::from)
            .and_then(|cookie| cookie.check());
        if let Err(error) = grabbed {
            ungrab_all(connection, root, &taken);
            return Err(match error {
                ReplyError::X11Error(e) if e.error_kind == ErrorKind::Access => KeyProblem::Taken,
                error => {
                    eprintln!("typewhisper: grabbing keycode {keycode} failed: {error}");
                    KeyProblem::Unknown
                }
            });
        }
        taken.push((keycode, modifiers));
    }
    Ok(())
}

/// Whether `trigger` could be grabbed now: a connection of its own grabs it
/// and gives it back at once. `Err(Taken)` when another client holds it,
/// which includes the app's own hotkeys' session, so the caller compares
/// with its own keys first. Blocks; see [`unblock`].
pub fn probe(trigger: &str) -> Result<(), KeyProblem> {
    let (connection, root) = connect().map_err(|error| {
        eprintln!("typewhisper: cannot check {trigger}: {error}");
        KeyProblem::Unknown
    })?;
    let (keymap, mods) = read_keyboard(&connection).map_err(|error| {
        eprintln!("typewhisper: cannot check {trigger}: {error}");
        KeyProblem::Unknown
    })?;
    let target = resolve(&keymap, &mods, trigger).map_err(Unbound::problem)?;
    let combos = target.combos();
    grab_all(&connection, root, &combos)?;
    ungrab_all(&connection, root, &combos);
    // A round trip, so the key is free again when this returns.
    let _ = connection.get_input_focus().map(|cookie| cookie.reply());
    Ok(())
}

fn ungrab_all(connection: &RustConnection, root: Window, combos: &[(u8, u16)]) {
    for &(keycode, modifiers) in combos {
        let _ = connection.ungrab_key(keycode, root, ModMask::from(modifiers));
    }
}

/// One key of a shortcut and what it has grabbed now. A shortcut with
/// several keys has one for each.
struct Held {
    id: String,
    trigger: String,
    target: Option<Target>,
    /// Why it has no target, while it has none.
    problem: Option<KeyProblem>,
}

/// The grabs of a session, which the listening thread changes when the
/// keymap changes.
struct State {
    closed: bool,
    /// The shortcuts' IDs in the order they were bound, also those without
    /// a key.
    ids: Vec<String>,
    shortcuts: Vec<Held>,
}

impl State {
    /// Each shortcut with the keys it has grabbed, joined by `, ` as KDE
    /// describes several keys, see [`crate::shortcuts::trigger_keys`].
    fn bindings(&self) -> Vec<Binding> {
        self.ids
            .iter()
            .map(|id| Binding {
                id: id.clone(),
                trigger_description: self
                    .shortcuts
                    .iter()
                    .filter(|held| held.id == *id)
                    .filter_map(|held| held.target.as_ref())
                    .map(|target| target.shown.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            })
            .collect()
    }

    fn problems(&self) -> Vec<(String, String, KeyProblem)> {
        self.shortcuts
            .iter()
            .filter_map(|held| Some((held.id.clone(), held.trigger.clone(), held.problem?)))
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
    /// Grabs the keys of `shortcuts`, each on its own: a key that another
    /// app holds or that the keyboard layout lacks is left out and reported
    /// by [`Grabs::problems`], and a shortcut may end up without a key.
    /// Returns the bindings and the presses and releases.
    pub fn bind(
        shortcuts: &[NewBinding],
    ) -> Result<(Self, Vec<Binding>, async_channel::Receiver<Signal>), String> {
        let (connection, root) = connect()?;
        let window = hidden_window(&connection, root)?;
        watch_keyboard(&connection)?;
        let (keymap, mods) = read_keyboard(&connection)?;
        let mut held: Vec<Held> = Vec::new();
        for shortcut in shortcuts {
            for trigger in &shortcut.triggers {
                let (target, problem) = match resolve(&keymap, &mods, trigger) {
                    Err(unbound) => {
                        log_unbound(&shortcut.id, trigger, unbound);
                        (None, Some(unbound.problem()))
                    }
                    // A second key on the same combination would only
                    // replace the first grab.
                    Ok(target) if held.iter().any(|h| h.target.as_ref() == Some(&target)) => {
                        eprintln!(
                            "typewhisper: {} is already a key of this session, {} does not get it",
                            target.shown, shortcut.id
                        );
                        (None, Some(KeyProblem::Unknown))
                    }
                    Ok(target) => match grab_all(&connection, root, &target.combos()) {
                        Ok(()) => (Some(target), None),
                        Err(problem) => {
                            if problem == KeyProblem::Taken {
                                eprintln!(
                                    "typewhisper: {} is taken by another app, {} does not get it",
                                    target.shown, shortcut.id
                                );
                            }
                            (None, Some(problem))
                        }
                    },
                };
                held.push(Held {
                    id: shortcut.id.clone(),
                    trigger: trigger.clone(),
                    target,
                    problem,
                });
            }
        }
        connection.flush().map_err(failed)?;
        let connection = Arc::new(connection);
        let (sender, receiver) = async_channel::unbounded();
        let session = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        let state = State {
            closed: false,
            ids: shortcuts.iter().map(|s| s.id.clone()).collect(),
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

    /// The keys that have no grab now, as shortcut ID, trigger and why.
    pub fn problems(&self) -> Vec<(String, String, KeyProblem)> {
        lock(&self.state).problems()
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

/// The grabbed keys that are down, by keycode, and the hotkey each went
/// down for. A hotkey can have several keys; it is down while any of them
/// is, so it goes down with the first and up with the last.
#[derive(Default)]
struct HeldKeys(Vec<(u8, String)>);

impl HeldKeys {
    /// Whether `keycode` is down for a hotkey. X repeats a held key as
    /// presses, with the modifiers held at that moment.
    fn is_held(&self, keycode: u8) -> bool {
        self.0.iter().any(|(key, _)| *key == keycode)
    }

    /// Notes `keycode` going down for `id`. True when the hotkey goes down
    /// with it, false when another of its keys already holds it down.
    fn press(&mut self, keycode: u8, id: &str) -> bool {
        if self.is_held(keycode) {
            return false;
        }
        let first = !self.0.iter().any(|(_, held)| held == id);
        self.0.push((keycode, id.to_owned()));
        first
    }

    /// Notes `keycode` going up: the hotkey it was down for, and whether
    /// that goes up with it. None when the key was not down for a hotkey.
    fn release(&mut self, keycode: u8) -> Option<(String, bool)> {
        let index = self.0.iter().position(|(key, _)| *key == keycode)?;
        let (_, id) = self.0.remove(index);
        let last = !self.0.iter().any(|(_, held)| *held == id);
        Some((id, last))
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
        let mut held = HeldKeys::default();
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
                // A key already held for a hotkey only repeats: the
                // modifiers pressed since do not make it another hotkey.
                Event::KeyPress(press) if held.is_held(press.detail) => None,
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
                    match id {
                        Some(id) => held
                            .press(press.detail, &id)
                            .then_some(Signal::Key(id, ShortcutEvent::Pressed)),
                        None => {
                            hand_on(self.session, press.detail, ShortcutEvent::Pressed);
                            None
                        }
                    }
                }
                // A release counts whatever modifiers went up first, and the
                // key it was pressed on, also after a regrab.
                Event::KeyRelease(release) => match held.release(release.detail) {
                    Some((id, true)) => Some(Signal::Key(id, ShortcutEvent::Released)),
                    Some((_, false)) => None,
                    None => {
                        hand_on(self.session, release.detail, ShortcutEvent::Released);
                        None
                    }
                },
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
    /// app when one moved or why a key has no grab changed. Errs when the
    /// app no longer listens.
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
            let before = (state.bindings(), state.problems());
            let mut regrabbed = false;
            for held in &mut state.shortcuts {
                let trigger = held.trigger.clone();
                let resolved = resolve(&keymap, &mods, &trigger);
                let new = resolved.as_ref().ok().cloned();
                if new == held.target {
                    // A key without a grab still has one: say why now, as a
                    // key another app took may have left the layout.
                    if new.is_none() {
                        held.problem = resolved.err().map(Unbound::problem);
                    }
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
                    && let Err(problem) = grab_all(connection, self.root, &fresh)
                {
                    // The old keycode types something else now: let it go too.
                    ungrab_all(connection, self.root, &old_combos);
                    held.target = None;
                    held.problem = Some(problem);
                    eprintln!(
                        "typewhisper: the keyboard changed, {} is taken by another app, {} does not get it",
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
                match (&new, &resolved) {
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
                    (None, Err(problem)) => log_unbound(&held.id, &trigger, *problem),
                    (None, Ok(_)) => {}
                }
                held.problem = resolved.err().map(Unbound::problem);
                held.target = new;
            }
            if regrabbed {
                state.publish_bare(self.session, &self.signals);
                let _ = connection.flush();
            }
            let after = (state.bindings(), state.problems());
            // The app reads the problems again on any change.
            (after != before).then_some(after.0)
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

    /// How long a poll waits before it looks again.
    const POLL: Duration = Duration::from_millis(5);

    fn transfer(format: u8, len: usize) -> Transfer {
        Transfer {
            requestor: 1,
            property: 2,
            type_: 3,
            format,
            data: vec![0; len].into(),
            offset: 0,
            until: Instant::now(),
        }
    }

    #[test]
    fn server_times_compare_across_the_wrap() {
        assert!(not_before(10, 10));
        assert!(not_before(11, 10));
        assert!(!not_before(9, 10));
        // Taken just before the wrap, cleared just after it.
        assert!(not_before(5, u32::MAX - 5));
        assert!(!not_before(u32::MAX - 5, 5));
    }

    #[test]
    fn sends_whole_units_in_pieces() {
        for (format, size) in [(8, 10), (16, 10), (32, 10), (32, 3)] {
            let mut sending = transfer(format, 25 * usize::from(format / 8));
            let mut pieces = Vec::new();
            loop {
                let piece = sending.next_chunk(size);
                if piece.is_empty() {
                    break;
                }
                assert_eq!(piece.len() % usize::from(format / 8), 0, "format {format}");
                pieces.push(piece);
            }
            let sent: usize = pieces.iter().map(Range::len).sum();
            assert_eq!(sent, sending.data.len(), "format {format}");
            // The last piece is the short one.
            assert!(
                pieces[..pieces.len() - 1]
                    .iter()
                    .all(|p| p.len() == pieces[0].len())
            );
            assert!(sending.next_chunk(size).is_empty());
        }
        let mut short = transfer(8, 5);
        assert_eq!(short.next_chunk(INCR_CHUNK), 0..5);
        assert!(short.next_chunk(INCR_CHUNK).is_empty());
        let mut empty = transfer(32, 0);
        assert!(empty.next_chunk(INCR_CHUNK).is_empty());
    }

    #[test]
    fn reads_atom_pairs() {
        assert_eq!(atom_pairs(&[1, 2, 3, 4]), [(1, 2), (3, 4)]);
        assert_eq!(atom_pairs(&[1, 2, 3]), [(1, 2)]);
        assert!(atom_pairs(&[]).is_empty());
    }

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
        assert_eq!(parse_trigger("LOGO+d").unwrap().2, "Super+D");
        let (modifiers, sym, shown) = parse_trigger("CTRL+comma").unwrap();
        assert_eq!(
            (modifiers, sym, shown.as_str()),
            (vec![Logical::Ctrl], 0x2c, "Ctrl+,")
        );
        assert_eq!(
            parse_trigger("CTRL+,").unwrap().1,
            0x2c,
            "as written before"
        );
        assert_eq!(parse_trigger("LOGO+ssharp").unwrap().2, "Super+ß");
        assert_eq!(parse_trigger("XF86AudioPlay").unwrap().1, 0x1008ff14);
        assert_eq!(parse_trigger("CTRL+ALT+KP_1").unwrap().1, 0xffb1);
        assert_eq!(parse_trigger("CTRL+Page_Up").unwrap().2, "Ctrl+Page Up");
        assert_eq!(parse_trigger("NUM+CTRL+d").unwrap().0, [Logical::Ctrl]);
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
        assert_eq!(Unbound::NoKey.problem(), KeyProblem::NotInLayout);
        assert_eq!(
            resolve(&keymap, &usual, "CTRL+Nonsense"),
            Err(Unbound::Unreadable)
        );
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

    const IDLE: Duration = Duration::from_millis(500);
    const TOTAL: Duration = Duration::from_secs(2);

    /// The clipboard as it is when a test starts, which [`put_back`] restores.
    fn before() -> Snapshot {
        read_clipboard(64 << 20, IDLE, Duration::from_secs(5)).expect("a readable clipboard")
    }

    /// Puts the clipboard of before a test back.
    fn put_back(before: Snapshot) {
        let server = server().unwrap();
        if before.is_empty() {
            let time = server.now().unwrap();
            lock(&server.offer).since = 0;
            server
                .connection
                .set_selection_owner(NONE, server.atoms.clipboard, time)
                .unwrap();
            server.connection.flush().unwrap();
        } else {
            server.take(before, None, false).unwrap();
            let _ = hand_off(Duration::from_secs(5));
        }
    }

    /// Pseudo-random bytes, which no compression in between could shrink.
    fn noise(len: usize) -> Arc<[u8]> {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state.to_le_bytes()[0]
            })
            .collect()
    }

    /// Text and an image of `size` bytes on offer, as the app's server.
    fn offer_image(size: usize) -> (Arc<Server>, Arc<[u8]>) {
        let server = server().unwrap();
        let png = intern(&server.connection, PNG_NAME).unwrap();
        let image = noise(size);
        let mut items = text_items(&server, "a picture", false);
        items.push(Item {
            target: png,
            type_: png,
            format: 8,
            data: Arc::clone(&image),
        });
        server.take(items, None, false).unwrap();
        (server, image)
    }

    const PNG_NAME: &str = crate::insert::PNG;

    /// Against the X server of the session: `cargo test -p tw-platform --lib
    /// x11 -- --include-ignored --test-threads=1`.
    #[test]
    #[ignore = "needs an X11 display"]
    fn offers_reads_back_and_restores_the_clipboard() {
        let before = before();
        let generation = offer("Grüße 🎙", Stay::Kept).unwrap();
        // Through the X server, not the shortcut for the app's own offer.
        let mine = read_clipboard(1 << 20, IDLE, TOTAL).unwrap();
        assert_eq!(snapshot(1 << 20, IDLE, TOTAL).as_ref(), Some(&mine));
        let utf8 = intern(&connect().unwrap().0, "UTF8_STRING").unwrap();
        let text = mine.iter().find(|item| item.target == utf8).unwrap();
        assert_eq!(&*text.data, "Grüße 🎙".as_bytes());
        // No STRING: the text is not Latin-1.
        assert!(
            !mine
                .iter()
                .any(|item| item.target == u32::from(AtomEnum::STRING))
        );
        assert!(
            !mine
                .iter()
                .any(|item| item.target == server().unwrap().atoms.password_hint)
        );
        assert!(still_offered(generation));
        restore(before.clone(), generation).unwrap();
        let after = read_clipboard(64 << 20, IDLE, Duration::from_secs(5)).unwrap();
        let data = |items: &Snapshot| {
            let mut data: Vec<_> = items.iter().map(|i| (i.target, i.data.clone())).collect();
            data.sort();
            data
        };
        assert_eq!(data(&after), data(&before));
        put_back(before);
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn marks_a_dictation_sensitive() {
        let before = before();
        offer("x", Stay::Transient).unwrap();
        let read = read_clipboard(1 << 20, IDLE, TOTAL).unwrap();
        let (connection, _) = connect().unwrap();
        let [hint] = intern_all(&connection, [PASSWORD_HINT]).unwrap();
        let item = read.iter().find(|item| item.target == hint).unwrap();
        assert_eq!((item.type_, &*item.data), (hint, &b"secret"[..]));
        // Quitting during the paste does not hand the dictation on.
        assert_eq!(hand_off(Duration::from_secs(5)), HandOff::Transient);
        offer("x", Stay::Marked).unwrap();
        let read = read_clipboard(1 << 20, IDLE, TOTAL).unwrap();
        assert!(read.iter().any(|item| item.target == hint));
        put_back(before);
    }

    /// A clipboard manager on the selection `name`, as csd-clipboard works:
    /// on SAVE_TARGETS it fetches the listed targets through MULTIPLE and
    /// only then answers. It does not take the clipboard. Returns what it got.
    fn fake_manager(name: &'static str) -> std::thread::JoinHandle<Vec<(Atom, Vec<u8>)>> {
        let (ready, started) = std::sync::mpsc::channel();
        let manager = std::thread::spawn(move || {
            let (connection, root) = connect().unwrap();
            let atoms = Atoms::intern(&connection).unwrap();
            let window = hidden_window(&connection, root).unwrap();
            let [selection, pairs] =
                intern_all(&connection, [name, "TYPEWHISPER_TEST_PAIRS"]).unwrap();
            connection
                .set_selection_owner(window, selection, CURRENT_TIME)
                .unwrap();
            connection.flush().unwrap();
            ready.send(()).unwrap();
            let until = Instant::now() + Duration::from_secs(10);
            let request = loop {
                match next_event(&connection, until).unwrap() {
                    Some(Event::SelectionRequest(request))
                        if request.target == atoms.save_targets =>
                    {
                        break request;
                    }
                    Some(_) => {}
                    None => panic!("no SAVE_TARGETS"),
                }
            };
            let listed = connection
                .get_property(
                    true,
                    request.requestor,
                    request.property,
                    AtomEnum::ATOM,
                    0,
                    1024,
                )
                .unwrap()
                .reply()
                .unwrap();
            let targets: Vec<Atom> = listed.value32().unwrap().collect();
            let asked: Vec<Atom> = targets.iter().flat_map(|&t| [t, t]).collect();
            connection
                .change_property32(PropMode::REPLACE, window, pairs, atoms.atom_pair, &asked)
                .unwrap();
            connection
                .convert_selection(window, atoms.clipboard, atoms.multiple, pairs, request.time)
                .unwrap();
            connection.flush().unwrap();
            loop {
                match next_event(&connection, until).unwrap() {
                    Some(Event::SelectionNotify(notify)) if notify.target == atoms.multiple => {
                        assert_eq!(notify.property, pairs);
                        break;
                    }
                    Some(_) => {}
                    None => panic!("no answer to MULTIPLE"),
                }
            }
            let answered = connection
                .get_property(true, window, pairs, atoms.atom_pair, 0, 1024)
                .unwrap()
                .reply()
                .unwrap();
            let answered: Vec<u32> = answered.value32().unwrap().collect();
            let mut got = Vec::new();
            for (target, property) in atom_pairs(&answered) {
                assert_ne!(property, NONE);
                let read = read_reply(
                    &connection,
                    window,
                    property,
                    &atoms,
                    64 << 20,
                    Duration::from_secs(1),
                    until,
                );
                let Read::Data { data, .. } = read else {
                    panic!("{target} not read: {read:?}");
                };
                got.push((target, data));
            }
            let notify = SelectionNotifyEvent {
                response_type: xproto::SELECTION_NOTIFY_EVENT,
                sequence: 0,
                time: request.time,
                requestor: request.requestor,
                selection: request.selection,
                target: request.target,
                property: request.property,
            };
            // Checked, a round trip: the thread drops the connection next,
            // and closing a socket with events still unread resets it, which
            // can lose the answer before the server handled it.
            connection
                .send_event(false, request.requestor, EventMask::NO_EVENT, notify)
                .unwrap()
                .check()
                .unwrap();
            got
        });
        started.recv().unwrap();
        manager
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn hands_off_to_a_clipboard_manager() {
        let before = before();
        let (server, image) = offer_image(3 << 20);
        let manager = fake_manager("TYPEWHISPER_TEST_MANAGER");
        assert_eq!(
            hand_off_to("TYPEWHISPER_TEST_MANAGER", Duration::from_secs(5)),
            HandOff::Saved
        );
        let got = manager.join().unwrap();
        let png = intern(&server.connection, PNG_NAME).unwrap();
        let offered = lock(&server.offer).items.clone();
        assert_eq!(got.len(), offered.len());
        for item in &offered {
            let (_, data) = got.iter().find(|(t, _)| *t == item.target).unwrap();
            assert_eq!(&data[..], &*item.data);
        }
        assert!(got.iter().any(|(t, data)| *t == png && data[..] == *image));
        assert_eq!(
            hand_off_to("TYPEWHISPER_TEST_NO_MANAGER", Duration::from_secs(1)),
            HandOff::NoManager
        );
        put_back(before);
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn hands_off_to_the_session_clipboard_manager() {
        let (connection, _) = connect().unwrap();
        let [manager] = intern_all(&connection, ["CLIPBOARD_MANAGER"]).unwrap();
        let owner = connection
            .get_selection_owner(manager)
            .unwrap()
            .reply()
            .unwrap();
        if owner.owner == NONE {
            eprintln!("skipped: no clipboard manager runs in this session");
            return;
        }
        let before = before();
        let (server, image) = offer_image(3 << 20);
        assert_eq!(hand_off(Duration::from_secs(5)), HandOff::Saved);
        let deadline = Instant::now() + Duration::from_secs(2);
        let clipboard_owner = || {
            connection
                .get_selection_owner(server.atoms.clipboard)
                .unwrap()
                .reply()
                .unwrap()
                .owner
        };
        while clipboard_owner() == server.window && Instant::now() < deadline {
            std::thread::sleep(POLL);
        }
        assert_ne!(clipboard_owner(), server.window, "the manager took over");
        assert_eq!(hand_off(Duration::from_secs(1)), HandOff::NotOwner);
        let read = read_clipboard(64 << 20, IDLE, Duration::from_secs(5)).unwrap();
        let png = intern(&connection, PNG_NAME).unwrap();
        let item = read.iter().find(|item| item.target == png).unwrap();
        assert_eq!(item.data, image);
        put_back(before);
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn serves_and_reads_large_content_with_incr() {
        let before = before();
        let (server, image) = offer_image(5 << 20);
        assert!(image.len() > incr_threshold(&server.connection));
        let started = Instant::now();
        let read = read_clipboard(64 << 20, IDLE, Duration::from_secs(10)).unwrap();
        eprintln!("5 MiB read in {:?}", started.elapsed());
        let png = intern(&server.connection, PNG_NAME).unwrap();
        let item = read.iter().find(|item| item.target == png).unwrap();
        assert_eq!(item.data, image);
        assert_eq!(read, lock(&server.offer).items, "every type, in order");
        // Over the limit, the image is left out and the text stays.
        let small = read_clipboard(1 << 20, IDLE, TOTAL).unwrap();
        assert!(!small.iter().any(|item| item.target == png));
        assert!(
            small
                .iter()
                .any(|item| item.target == server.atoms.utf8_string)
        );
        put_back(before);
    }

    #[test]
    fn content_needs_a_type_and_a_format() {
        assert!(is_content(31, 8));
        assert!(is_content(4, 32));
        assert!(!is_content(NONE, 0), "a property never written");
        assert!(!is_content(31, 0));
        assert!(!is_content(31, 24));
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn an_unwritten_answer_is_no_content() {
        let (connection, root) = connect().unwrap();
        let atoms = Atoms::intern(&connection).unwrap();
        let window = hidden_window(&connection, root).unwrap();
        let [property] = intern_all(&connection, ["TYPEWHISPER_TEST_UNWRITTEN"]).unwrap();
        let until = Instant::now() + TOTAL;
        let read = || read_reply(&connection, window, property, &atoms, 1 << 20, IDLE, until);
        connection.delete_property(window, property).unwrap();
        assert!(matches!(read(), Read::Refused), "never written");
        // Empty text is content.
        connection
            .change_property8(PropMode::REPLACE, window, property, atoms.utf8_string, b"")
            .unwrap();
        let Read::Data {
            type_,
            format,
            data,
        } = read()
        else {
            panic!("empty text not read");
        };
        assert_eq!((type_, format, data.len()), (atoms.utf8_string, 8, 0));
        // An INCR transfer whose piece is gone again: the NEW_VALUE of the
        // INCR property itself is still queued when its piece is fetched.
        connection
            .change_property32(PropMode::REPLACE, window, property, atoms.incr, &[16])
            .unwrap();
        connection.flush().unwrap();
        assert!(matches!(read(), Read::Failed));
        connection.destroy_window(window).unwrap();
        connection.flush().unwrap();
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn an_unwritten_png_leaves_the_other_image() {
        let before = before();
        let (ready, started) = std::sync::mpsc::channel();
        let owner = std::thread::spawn(move || {
            let (connection, root) = connect().unwrap();
            let atoms = Atoms::intern(&connection).unwrap();
            let window = hidden_window(&connection, root).unwrap();
            let [png, bmp] = intern_all(&connection, [PNG_NAME, "image/bmp"]).unwrap();
            connection
                .set_selection_owner(window, atoms.clipboard, CURRENT_TIME)
                .unwrap();
            connection.flush().unwrap();
            ready.send(()).unwrap();
            let until = Instant::now() + Duration::from_secs(10);
            loop {
                let request = match next_event(&connection, until).unwrap() {
                    Some(Event::SelectionRequest(request)) => request,
                    Some(Event::SelectionClear(_)) | None => break,
                    Some(_) => continue,
                };
                let target = request.target;
                if target == atoms.targets {
                    connection
                        .change_property32(
                            PropMode::REPLACE,
                            request.requestor,
                            request.property,
                            AtomEnum::ATOM,
                            &[atoms.targets, png, bmp],
                        )
                        .unwrap();
                } else if target == bmp {
                    connection
                        .change_property8(
                            PropMode::REPLACE,
                            request.requestor,
                            request.property,
                            bmp,
                            b"BM picture",
                        )
                        .unwrap();
                }
                // image/png: the property is named but never written.
                let notify = SelectionNotifyEvent {
                    response_type: xproto::SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: request.time,
                    requestor: request.requestor,
                    selection: request.selection,
                    target,
                    property: request.property,
                };
                connection
                    .send_event(false, request.requestor, EventMask::NO_EVENT, notify)
                    .unwrap();
                connection.flush().unwrap();
            }
        });
        started.recv().unwrap();
        let read = read_clipboard(1 << 20, IDLE, TOTAL).unwrap();
        let (connection, _) = connect().unwrap();
        let [bmp] = intern_all(&connection, ["image/bmp"]).unwrap();
        assert_eq!(read.len(), 1, "only the BMP: {read:?}");
        assert_eq!((read[0].target, &*read[0].data), (bmp, &b"BM picture"[..]));
        put_back(before);
        owner.join().unwrap();
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn answers_multiple_with_incr() {
        let before = before();
        let (server, image) = offer_image(1 << 20);
        let (connection, root) = connect().unwrap();
        let atoms = Atoms::intern(&connection).unwrap();
        let window = hidden_window(&connection, root).unwrap();
        let [png, bogus, pairs, p1, p2, p3] = intern_all(
            &connection,
            [
                PNG_NAME,
                "TYPEWHISPER_TEST_BOGUS",
                "TYPEWHISPER_TEST_PAIRS",
                "TYPEWHISPER_TEST_P1",
                "TYPEWHISPER_TEST_P2",
                "TYPEWHISPER_TEST_P3",
            ],
        )
        .unwrap();
        connection
            .change_property32(
                PropMode::REPLACE,
                window,
                pairs,
                atoms.atom_pair,
                &[atoms.utf8_string, p1, png, p2, bogus, p3],
            )
            .unwrap();
        connection
            .convert_selection(window, atoms.clipboard, atoms.multiple, pairs, CURRENT_TIME)
            .unwrap();
        connection.flush().unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        let notify = loop {
            match next_event(&connection, until).unwrap() {
                Some(Event::SelectionNotify(notify)) if notify.requestor == window => break notify,
                Some(_) => {}
                None => panic!("no answer to MULTIPLE"),
            }
        };
        assert_eq!(notify.property, pairs);
        let answered = connection
            .get_property(true, window, pairs, atoms.atom_pair, 0, 64)
            .unwrap()
            .reply()
            .unwrap();
        let answered: Vec<u32> = answered.value32().unwrap().collect();
        assert_eq!(answered, [atoms.utf8_string, p1, png, p2, bogus, NONE]);
        let incr = connection
            .get_property(false, window, p2, AtomEnum::ANY, 0, 1)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(incr.type_, atoms.incr, "the image comes in pieces");
        let read =
            |property| read_reply(&connection, window, property, &atoms, 64 << 20, IDLE, until);
        let Read::Data { data, .. } = read(p1) else {
            panic!("no text");
        };
        assert_eq!(data, b"a picture");
        let Read::Data { type_, data, .. } = read(p2) else {
            panic!("no image");
        };
        assert_eq!((type_, &*data), (png, &*image));
        drop(server);
        put_back(before);
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn hears_a_grabbed_key_go_down_and_up() {
        let shortcut = NewBinding {
            id: "test".into(),
            description: "test".into(),
            triggers: vec!["CTRL+SHIFT+Pause".into()],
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
        let binding = |id: &str, trigger: &str| NewBinding {
            id: id.into(),
            description: id.into(),
            triggers: vec![trigger.into()],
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

    #[test]
    fn a_held_key_goes_up_once_for_its_hotkey() {
        let mut held = HeldKeys::default();
        assert!(held.press(70, "hold"));
        assert!(held.is_held(70));
        assert!(!held.press(70, "toggle"));
        assert_eq!(held.release(70), Some(("hold".into(), true)));
        assert_eq!(held.release(70), None);
        assert!(held.press(70, "toggle"));
    }

    #[test]
    fn a_hotkey_with_two_keys_is_down_while_either_is() {
        let mut held = HeldKeys::default();
        assert!(held.press(75, "hold"));
        assert!(!held.press(33, "hold"));
        assert_eq!(held.release(75), Some(("hold".into(), false)));
        assert_eq!(held.release(33), Some(("hold".into(), true)));
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn a_held_key_stays_its_hotkey_when_a_modifier_joins() {
        let binding = |id: &str, trigger: &str| NewBinding {
            id: id.into(),
            description: id.into(),
            triggers: vec![trigger.into()],
        };
        let (grabs, _, signals) = Grabs::bind(&[
            binding("hold", "CTRL+Pause"),
            binding("toggle", "CTRL+SHIFT+Pause"),
        ])
        .unwrap();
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
        fake(xproto::KEY_PRESS_EVENT, 0xff13);
        fake(xproto::KEY_PRESS_EVENT, XK_SHIFT_L);
        // What auto-repeat sends: Pause again, now with Shift.
        fake(xproto::KEY_PRESS_EVENT, 0xff13);
        fake(xproto::KEY_RELEASE_EVENT, 0xff13);
        fake(xproto::KEY_RELEASE_EVENT, XK_SHIFT_L);
        // Toggle's own press afterwards still counts.
        fake(xproto::KEY_PRESS_EVENT, XK_SHIFT_L);
        fake(xproto::KEY_PRESS_EVENT, 0xff13);
        fake(xproto::KEY_RELEASE_EVENT, 0xff13);
        fake(xproto::KEY_RELEASE_EVENT, XK_SHIFT_L);
        fake(xproto::KEY_RELEASE_EVENT, XK_CONTROL_L);
        let key = |id: &str, event| Some(Signal::Key(id.into(), event));
        assert_eq!(next_signal(&signals), key("hold", ShortcutEvent::Pressed));
        assert_eq!(next_signal(&signals), key("hold", ShortcutEvent::Released));
        assert_eq!(next_signal(&signals), key("toggle", ShortcutEvent::Pressed));
        assert_eq!(
            next_signal(&signals),
            key("toggle", ShortcutEvent::Released)
        );
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(signals.try_recv().ok(), None);
        grabs.close();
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
        let shortcut = NewBinding {
            id: "moving".into(),
            description: "moving".into(),
            triggers: vec![format!("CTRL+SHIFT+F{number}")],
        };
        let (grabs, bindings, signals) = Grabs::bind(&[shortcut]).unwrap();
        assert_eq!(bindings[0].trigger_description, "");
        assert_eq!(
            grabs.problems(),
            [(
                "moving".into(),
                format!("CTRL+SHIFT+F{number}"),
                KeyProblem::NotInLayout
            )]
        );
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
        assert!(grabs.problems().is_empty());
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

    /// A key that comes into the layout while another client holds it, and
    /// leaves it again: its problem follows both changes, and the app hears
    /// of each, although the key never gets a grab.
    #[test]
    #[ignore = "needs an X11 display"]
    fn reports_why_a_key_without_a_grab_has_none() {
        let (connection, root) = connect().unwrap();
        let keymap = Keymap::read(&connection).unwrap();
        let (number, sym) = (20..=24)
            .map(|n| (n, 0xffbe + n - 1))
            .find(|&(_, sym)| keymap.keycode(sym).is_none())
            .expect("a free keysym among F20 to F24");
        let free = (keymap.first..=connection.setup().max_keycode)
            .rev()
            .find(|&keycode| keymap.keysyms_of(keycode).iter().all(|&s| s == 0))
            .expect("a keycode without keysyms");
        let trigger = format!("CTRL+SHIFT+F{number}");
        // Another app holds Ctrl+Shift on the free keycode.
        let (other, _) = connect().unwrap();
        other
            .grab_key(
                false,
                root,
                ModMask::CONTROL | ModMask::SHIFT,
                free,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )
            .unwrap()
            .check()
            .unwrap();
        let shortcut = NewBinding {
            id: "held".into(),
            description: "held".into(),
            triggers: vec![trigger.clone()],
        };
        let (grabs, _, signals) = Grabs::bind(&[shortcut]).unwrap();
        let problems = |problem| vec![("held".to_owned(), trigger.clone(), problem)];
        assert_eq!(grabs.problems(), problems(KeyProblem::NotInLayout));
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
        let unbound = Some(Signal::Changed(vec![Binding {
            id: "held".into(),
            trigger_description: String::new(),
        }]));
        assert_eq!(next_signal(&signals), unbound);
        assert_eq!(grabs.problems(), problems(KeyProblem::Taken));
        drop(restore);
        assert_eq!(next_signal(&signals), unbound);
        assert_eq!(grabs.problems(), problems(KeyProblem::NotInLayout));
        grabs.close();
        drop(other);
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
            triggers: vec!["CTRL+SHIFT+Pause".into()],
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

    /// Holds `combos` on a connection of its own until dropped, as another
    /// app would.
    struct Holder {
        connection: RustConnection,
        root: Window,
        combos: Vec<(u8, u16)>,
    }

    impl Holder {
        fn new(trigger: &str) -> Self {
            let (connection, root) = connect().unwrap();
            let (keymap, mods) = read_keyboard(&connection).unwrap();
            let combos = resolve(&keymap, &mods, trigger).unwrap().combos();
            grab_all(&connection, root, &combos).expect("the test key is free");
            Self {
                connection,
                root,
                combos,
            }
        }
    }

    impl Drop for Holder {
        fn drop(&mut self) {
            ungrab_all(&self.connection, self.root, &self.combos);
            let _ = self
                .connection
                .get_input_focus()
                .map(|cookie| cookie.reply());
        }
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn probe_reports_a_key_another_client_holds() {
        assert_eq!(probe("CTRL+SHIFT+Pause"), Ok(()));
        let holder = Holder::new("CTRL+SHIFT+Pause");
        assert_eq!(probe("CTRL+SHIFT+Pause"), Err(KeyProblem::Taken));
        assert_eq!(probe("CTRL+SHIFT+Scroll_Lock"), Ok(()));
        drop(holder);
        assert_eq!(probe("CTRL+SHIFT+Pause"), Ok(()));
        assert_eq!(probe("CTRL+Nonsense"), Err(KeyProblem::Unknown));
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn bind_reports_a_taken_key_and_keeps_the_others() {
        let holder = Holder::new("CTRL+SHIFT+Pause");
        let shortcut = NewBinding {
            id: "x".into(),
            description: "x".into(),
            triggers: vec![
                "CTRL+SHIFT+Pause".into(),
                "CTRL+SHIFT+Scroll_Lock".into(),
                "CTRL+Nonsense".into(),
            ],
        };
        let (grabs, bindings, _signals) = Grabs::bind(&[shortcut]).unwrap();
        assert_eq!(bindings[0].trigger_description, "Ctrl+Shift+Scroll Lock");
        assert_eq!(
            grabs.problems(),
            [
                ("x".into(), "CTRL+SHIFT+Pause".into(), KeyProblem::Taken),
                ("x".into(), "CTRL+Nonsense".into(), KeyProblem::Unknown),
            ]
        );
        grabs.close();
        drop(holder);
    }

    #[test]
    #[ignore = "needs an X11 display"]
    fn binds_several_keys_for_one_action() {
        let shortcuts = [
            NewBinding {
                id: "both".into(),
                description: "both".into(),
                triggers: vec!["CTRL+SHIFT+Pause".into(), "CTRL+SHIFT+Scroll_Lock".into()],
            },
            NewBinding {
                id: "none".into(),
                description: "none".into(),
                triggers: Vec::new(),
            },
        ];
        let (grabs, bindings, signals) = Grabs::bind(&shortcuts).unwrap();
        assert_eq!(
            bindings,
            [
                Binding {
                    id: "both".into(),
                    trigger_description: "Ctrl+Shift+Pause, Ctrl+Shift+Scroll Lock".into(),
                },
                Binding {
                    id: "none".into(),
                    trigger_description: String::new(),
                },
            ]
        );
        assert_eq!(
            crate::shortcuts::trigger_keys(&bindings[0].trigger_description),
            ["Ctrl+Shift+Pause", "Ctrl+Shift+Scroll Lock"]
        );
        assert!(grabs.problems().is_empty());
        let (connection, root) = connect().unwrap();
        let keymap = Keymap::read(&connection).unwrap();
        let key = |event| Some(Signal::Key("both".into(), event));
        for last in [0xff13, XK_SCROLL_LOCK] {
            let keys = [XK_CONTROL_L, XK_SHIFT_L, last].map(|sym| keymap.keycode(sym).unwrap());
            for keycode in keys {
                fake_key(&connection, root, xproto::KEY_PRESS_EVENT, keycode);
            }
            for keycode in keys.into_iter().rev() {
                fake_key(&connection, root, xproto::KEY_RELEASE_EVENT, keycode);
            }
            assert_eq!(next_signal(&signals), key(ShortcutEvent::Pressed));
            assert_eq!(next_signal(&signals), key(ShortcutEvent::Released));
        }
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
