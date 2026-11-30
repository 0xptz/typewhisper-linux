//! Inserting text into the focused app through the RemoteDesktop and Clipboard portals.
//!
//! The text goes on the clipboard through the Clipboard portal, then the portal's
//! virtual keyboard presses Ctrl+V, or Ctrl+Shift+V in a terminal, which passes
//! Ctrl+V on to the program running in it. Typing characters one by one is no option:
//! keysyms that the active layout lacks (umlauts on a US layout, emoji, CJK) are
//! dropped by the compositor.
//!
//! A session is opened per insertion and closed right after, because GNOME shows
//! a remote-control indicator while one is open. The restore token from the first
//! approval lets later sessions start without a dialog. Each token works once,
//! so only one session runs at a time: insertions, copies and the approval wait
//! for each other, see [`TextInserter`].
//!
//! To preserve the clipboard, the session reads what the clipboard holds before
//! the paste and offers it again afterwards. The desktop fetches it once, as it
//! does with every new selection, and keeps it after the session closes.
//! Every path reads the types in [`read_order`] and, once the `image/png` is
//! read, leaves out the images a toolkit encodes from it ([`skips`]). A type
//! that cannot be read in full is left out as a whole, never cut short.
//! Writing a type starts only while it still has the full [`WRITE_TIMEOUT`]
//! before the restore gives up; a later request is declined without data.
//! Only a reader slower than that can be left with part of a type, as the
//! desktop hands the pipe to the reader as soon as the write begins.
//! The previous content comes back even when the paste keys failed, and a
//! restore that fails is only logged: the text was pasted all the same.
//!
//! Where the compositor offers Wayland data-control (KDE Plasma, wlroots), the
//! clipboard goes through that instead, see [`crate::data_control`], and the
//! portal session only presses the keys.
//!
//! [`TextInserter::insert_checked`] asks the caller once more right before the
//! paste keys go down, after the desktop's approval and with the text on the
//! clipboard, so that a paste locked to a field can still be called off.
//!
//! [`TextInserter::copy`] only puts text on the clipboard, the same way. A menu
//! in the panel or the tray leaves the app without a focused window, and
//! Wayland lets only the app in front set the clipboard on its own.
//!
//! The paste keys go as keysyms, so the desktop finds V in the active layout,
//! or as keycodes where keysyms lose the modifiers, see [`KeyInput`].
//!
//! X11 sessions have no RemoteDesktop portal and need none: there the app owns
//! the clipboard and presses the keys through XTEST itself, see [`crate::x11`].

use std::path::PathBuf;
use std::time::Duration;

use ashpd::desktop::clipboard::{
    Clipboard, RequestClipboardOptions, SelectionOwnerChanged, SetSelectionOptions,
};
use ashpd::desktop::remote_desktop::{
    DeviceType, KeyState, NotifyKeyboardKeycodeOptions, NotifyKeyboardKeysymOptions, RemoteDesktop,
    SelectDevicesOptions, StartOptions,
};
use ashpd::desktop::{CreateSessionOptions, PersistMode, Session};
use ashpd::zbus;
use async_io::Timer;

use crate::i18n::{n_, tr, tr_with};
use futures_util::{AsyncReadExt, AsyncWriteExt, FutureExt, Stream, StreamExt, future, pin_mut};

const KEYSYM_CONTROL_L: i32 = 0xffe3;
const KEYSYM_SHIFT_L: i32 = 0xffe1;
const KEYSYM_V: i32 = 0x76;
const MIME_TYPES: &[&str] = &[
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "TEXT",
    "STRING",
];
/// Gap between key events. Without it, GNOME pasted nothing in tests.
const KEY_GAP: Duration = Duration::from_millis(50);
/// Time the target app gets to fetch the clipboard after Ctrl+V.
const PASTE_GRACE: Duration = Duration::from_millis(400);
/// The portal reports the current clipboard owner right after the session starts.
const OWNER_WAIT: Duration = Duration::from_millis(300);
/// Longest wait for one clipboard type to be read.
const READ_TIMEOUT: Duration = Duration::from_millis(500);
/// Clipboard content larger than this in total is not preserved.
const SNAPSHOT_LIMIT: u64 = 32 * 1024 * 1024;
/// How long a late owner report may take once a read showed the clipboard has content.
const LATE_REPORT_WAIT: Duration = Duration::from_secs(1);
/// Longest wait for the desktop to fetch the restored content.
const RESTORE_WAIT: Duration = Duration::from_millis(500);
/// The restore is done when no further type was fetched for this long.
const RESTORE_QUIET: Duration = Duration::from_millis(150);
/// Longest wait for the desktop to fetch copied text.
const COPY_WAIT: Duration = Duration::from_secs(1);
/// Longest time one clipboard type may take to be written to the desktop,
/// once it asked for it, as the X11 path gives a requestor. A reader that
/// takes longer is taken to hang, so a restore cannot keep the paste waiting.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// The clipboard content before a paste, one entry per MIME type.
type Snapshot = Vec<(String, Vec<u8>)>;

/// The type a snapshot keeps of a copied image.
pub(crate) const PNG: &str = "image/png";

/// Image types a toolkit encodes on request from the picture it also offers
/// as `image/png`: GTK 3 offers every format gdk-pixbuf can write, GTK 4 and
/// Qt a few more. Reading them costs time and the snapshot's budget and adds
/// nothing the PNG lacks.
const REENCODED_IMAGES: &[&str] = &[
    "image/jpeg",
    "image/bmp",
    "image/x-bmp",
    "image/x-MS-bmp",
    "image/x-icon",
    "image/x-ico",
    "image/x-win-bitmap",
    "image/vnd.microsoft.icon",
    "application/ico",
    "image/ico",
    "image/icon",
    "text/ico",
    "image/tiff",
    "image/webp",
    "audio/x-riff",
    "image/x-portable-bitmap",
    "image/x-portable-graymap",
    "image/x-portable-pixmap",
    "image/x-portable-anymap",
    "image/x-xbitmap",
    "image/x-xpixmap",
    "image/x-tga",
    "image/x-icns",
];

/// Whether `name` is one of the image types encoded from a PNG on request.
pub(crate) fn is_reencoded_image(name: &str) -> bool {
    REENCODED_IMAGES
        .iter()
        .any(|t| t.eq_ignore_ascii_case(name))
}

/// Text, links and copied files.
fn is_text(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("text/")
        || lower.starts_with("x-special/")
        || matches!(
            lower.as_str(),
            "utf8_string" | "string" | "text" | "compound_text"
        )
}

/// The order in which a snapshot reads the clipboard types `names`, as
/// indices: text, links and copied files first, then `image/png`, then the
/// rest as offered. What matters most is read before time or budget runs out.
pub(crate) fn read_order(names: &[&str]) -> Vec<usize> {
    let rank = |name: &str| {
        if is_reencoded_image(name) {
            2
        } else if is_text(name) {
            0
        } else if name.eq_ignore_ascii_case(PNG) {
            1
        } else {
            2
        }
    };
    let mut order: Vec<usize> = (0..names.len()).collect();
    order.sort_by_key(|&index| rank(names[index]));
    order
}

/// Whether a snapshot that reads in [`read_order`] leaves out the type
/// `name`: an image encoded on request from an `image/png` already read.
/// Before the PNG is read, or when it could not be, those encodings are the
/// image, so they are read in its place.
pub(crate) fn skips(name: &str, png_read: bool) -> bool {
    png_read && is_reencoded_image(name)
}

/// Why one clipboard type was not read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    /// The owner or the desktop reported an error.
    Failed,
    /// More than the snapshot had left.
    TooLarge,
    /// Not finished in time.
    Unfinished,
}

/// The keys that paste in the focused app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PasteKeys {
    #[default]
    ControlV,
    /// Terminals paste with these.
    ControlShiftV,
}

/// How the portal's virtual keyboard presses the paste keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyInput {
    /// Keysyms: the desktop finds the keys in the active layout.
    #[default]
    Keysyms,
    /// Evdev keycodes of the keys that type Control, Shift and v in the
    /// keymap, which options such as swapping Ctrl and Caps Lock change.
    /// KWin 6.6.0 to 6.6.5 needs them: a keysym clears the modifiers held
    /// at that moment, so Ctrl+V as keysyms arrives as "v" alone.
    Keycodes { control: i32, shift: i32, v: i32 },
}

/// Whether [`TextInserter::insert_checked`] pressed the paste keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paste {
    Sent,
    /// The check right before the keys failed, so none were pressed.
    Withheld,
}

/// A key on the virtual keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Keysym(i32),
    Keycode(i32),
}

#[derive(Debug)]
pub enum InsertError {
    /// The clipboard could not be set through data-control.
    Clipboard(String),
    /// The user denied the request or left keyboard or clipboard access switched off.
    NotAllowed(&'static str),
    /// No clipboard request was answered, so the text cannot have arrived.
    NotDelivered,
    /// The desktop did not fetch copied text.
    NotCopied,
    Portal(ashpd::Error),
    /// The X server did not let the app paste.
    X11(String),
}

impl std::fmt::Display for InsertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InsertError::NotAllowed(what) => f.write_str(&tr(what)),
            InsertError::Clipboard(error) => f.write_str(&tr_with(
                "The clipboard could not be set: {error}",
                &[("error", error)],
            )),
            InsertError::NotDelivered => f.write_str(&tr(
                "The text did not reach the clipboard, so nothing was pasted.",
            )),
            InsertError::NotCopied => f.write_str(&tr("The text did not reach the clipboard.")),
            InsertError::Portal(error) => f.write_str(&tr_with(
                "The desktop refused the insertion: {error}",
                &[("error", &error.to_string())],
            )),
            InsertError::X11(error) => f.write_str(&tr_with(
                "The desktop refused the insertion: {error}",
                &[("error", error)],
            )),
        }
    }
}

impl From<ashpd::Error> for InsertError {
    fn from(error: ashpd::Error) -> Self {
        InsertError::Portal(error)
    }
}

/// Inserts and copies text, one at a time: every call waits until the one
/// before it has finished, its clipboard restore included.
///
/// Through the portal this keeps two sessions from running at once. Each
/// start uses up the restore token and writes a new one, so a second session
/// would show the desktop's dialog again, or delete the token when it is
/// dismissed. The clipboard signals cannot be told apart by session either,
/// so each session would answer the other's transfers. On every path it
/// keeps a copy from landing in the middle of a paste, where the paste's
/// restore would overwrite it. None of the calls calls another while it
/// holds the turn.
pub struct TextInserter {
    connection: zbus::Connection,
    token_file: PathBuf,
    turn: futures_util::lock::Mutex<()>,
}

impl TextInserter {
    pub fn new(connection: zbus::Connection, token_file: PathBuf) -> Self {
        Self {
            connection,
            token_file,
            turn: futures_util::lock::Mutex::new(()),
        }
    }

    /// True once the user has approved remote control and the desktop gave a
    /// restore token. X11 asks for no approval.
    pub fn is_approved(&self) -> bool {
        crate::x11::is_session() || self.token_file.exists()
    }

    /// Asks for approval (dialog on first use) without inserting anything.
    pub async fn approve(&self) -> Result<(), InsertError> {
        if crate::x11::is_session() {
            return Ok(());
        }
        let _turn = self.turn.lock().await;
        let (_, _, session) = self.open().await?;
        let _ = session.close().await;
        Ok(())
    }

    /// Pastes `text` into the focused app with `keys`, pressed as `input`
    /// says. With `preserve_clipboard`, the clipboard holds its previous
    /// content again afterwards.
    pub async fn insert(
        &self,
        text: &str,
        preserve_clipboard: bool,
        keys: PasteKeys,
        input: KeyInput,
    ) -> Result<(), InsertError> {
        self.insert_checked(text, preserve_clipboard, keys, input, async || true)
            .await
            .map(drop)
    }

    /// Pastes like [`Self::insert`], but asks `still_wanted` right before the
    /// keys go down: after the desktop's approval, which may wait for the
    /// user, and with the text on the clipboard. When it answers false, no
    /// key is pressed, and the clipboard ends as after a paste: with
    /// `preserve_clipboard` its previous content returns, otherwise the text
    /// stays.
    pub async fn insert_checked(
        &self,
        text: &str,
        preserve_clipboard: bool,
        keys: PasteKeys,
        input: KeyInput,
        still_wanted: impl AsyncFnOnce() -> bool,
    ) -> Result<Paste, InsertError> {
        // Taken before the owner reports are subscribed, so that they do not
        // collect the previous session's.
        let _turn = self.turn.lock().await;
        if crate::x11::is_session() {
            return insert_x11(text, preserve_clipboard, keys, still_wanted).await;
        }
        let keys = key_events(keys, input);
        if crate::data_control::available().await {
            return self
                .insert_with_data_control(text, preserve_clipboard, &keys, still_wanted)
                .await;
        }
        // Subscribed before the session starts, so the first report is not missed.
        let watcher = Clipboard::with_connection(self.connection.clone()).await?;
        let owners = if preserve_clipboard {
            Some(watcher.receive_selection_owner_changed().await?)
        } else {
            None
        };
        let (remote, clipboard, session) = self.open().await?;
        let result = match owners {
            Some(owners) => {
                pin_mut!(owners);
                let saved = snapshot(&clipboard, &session, owners.as_mut()).await;
                paste(
                    &remote,
                    &clipboard,
                    &session,
                    text.as_bytes(),
                    &keys,
                    saved.as_ref(),
                    owners,
                    still_wanted,
                )
                .await
            }
            None => {
                paste(
                    &remote,
                    &clipboard,
                    &session,
                    text.as_bytes(),
                    &keys,
                    None,
                    futures_util::stream::pending(),
                    still_wanted,
                )
                .await
            }
        };
        let _ = session.close().await;
        result
    }

    /// Puts `text` on the clipboard, without pasting it. Through the portal,
    /// the session stays open until the desktop has fetched the text, which it
    /// keeps after the session closes.
    pub async fn copy(&self, text: &str) -> Result<(), InsertError> {
        let _turn = self.turn.lock().await;
        if crate::x11::is_session() {
            let text = text.to_owned();
            // A copy is meant to stay, also in clipboard histories.
            return crate::x11::unblock(move || crate::x11::offer(&text, crate::x11::Stay::Kept))
                .await
                .map(drop)
                .map_err(InsertError::Clipboard);
        }
        if crate::data_control::available().await {
            return crate::data_control::offer_text(text, false)
                .await
                .map(drop)
                .map_err(InsertError::Clipboard);
        }
        let (_remote, clipboard, session) = self.open().await?;
        let result = offer(&clipboard, &session, text.as_bytes()).await;
        let _ = session.close().await;
        result
    }

    /// Sets the clipboard through data-control, presses the paste keys through
    /// the portal and, if asked, puts the previous content back. Without a
    /// served transfer to count, a failed paste cannot be detected here.
    async fn insert_with_data_control(
        &self,
        text: &str,
        preserve_clipboard: bool,
        keys: &[(Key, KeyState)],
        still_wanted: impl AsyncFnOnce() -> bool,
    ) -> Result<Paste, InsertError> {
        use crate::data_control;
        // The portal comes first: if it refuses, the clipboard stays untouched.
        let (remote, _clipboard, session) = self.open().await?;
        // Read after the portal's dialog, so text copied while it was open counts.
        let saved = if preserve_clipboard {
            data_control::snapshot(SNAPSHOT_LIMIT, READ_TIMEOUT * 4).await
        } else {
            None
        };
        // With the setting on, clipboard managers should not keep the dictation,
        // as on macOS.
        let replaced = match data_control::offer_text(text, preserve_clipboard).await {
            Ok(replaced) => replaced,
            Err(error) => {
                let _ = session.close().await;
                return Err(InsertError::Clipboard(error));
            }
        };
        let pressed = async {
            if !still_wanted().await {
                return Ok(Paste::Withheld);
            }
            press(&remote, &session, keys).await?;
            Timer::after(PASTE_GRACE).await;
            Ok::<Paste, InsertError>(Paste::Sent)
        }
        .await;
        let _ = session.close().await;
        // The previous content comes back even when the keys failed. If another
        // app copied something meanwhile, its content stays.
        let mut restored = Ok(());
        if preserve_clipboard && !replaced.load(std::sync::atomic::Ordering::Acquire) {
            match saved {
                Some(saved) if saved.is_empty() => data_control::clear().await,
                Some(saved) => {
                    restored = data_control::offer_snapshot(saved)
                        .await
                        .map(|_| ())
                        .map_err(InsertError::Clipboard);
                }
                // Not readable in full: the dictated text stays.
                None => {}
            }
        }
        outcome(pressed, restored)
    }

    async fn open(
        &self,
    ) -> Result<(RemoteDesktop, Clipboard, Session<RemoteDesktop>), InsertError> {
        let remote = RemoteDesktop::with_connection(self.connection.clone()).await?;
        let clipboard = Clipboard::with_connection(self.connection.clone()).await?;
        let session = remote
            .create_session(CreateSessionOptions::default())
            .await?;
        if let Err(error) = self.start(&remote, &clipboard, &session).await {
            let _ = session.close().await;
            return Err(error);
        }
        Ok((remote, clipboard, session))
    }

    async fn start(
        &self,
        remote: &RemoteDesktop,
        clipboard: &Clipboard,
        session: &Session<RemoteDesktop>,
    ) -> Result<(), InsertError> {
        clipboard
            .request(session, RequestClipboardOptions::default())
            .await?;
        let token = std::fs::read_to_string(&self.token_file).ok();
        let mut options = SelectDevicesOptions::default()
            .set_devices(DeviceType::KEYBOARD)
            .set_persist_mode(PersistMode::ExplicitlyRevoked);
        if let Some(token) = token.as_deref() {
            options = options.set_restore_token(token.trim());
        }
        let selected = async {
            remote.select_devices(session, options).await?.response()?;
            remote
                .start(session, None, StartOptions::default())
                .await?
                .response()
        }
        .await;
        let selected = match selected {
            Ok(selected) => selected,
            // The user turned the dialog down, or the desktop refused the
            // token: it is spent or no longer good, and keeping it would count
            // as approved. A broken connection leaves it alone.
            Err(error @ ashpd::Error::Response(_)) => {
                let _ = std::fs::remove_file(&self.token_file);
                return Err(error.into());
            }
            Err(error) => return Err(error.into()),
        };
        let refusal = if !selected.devices().contains(DeviceType::KEYBOARD) {
            Some(n_(
                "TypeWhisper may not type. Allow remote interaction in the desktop's dialog.",
            ))
        } else if !selected.is_clipboard_enabled() {
            Some(n_(
                "TypeWhisper may not use the clipboard. Allow clipboard access in the desktop's dialog.",
            ))
        } else {
            None
        };
        // Every start returns a new token; the old one is used up. A token for an
        // incomplete grant is dropped, so the next attempt shows the dialog again
        // and the app does not count it as approved.
        match (refusal, selected.restore_token()) {
            (None, Some(token)) => {
                let _ = crate::files::write_private(&self.token_file, token.as_bytes());
            }
            _ => {
                let _ = std::fs::remove_file(&self.token_file);
            }
        }
        match refusal {
            Some(text) => Err(InsertError::NotAllowed(text)),
            None => Ok(()),
        }
    }
}

/// Pastes in an X11 session: owns the clipboard with `text`, presses the keys
/// through XTEST and, if asked, puts the previous content back, unless
/// another app copied something meanwhile.
async fn insert_x11(
    text: &str,
    preserve_clipboard: bool,
    keys: PasteKeys,
    still_wanted: impl AsyncFnOnce() -> bool,
) -> Result<Paste, InsertError> {
    use crate::x11;
    let saved = if preserve_clipboard {
        x11::unblock(|| x11::snapshot(SNAPSHOT_LIMIT, READ_TIMEOUT, READ_TIMEOUT * 4)).await
    } else {
        None
    };
    let restoring = saved.is_some();
    let owned = text.to_owned();
    // With the setting on, clipboard managers should not keep the dictation,
    // as on macOS and on the data-control path. While the previous content is
    // to come back, quitting does not hand the dictation on either.
    let stay = match (preserve_clipboard, saved.is_some()) {
        (false, _) => x11::Stay::Kept,
        (true, false) => x11::Stay::Marked,
        (true, true) => x11::Stay::Transient,
    };
    let offer = x11::unblock(move || x11::offer(&owned, stay))
        .await
        .map_err(InsertError::Clipboard)?;
    let pasted = async {
        if !still_wanted().await {
            return Ok(Paste::Withheld);
        }
        x11::unblock(x11::watch_focus).await;
        // Counted from V on: an app in front that reads the new content as
        // soon as the owner changes, such as one that updates its Paste
        // action, would otherwise pass for the paste and bring the restore
        // forward before the real fetch.
        let served = x11::unblock(move || x11::press_paste(keys))
            .await
            .map_err(InsertError::X11)?;
        // The app in front fetches the text once the keys are in, and the
        // paste ends then, rather than after a fixed grace; see [`X11Fetch`].
        let keys = std::time::Instant::now();
        let mut fetch = X11Fetch::new(served, restoring);
        loop {
            match fetch.step(keys.elapsed(), x11::served(), x11::still_offered(offer)) {
                Wait::Pending => {
                    Timer::after(FETCH_POLL).await;
                }
                Wait::Done => return Ok(Paste::Sent),
                Wait::NotDelivered => return Err(InsertError::NotDelivered),
            }
        }
    }
    .await;
    // The previous content comes back even when the keys failed.
    let restored = match saved {
        Some(saved) => x11::unblock(move || x11::restore(saved, offer))
            .await
            .map_err(InsertError::Clipboard),
        // Not readable in full, or not asked for: the dictated text stays.
        None => Ok(()),
    };
    outcome(pasted, restored)
}

/// How often the X11 paste looks whether the app in front fetched the text.
const FETCH_POLL: Duration = Duration::from_millis(10);

/// What the X11 paste does next, once its keys are in.
#[derive(Debug, PartialEq, Eq)]
enum Wait {
    Pending,
    Done,
    NotDelivered,
}

/// Follows the fetches of the X11 paste's text by the app in front, counted
/// by [`crate::x11::served`], to tell when the paste is over. Without a fetch
/// the text cannot have arrived, unless another owner, such as a clipboard
/// manager, took the clipboard over and served it, which counts only after
/// [`PASTE_GRACE`]; with none either, the paste failed after
/// [`PASTE_GRACE`] and [`COPY_WAIT`].
///
/// The first fetch ends a paste whose clipboard stays as it is. When the
/// previous content comes back, the app in front may still fetch another
/// type of the text, so the paste ends only once [`RESTORE_QUIET`] passed
/// without one, as the portal path and macOS wait after a verified paste.
/// Further fetches put that off up to [`PASTE_GRACE`] after the keys, but
/// the first always gets its quiet time.
struct X11Fetch {
    restoring: bool,
    count: u64,
    first: Option<Duration>,
    last: Duration,
}

impl X11Fetch {
    /// `before` is the count right before V went down; `restoring` when the
    /// previous content comes back after the paste.
    fn new(before: u64, restoring: bool) -> Self {
        X11Fetch {
            restoring,
            count: before,
            first: None,
            last: Duration::ZERO,
        }
    }

    /// Takes the count `served` and whether the text is `offered` still,
    /// `elapsed` after the keys.
    fn step(&mut self, elapsed: Duration, served: u64, offered: bool) -> Wait {
        if served != self.count {
            self.count = served;
            self.first.get_or_insert(elapsed);
            self.last = elapsed;
        }
        match self.first {
            Some(_) if !self.restoring => Wait::Done,
            Some(first) => {
                let quiet = self.last + RESTORE_QUIET;
                let latest = PASTE_GRACE.max(first + RESTORE_QUIET);
                if elapsed >= quiet.min(latest) {
                    Wait::Done
                } else {
                    Wait::Pending
                }
            }
            None if !offered && elapsed >= PASTE_GRACE => Wait::Done,
            None if elapsed >= PASTE_GRACE + COPY_WAIT => Wait::NotDelivered,
            None => Wait::Pending,
        }
    }
}

/// The result of a paste and its clipboard restore: the paste decides. A
/// failed restore is only logged, because the text arrived all the same and
/// pasting it again would insert it twice. The dictation then stays on the
/// clipboard.
fn outcome(
    pasted: Result<Paste, InsertError>,
    restored: Result<(), InsertError>,
) -> Result<Paste, InsertError> {
    if let Err(error) = &restored {
        eprintln!("typewhisper: the previous clipboard could not be restored: {error}");
    }
    pasted
}

/// Reads the types the clipboard offers in [`read_order`], but not the images
/// encoded from an `image/png` it read (see [`skips`]). A type the portal fails to
/// read or that does not fit in what is left of [`SNAPSHOT_LIMIT`] is left
/// out as a whole, so a restored clipboard may lack a rich format. `None`,
/// so that nothing is restored, when a type does not finish in time or none
/// could be read.
///
/// GNOME reports no owner for an empty clipboard. An empty clipboard comes back
/// as empty text, because an empty selection does not clear it there.
async fn snapshot(
    clipboard: &Clipboard,
    session: &Session<RemoteDesktop>,
    mut owners: std::pin::Pin<
        &mut impl Stream<Item = (Session<RemoteDesktop>, SelectionOwnerChanged)>,
    >,
) -> Option<Snapshot> {
    let empty = || {
        MIME_TYPES
            .iter()
            .map(|mime| ((*mime).to_owned(), Vec::new()))
            .collect()
    };
    let first = future::select(owners.next(), Timer::after(OWNER_WAIT)).await;
    let owner = match first {
        future::Either::Left((Some((_, owner)), _)) => owner,
        _ => {
            // GNOME reports no owner for an empty clipboard and fails a read of
            // it, while a filled clipboard answers. So a failed read means empty.
            if clipboard
                .selection_read(session, MIME_TYPES[0])
                .await
                .is_err()
            {
                return Some(empty());
            }
            // There is content, but only its report lists every type. Without
            // it, a restore could drop formats, so nothing is restored.
            match future::select(owners.next(), Timer::after(LATE_REPORT_WAIT)).await {
                future::Either::Left((Some((_, owner)), _)) => owner,
                _ => return None,
            }
        }
    };
    if owner.session_is_owner() == Some(true) {
        return None;
    }
    if owner.mime_types().is_empty() {
        return Some(empty());
    }
    let mimes = owner.mime_types();
    let names: Vec<&str> = mimes.iter().map(String::as_str).collect();
    let mut saved = Vec::new();
    let mut total = 0u64;
    let mut png_read = false;
    for index in read_order(&names) {
        let mime = &mimes[index];
        if skips(mime, png_read) {
            continue;
        }
        // A type that cannot be read in full would come back damaged: it is
        // left out, and a hung owner ends the snapshot.
        match read_selection(clipboard, session, mime, SNAPSHOT_LIMIT - total).await {
            Ok(bytes) => {
                total += bytes.len() as u64;
                png_read |= mime.eq_ignore_ascii_case(PNG);
                saved.push((index, mime.clone(), bytes));
            }
            Err(Unread::Failed | Unread::TooLarge) => {
                eprintln!("typewhisper: the clipboard is restored without {mime}");
            }
            Err(Unread::Unfinished) => return None,
        }
    }
    // Restoring nothing would empty a clipboard that has content.
    (!saved.is_empty()).then(|| in_offer_order(saved))
}

/// The types a snapshot read, `(index in the offer, type, content)`, back in
/// the order the owner offered them, which an app pasting may go by.
pub(crate) fn in_offer_order(mut read: Vec<(usize, String, Vec<u8>)>) -> Snapshot {
    read.sort_by_key(|(index, _, _)| *index);
    read.into_iter()
        .map(|(_, mime, bytes)| (mime, bytes))
        .collect()
}

/// Reads one clipboard type, `limit` bytes at most.
async fn read_selection(
    clipboard: &Clipboard,
    session: &Session<RemoteDesktop>,
    mime: &str,
    limit: u64,
) -> Result<Vec<u8>, Unread> {
    let fd = clipboard
        .selection_read(session, mime)
        .await
        .map_err(|_| Unread::Failed)?;
    let file = std::fs::File::from(std::os::fd::OwnedFd::from(fd));
    let reader = async_io::Async::new(file).map_err(|_| Unread::Failed)?;
    let mut bytes = Vec::new();
    let read = {
        // One byte more than the limit shows that the content is too large.
        let mut limited = reader.take(limit + 1);
        let read = limited.read_to_end(&mut bytes);
        pin_mut!(read);
        match future::select(read, Timer::after(READ_TIMEOUT)).await {
            future::Either::Left((Ok(_), _)) => Ok(()),
            future::Either::Left((Err(_), _)) => Err(Unread::Failed),
            future::Either::Right(_) => Err(Unread::Unfinished),
        }
    };
    read?;
    if bytes.len() as u64 > limit {
        return Err(Unread::TooLarge);
    }
    Ok(bytes)
}

#[allow(clippy::too_many_arguments)]
async fn paste(
    remote: &RemoteDesktop,
    clipboard: &Clipboard,
    session: &Session<RemoteDesktop>,
    bytes: &[u8],
    keys: &[(Key, KeyState)],
    saved: Option<&Snapshot>,
    owners: impl Stream<Item = (Session<RemoteDesktop>, SelectionOwnerChanged)>,
    still_wanted: impl AsyncFnOnce() -> bool,
) -> Result<Paste, InsertError> {
    let mut transfers = std::pin::pin!(
        clipboard
            .receive_selection_transfer::<RemoteDesktop>()
            .await?
    );
    clipboard
        .set_selection(
            session,
            SetSelectionOptions::default().set_mime_types(MIME_TYPES),
        )
        .await?;

    // The compositor asks for the data right away and again when the target
    // pastes, so transfers are served while the keys are pressed.
    let delivered = std::cell::Cell::new(false);
    let restoring = std::cell::Cell::new(false);
    let restored = Restored::default();
    let serve = async {
        // Portals send session signals only to the session's owner, and the
        // inserter's turn keeps any other session of this connection closed.
        while let Some((_, mime, serial)) = transfers.next().await {
            // Decided when the request comes, as the restore may begin while
            // the text is still being written.
            let for_restore = restoring.get();
            let data = if for_restore {
                saved
                    .into_iter()
                    .flatten()
                    .find(|(saved_mime, _)| *saved_mime == mime)
                    .map(|(_, data)| data.as_slice())
            } else {
                Some(bytes)
            };
            let _writing = restored.writing();
            let written = match data {
                Some(data) if restored.may_start() => {
                    match clipboard.selection_write(session, serial).await {
                        Ok(fd) => write_selection(fd, data, WRITE_TIMEOUT).await,
                        Err(_) => false,
                    }
                }
                // Declined without a pipe, so that the reader gets an error
                // and no part of the data.
                _ => false,
            };
            if written {
                if for_restore {
                    restored.served(mime);
                } else {
                    delivered.set(true);
                }
            }
            let _ = clipboard
                .selection_write_done(session, serial, written)
                .await;
        }
    };
    let press = async {
        // Asked while the transfers are served, so the desktop gets the text
        // meanwhile; a withheld paste then restores like any other.
        let pasted = if still_wanted().await {
            match press(remote, session, keys).await {
                Ok(()) => {
                    Timer::after(PASTE_GRACE).await;
                    Ok(Paste::Sent)
                }
                Err(error) => Err(error),
            }
        } else {
            Ok(Paste::Withheld)
        };
        // The previous content comes back even when the keys failed. When
        // the user stopped the session, that fails too and is logged.
        let mut restored_saved = Ok(());
        if let Some(saved) = saved
            && !taken_by_another_app(owners)
        {
            restored_saved = restore(clipboard, session, saved, &restoring, &restored).await;
        }
        // A text still being written counts once it is through.
        restored.settle().await;
        outcome(pasted, restored_saved)
    };
    pin_mut!(serve, press);
    let pasted = match future::select(press, serve).await {
        future::Either::Left((result, _)) => result?,
        future::Either::Right(((), press)) => press.await?,
    };
    // A served transfer shows that a reader got the text, not that the target
    // inserted it. Without one, the paste certainly failed.
    if pasted == Paste::Withheld || delivered.get() {
        Ok(pasted)
    } else {
        Err(InsertError::NotDelivered)
    }
}

/// Offers `bytes` as the clipboard's text and serves them until the desktop
/// has fetched every type it wants, or until [`COPY_WAIT`] has passed.
async fn offer(
    clipboard: &Clipboard,
    session: &Session<RemoteDesktop>,
    bytes: &[u8],
) -> Result<(), InsertError> {
    let mut transfers = std::pin::pin!(
        clipboard
            .receive_selection_transfer::<RemoteDesktop>()
            .await?
    );
    clipboard
        .set_selection(
            session,
            SetSelectionOptions::default().set_mime_types(MIME_TYPES),
        )
        .await?;
    let served = Restored::default();
    let serve = async {
        while let Some((_, mime, serial)) = transfers.next().await {
            let _writing = served.writing();
            let written = served.may_start()
                && match clipboard.selection_write(session, serial).await {
                    Ok(fd) => write_selection(fd, bytes, WRITE_TIMEOUT).await,
                    Err(_) => false,
                };
            if written {
                served.served(mime);
            }
            let _ = clipboard
                .selection_write_done(session, serial, written)
                .await;
        }
    };
    let wait = served.wait(MIME_TYPES.len(), COPY_WAIT);
    pin_mut!(serve, wait);
    future::select(wait, serve).await;
    // Without a fetch, the text cannot be on the clipboard.
    if served.types.borrow().is_empty() {
        Err(InsertError::NotCopied)
    } else {
        Ok(())
    }
}

/// Presses the paste keys on the portal's virtual keyboard, with gaps between
/// the keys.
async fn press(
    remote: &RemoteDesktop,
    session: &Session<RemoteDesktop>,
    keys: &[(Key, KeyState)],
) -> Result<(), InsertError> {
    let send = async |key: Key, state: KeyState| -> Result<(), InsertError> {
        match key {
            Key::Keysym(keysym) => {
                remote
                    .notify_keyboard_keysym(
                        session,
                        keysym,
                        state,
                        NotifyKeyboardKeysymOptions::default(),
                    )
                    .await?
            }
            Key::Keycode(keycode) => {
                remote
                    .notify_keyboard_keycode(
                        session,
                        keycode,
                        state,
                        NotifyKeyboardKeycodeOptions::default(),
                    )
                    .await?
            }
        }
        Ok(())
    };
    Timer::after(KEY_GAP * 2).await;
    for (sent, &(key, state)) in keys.iter().enumerate() {
        if let Err(error) = send(key, state).await {
            // Ctrl or Shift that went down must come up again, or they stay
            // held for the user once the paste gave up midway.
            for (key, state) in still_down(&keys[..sent]) {
                let _ = send(key, state).await;
            }
            return Err(error);
        }
        Timer::after(KEY_GAP).await;
    }
    Ok(())
}

/// The releases for the keys of `sent` that went down and not up again, last
/// pressed first.
fn still_down(sent: &[(Key, KeyState)]) -> Vec<(Key, KeyState)> {
    let mut down: Vec<Key> = Vec::new();
    for &(key, state) in sent {
        match state {
            KeyState::Pressed => down.push(key),
            _ => down.retain(|k| *k != key),
        }
    }
    down.into_iter()
        .rev()
        .map(|key| (key, KeyState::Released))
        .collect()
}

/// The modifiers go down first and come up last, in reverse order.
fn key_events(keys: PasteKeys, input: KeyInput) -> Vec<(Key, KeyState)> {
    let (control, shift, v) = match input {
        KeyInput::Keysyms => (
            Key::Keysym(KEYSYM_CONTROL_L),
            Key::Keysym(KEYSYM_SHIFT_L),
            Key::Keysym(KEYSYM_V),
        ),
        KeyInput::Keycodes { control, shift, v } => {
            (Key::Keycode(control), Key::Keycode(shift), Key::Keycode(v))
        }
    };
    let modifiers = match keys {
        PasteKeys::ControlV => vec![control],
        PasteKeys::ControlShiftV => vec![control, shift],
    };
    let down = modifiers.iter().map(|&key| (key, KeyState::Pressed));
    let up = modifiers.iter().rev().map(|&key| (key, KeyState::Released));
    down.chain([(v, KeyState::Pressed), (v, KeyState::Released)])
        .chain(up)
        .collect()
}

/// True when another app has taken the clipboard since the paste, as the
/// owner reports that arrived in the meantime show. Its content then stays.
fn taken_by_another_app(
    owners: impl Stream<Item = (Session<RemoteDesktop>, SelectionOwnerChanged)>,
) -> bool {
    pin_mut!(owners);
    let mut taken = false;
    while let Some(Some((_, owner))) = owners.next().now_or_never() {
        taken = owner.session_is_owner() == Some(false);
    }
    taken
}

/// Offers the saved content and waits until the desktop has fetched it once.
async fn restore(
    clipboard: &Clipboard,
    session: &Session<RemoteDesktop>,
    saved: &Snapshot,
    restoring: &std::cell::Cell<bool>,
    restored: &Restored,
) -> Result<(), InsertError> {
    let mimes: Vec<&str> = saved.iter().map(|(mime, _)| mime.as_str()).collect();
    restoring.set(true);
    clipboard
        .set_selection(
            session,
            SetSelectionOptions::default().set_mime_types(&mimes),
        )
        .await?;
    restored.wait(mimes.len(), RESTORE_WAIT).await;
    Ok(())
}

/// Writes `data` into the pipe the desktop handed out for a clipboard type,
/// without blocking the main loop on a desktop that reads slowly. False when
/// the reader went away or `limit` passed first; the pipe then closes, which
/// the desktop sees as an end of the data. A reader that keeps reading is
/// then left with the part written so far: the desktop handed it the pipe
/// when the write began, and a failed `SelectionWriteDone` does not take
/// that back. Hence a write starts only with the full `limit` ahead of it,
/// see [`Restored::may_start`].
async fn write_selection(
    fd: impl Into<std::os::fd::OwnedFd>,
    data: &[u8],
    limit: Duration,
) -> bool {
    // The desktop keeps only the reading end, so the writing end is ours to
    // make non-blocking.
    let Ok(mut writer) = async_io::Async::new(std::fs::File::from(fd.into())) else {
        return false;
    };
    let write = writer.write_all(data);
    pin_mut!(write);
    matches!(
        future::select(write, Timer::after(limit)).await,
        future::Either::Left((Ok(()), _))
    )
}

/// Which offered types the desktop has fetched, when it last fetched one,
/// and how many it is still being written.
#[derive(Default)]
struct Restored {
    types: std::cell::RefCell<std::collections::HashSet<String>>,
    last: std::cell::Cell<Option<std::time::Instant>>,
    writing: std::cell::Cell<usize>,
    /// Until when a running [`Self::wait`] lets writes start: each one then
    /// has its full [`WRITE_TIMEOUT`] before the wait gives up.
    last_start: std::cell::Cell<Option<std::time::Instant>>,
}

/// One write in progress, until dropped.
struct Writing<'a>(&'a std::cell::Cell<usize>);

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

impl Restored {
    fn served(&self, mime: String) {
        self.types.borrow_mut().insert(mime);
        self.last.set(Some(std::time::Instant::now()));
    }

    /// Counts a write as running until the returned value is dropped.
    fn writing(&self) -> Writing<'_> {
        self.writing.set(self.writing.get() + 1);
        Writing(&self.writing)
    }

    /// Whether a write may start now: it gets its full [`WRITE_TIMEOUT`]
    /// and must end before a running [`Self::wait`] gives up. A write that
    /// started is never shortened, as the reader would keep a cut-short
    /// copy; a request the wait has no time left for is declined instead.
    fn may_start(&self) -> bool {
        self.last_start
            .get()
            .is_none_or(|last_start| std::time::Instant::now() <= last_start)
    }

    /// No write is running, and every type was fetched, or some were and no
    /// further request followed. GNOME's clipboard manager may fetch only
    /// one of them.
    fn done(&self, offered: usize) -> bool {
        self.writing.get() == 0
            && (self.types.borrow().len() >= offered
                || self
                    .last
                    .get()
                    .is_some_and(|last| last.elapsed() >= RESTORE_QUIET))
    }

    /// Waits until [`Self::done`], for `wait` at most, or longer while a
    /// write is running: a large type is not cut short. Each write ends by
    /// itself within [`WRITE_TIMEOUT`], and as none starts after `wait`,
    /// all of them end within `wait` plus that, so stalled types do not add
    /// up.
    async fn wait(&self, offered: usize, wait: Duration) {
        let started = std::time::Instant::now();
        let deadline = started + wait + WRITE_TIMEOUT;
        self.last_start.set(Some(started + wait));
        // The write ends at the deadline; the margin lets it report so.
        while !self.done(offered)
            && std::time::Instant::now() < deadline + Duration::from_millis(250)
            && (started.elapsed() < wait || self.writing.get() > 0)
        {
            Timer::after(Duration::from_millis(20)).await;
        }
    }

    /// Waits until no write is running, for [`WRITE_TIMEOUT`] at most.
    async fn settle(&self) {
        let deadline = std::time::Instant::now() + WRITE_TIMEOUT;
        while self.writing.get() > 0 && std::time::Instant::now() < deadline {
            Timer::after(Duration::from_millis(20)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_paste_lets_go_of_the_keys_that_went_down() {
        use Key::Keysym;
        use KeyState::{Pressed, Released};
        let keys = key_events(PasteKeys::ControlShiftV, KeyInput::Keysyms);
        let (control, shift) = (Keysym(KEYSYM_CONTROL_L), Keysym(KEYSYM_SHIFT_L));
        // Failed on v: Shift and Ctrl are still down.
        assert_eq!(
            still_down(&keys[..2]),
            vec![(shift, Released), (control, Released)]
        );
        // Failed on the release of Shift: only Ctrl is left.
        assert_eq!(still_down(&keys[..5]), vec![(control, Released)]);
        assert_eq!(still_down(&keys[..0]), vec![]);
        assert_eq!(still_down(&keys), vec![]);
        assert!(
            keys.iter()
                .all(|&(_, state)| state == Pressed || state == Released)
        );
    }

    #[test]
    fn terminals_get_shift_inside_control() {
        use Key::Keysym;
        use KeyState::{Pressed, Released};
        assert_eq!(
            key_events(PasteKeys::ControlV, KeyInput::Keysyms),
            [
                (Keysym(0xffe3), Pressed),
                (Keysym(0x76), Pressed),
                (Keysym(0x76), Released),
                (Keysym(0xffe3), Released),
            ]
        );
        assert_eq!(
            key_events(PasteKeys::ControlShiftV, KeyInput::Keysyms),
            [
                (Keysym(0xffe3), Pressed),
                (Keysym(0xffe1), Pressed),
                (Keysym(0x76), Pressed),
                (Keysym(0x76), Released),
                (Keysym(0xffe1), Released),
                (Keysym(0xffe3), Released),
            ]
        );
    }

    /// What GTK 3 offers for an image (gtk_clipboard_set_image): every
    /// format gdk-pixbuf can write, as on Linux Mint 22.
    const GTK3_IMAGE: &[&str] = &[
        "image/png",
        "image/jpeg",
        "image/bmp",
        "image/x-bmp",
        "image/x-MS-bmp",
        "image/x-icon",
        "image/x-ico",
        "image/x-win-bitmap",
        "image/vnd.microsoft.icon",
        "application/ico",
        "image/ico",
        "image/icon",
        "text/ico",
        "image/tiff",
        "image/webp",
        "audio/x-riff",
    ];

    /// The types a snapshot keeps when the reads of `failing` fail and the
    /// others succeed, in the order it reads them.
    fn kept<'a>(names: &[&'a str], failing: &[&str]) -> Vec<&'a str> {
        let mut png_read = false;
        let mut kept = Vec::new();
        for index in read_order(names) {
            let name = names[index];
            if skips(name, png_read) || failing.contains(&name) {
                continue;
            }
            png_read |= name.eq_ignore_ascii_case(PNG);
            kept.push(name);
        }
        kept
    }

    #[test]
    fn keeps_the_png_of_an_image_and_not_its_encodings() {
        assert_eq!(kept(GTK3_IMAGE, &[]), ["image/png"]);
        // The PNG is read before them; text/ico is no text.
        assert_eq!(read_order(GTK3_IMAGE)[0], 0);
        let order = read_order(&["text/ico", "image/png", "UTF8_STRING"]);
        assert_eq!(order, [2, 1, 0]);
        // An image that is no encoding of the PNG stays.
        assert_eq!(
            kept(&["image/svg+xml", "image/png"], &[]),
            ["image/png", "image/svg+xml"]
        );
        // Without a PNG, the other formats are the image.
        assert_eq!(kept(&["image/jpeg"], &[]), ["image/jpeg"]);
        assert_eq!(
            kept(&["image/bmp", "image/tiff"], &[]),
            ["image/bmp", "image/tiff"]
        );
        // A PNG that cannot be read leaves its encodings as the image.
        assert_eq!(
            kept(&["image/png", "image/jpeg"], &["image/png"]),
            ["image/jpeg"]
        );
    }

    #[test]
    fn reads_text_first_and_keeps_it() {
        let names = [
            "image/x-xpixmap",
            "x-special/gnome-copied-files",
            "application/x-qt-image",
            "image/png",
            "text/html",
            "UTF8_STRING",
            "STRING",
            "TEXT",
            "COMPOUND_TEXT",
            "text/plain;charset=utf-8",
            "text/uri-list",
        ];
        assert_eq!(read_order(&names), [1, 4, 5, 6, 7, 8, 9, 10, 3, 0, 2]);
        let read: Vec<&str> = read_order(&names).into_iter().map(|i| names[i]).collect();
        assert_eq!(
            kept(&names, &[]),
            read.iter()
                .filter(|n| **n != "image/x-xpixmap")
                .copied()
                .collect::<Vec<_>>()
        );
        assert!(kept(&[], &[]).is_empty());
    }

    #[test]
    fn restores_in_offer_order() {
        let read = vec![
            (2, "text/plain".to_owned(), vec![2]),
            (0, "image/png".to_owned(), vec![0]),
        ];
        assert_eq!(
            in_offer_order(read),
            [
                ("image/png".to_owned(), vec![0]),
                ("text/plain".to_owned(), vec![2])
            ]
        );
    }

    /// The keys the keymap names: KEY_LEFTCTRL 29 and KEY_LEFTSHIFT 42 by
    /// default, and V at 47 on QWERTY, QWERTZ and AZERTY, the period key 52
    /// on Dvorak.
    #[test]
    fn keycodes_press_v_where_the_layout_has_it() {
        use Key::Keycode;
        use KeyState::{Pressed, Released};
        let keycodes = |v| KeyInput::Keycodes {
            control: 29,
            shift: 42,
            v,
        };
        assert_eq!(
            key_events(PasteKeys::ControlV, keycodes(47)),
            [
                (Keycode(29), Pressed),
                (Keycode(47), Pressed),
                (Keycode(47), Released),
                (Keycode(29), Released),
            ]
        );
        assert_eq!(
            key_events(PasteKeys::ControlShiftV, keycodes(52)),
            [
                (Keycode(29), Pressed),
                (Keycode(42), Pressed),
                (Keycode(52), Pressed),
                (Keycode(52), Released),
                (Keycode(42), Released),
                (Keycode(29), Released),
            ]
        );
    }

    #[test]
    fn the_paste_decides_and_a_failed_restore_is_not_a_failed_paste() {
        let failed = || Err(InsertError::Clipboard("gone".into()));
        assert!(matches!(
            outcome(Ok(Paste::Sent), failed()),
            Ok(Paste::Sent)
        ));
        assert!(matches!(
            outcome(Ok(Paste::Withheld), failed()),
            Ok(Paste::Withheld)
        ));
        assert!(matches!(
            outcome(Err(InsertError::NotDelivered), Ok(())),
            Err(InsertError::NotDelivered)
        ));
        assert!(matches!(
            outcome(Err(InsertError::NotDelivered), failed()),
            Err(InsertError::NotDelivered)
        ));
    }

    #[test]
    fn writes_a_large_type_in_full_to_a_reader() {
        use std::io::Read;
        let (mut reader, writer) = std::io::pipe().unwrap();
        let data: Vec<u8> = (0..4 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
        let drain = std::thread::spawn(move || {
            let mut read = Vec::new();
            reader.read_to_end(&mut read).unwrap();
            read
        });
        let written = async_io::block_on(write_selection(writer, &data, WRITE_TIMEOUT));
        assert!(written);
        assert_eq!(drain.join().unwrap(), data);
    }

    #[test]
    fn gives_up_on_a_reader_that_does_not_read_without_blocking() {
        let (reader, writer) = std::io::pipe().unwrap();
        let data = vec![0u8; 1024 * 1024];
        let started = std::time::Instant::now();
        let written =
            async_io::block_on(write_selection(writer, &data, Duration::from_millis(200)));
        assert!(!written);
        assert!(started.elapsed() < Duration::from_secs(2));
        drop(reader);
    }

    #[test]
    fn a_reader_that_went_away_fails_the_write() {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let written = async_io::block_on(write_selection(writer, b"text", WRITE_TIMEOUT));
        assert!(!written);
    }

    #[test]
    fn a_running_write_keeps_the_restore_waiting() {
        let restored = Restored::default();
        restored.served("text/plain".into());
        std::thread::sleep(RESTORE_QUIET);
        assert!(restored.done(2));
        let writing = restored.writing();
        assert!(!restored.done(2));
        // The wait goes past its own time while the write runs, and ends
        // once the write did.
        let wait = Duration::from_millis(100);
        let started = std::time::Instant::now();
        async_io::block_on(future::join(restored.wait(2, wait), async move {
            Timer::after(Duration::from_millis(400)).await;
            drop(writing);
        }));
        let waited = started.elapsed();
        assert!(waited >= Duration::from_millis(400), "{waited:?}");
        assert!(waited < WRITE_TIMEOUT, "{waited:?}");
        assert!(restored.done(2));
    }

    #[test]
    fn a_write_starts_only_with_its_full_time_before_the_wait_ends() {
        let restored = Restored::default();
        assert!(restored.may_start());
        // While the wait runs its own time, a write still has all of
        // WRITE_TIMEOUT before the wait gives up.
        let wait = Duration::from_millis(300);
        async_io::block_on(future::join(restored.wait(1, wait), async {
            Timer::after(Duration::from_millis(50)).await;
            assert!(restored.may_start());
        }));
        // Past it, a request is declined rather than written in part.
        assert!(!restored.may_start());
    }

    /// Runs [`X11Fetch`] over fetch counts by the millisecond after the keys,
    /// with the text offered until `taken`, and returns when it ended how.
    fn x11_paste(restoring: bool, counts: &[(u64, u64)], taken: Option<u64>) -> (u64, Wait) {
        let mut fetch = X11Fetch::new(0, restoring);
        let mut served = 0;
        for ms in (0..).step_by(10) {
            if let Some(&(_, count)) = counts.iter().rev().find(|(at, _)| *at <= ms) {
                served = count;
            }
            let offered = taken.is_none_or(|taken| ms < taken);
            match fetch.step(Duration::from_millis(ms), served, offered) {
                Wait::Pending => {}
                done => return (ms, done),
            }
        }
        unreachable!()
    }

    #[test]
    fn an_x11_paste_that_keeps_the_text_ends_with_the_first_fetch() {
        assert_eq!(x11_paste(false, &[(0, 1)], None), (0, Wait::Done));
        assert_eq!(x11_paste(false, &[(40, 1)], None), (40, Wait::Done));
    }

    #[test]
    fn an_x11_paste_that_restores_waits_until_fetches_are_quiet() {
        assert_eq!(x11_paste(true, &[(30, 1)], None), (180, Wait::Done));
        // A second type fetched after the first gets its quiet time too.
        assert_eq!(
            x11_paste(true, &[(30, 1), (100, 2)], None),
            (250, Wait::Done)
        );
        // Fetches that go on put the restore off only up to the grace.
        let ongoing: Vec<_> = (1..60).map(|n| (n * 30, n)).collect();
        assert_eq!(x11_paste(true, &ongoing, None), (400, Wait::Done));
        // A late first fetch still gets its full quiet time.
        assert_eq!(x11_paste(true, &[(390, 1)], None), (540, Wait::Done));
    }

    #[test]
    fn a_fetch_before_v_does_not_bring_the_restore_forward() {
        // The app in front read the new content as the owner changed, before
        // V went down: press_paste's count already holds it. Its real fetch
        // comes 200 ms after the keys and gets its full quiet time.
        let mut fetch = X11Fetch::new(1, true);
        let mut ended = None;
        for ms in (0..1000).step_by(10) {
            let served = if ms < 200 { 1 } else { 2 };
            if fetch.step(Duration::from_millis(ms), served, true) != Wait::Pending {
                ended = Some(ms);
                break;
            }
        }
        assert_eq!(ended, Some(350));
    }

    #[test]
    fn an_x11_paste_without_a_fetch_fails_after_the_copy_wait() {
        assert_eq!(x11_paste(false, &[], None), (1400, Wait::NotDelivered));
        assert_eq!(x11_paste(true, &[], None), (1400, Wait::NotDelivered));
        // A fetch just before the deadline still counts.
        assert_eq!(x11_paste(false, &[(1390, 1)], None), (1390, Wait::Done));
    }

    #[test]
    fn an_x11_paste_whose_offer_was_taken_over_ends_after_the_grace() {
        assert_eq!(x11_paste(false, &[], Some(50)), (400, Wait::Done));
        assert_eq!(x11_paste(true, &[], Some(600)), (600, Wait::Done));
    }
}
