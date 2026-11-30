//! The keys a hotkey can use in an X11 session, where the app records the
//! keys itself, and the rules for recording them.
//!
//! A trigger is written in the XDG shortcuts format: modifiers and the key's
//! xkb keysym name, joined by `+`, such as `CTRL+ALT+d` or `CTRL+comma`. The
//! key is the one without Shift or another level, as GNOME Settings records
//! it, so `CTRL+SHIFT+1` and never `CTRL+exclam`. The table holds the keys of
//! the common Latin keyboards: letters, digits, the Latin-1 signs and letters
//! of European layouts, their dead keys, the function, editing and
//! navigation keys, the keypad and the media and launch keys. A layout
//! without a Latin group, such as a pure Russian one, has keys that are not
//! in it; they cannot be recorded.
//!
//! [`check`] decides what a key press in the recorder means, as GNOME
//! Settings and the Windows app do: Esc cancels and Backspace removes the
//! shortcut, a typing key needs Ctrl, Alt or Super, and a few combinations
//! are reserved. Modifier keys alone, such as Ctrl+Shift, cannot be a
//! shortcut: a grab of a modifier would take the keyboard from every app
//! while it is held.

use crate::i18n::{n_, tr};

/// What a key does without modifiers, which decides whether it may be a
/// shortcut alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Types text: letters, digits, signs, space and the keypad.
    Typing,
    /// Works without a modifier, as in the Windows app: F1 to F24, Insert,
    /// Pause and the media, browser and launch keys.
    Alone,
    /// Needs a modifier: Esc, Tab, Return, Backspace, Delete, navigation,
    /// Print, Scroll Lock and Menu.
    Other,
}

/// How a key is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Label {
    /// The character it types, upper case: `D`, `,`, `Ä`.
    Char,
    /// A name that reads the same in every language, such as `F9` or `Esc`.
    Fixed(&'static str),
    /// A word, translated.
    Word(&'static str),
}

/// A key a hotkey can use.
#[derive(Debug, PartialEq, Eq)]
pub struct Key {
    /// The xkb keysym name, as in triggers.
    pub name: &'static str,
    pub keysym: u32,
    kind: Kind,
    label: Label,
}

const fn key(name: &'static str, keysym: u32, kind: Kind, label: Label) -> Key {
    Key {
        name,
        keysym,
        kind,
        label,
    }
}

const fn typing(name: &'static str, keysym: u32) -> Key {
    key(name, keysym, Kind::Typing, Label::Char)
}

const fn alone(name: &'static str, keysym: u32, label: Label) -> Key {
    key(name, keysym, Kind::Alone, label)
}

const fn other(name: &'static str, keysym: u32, label: &'static str) -> Key {
    key(name, keysym, Kind::Other, Label::Fixed(label))
}

const fn pad(name: &'static str, keysym: u32, label: &'static str) -> Key {
    key(name, keysym, Kind::Typing, Label::Fixed(label))
}

const fn dead(name: &'static str, keysym: u32, label: &'static str) -> Key {
    key(name, keysym, Kind::Typing, Label::Fixed(label))
}

const fn function(name: &'static str, keysym: u32) -> Key {
    alone(name, keysym, Label::Fixed(name))
}

const fn word(name: &'static str, keysym: u32, label: &'static str) -> Key {
    alone(name, keysym, Label::Word(label))
}

/// Every key, by keysym where the order matters little; the Latin-1 names
/// come from `xkbcommon-keysyms.h`, and a Latin-1 keysym is its character's
/// code point.
static KEYS: &[Key] = &[
    key("space", 0x20, Kind::Typing, Label::Word(n_("Space"))),
    typing("exclam", 0x21),
    typing("quotedbl", 0x22),
    typing("numbersign", 0x23),
    typing("dollar", 0x24),
    typing("percent", 0x25),
    typing("ampersand", 0x26),
    typing("apostrophe", 0x27),
    typing("parenleft", 0x28),
    typing("parenright", 0x29),
    typing("asterisk", 0x2a),
    typing("plus", 0x2b),
    typing("comma", 0x2c),
    typing("minus", 0x2d),
    typing("period", 0x2e),
    typing("slash", 0x2f),
    typing("0", 0x30),
    typing("1", 0x31),
    typing("2", 0x32),
    typing("3", 0x33),
    typing("4", 0x34),
    typing("5", 0x35),
    typing("6", 0x36),
    typing("7", 0x37),
    typing("8", 0x38),
    typing("9", 0x39),
    typing("colon", 0x3a),
    typing("semicolon", 0x3b),
    typing("less", 0x3c),
    typing("equal", 0x3d),
    typing("greater", 0x3e),
    typing("question", 0x3f),
    typing("at", 0x40),
    typing("bracketleft", 0x5b),
    typing("backslash", 0x5c),
    typing("bracketright", 0x5d),
    typing("asciicircum", 0x5e),
    typing("underscore", 0x5f),
    typing("grave", 0x60),
    typing("a", 0x61),
    typing("b", 0x62),
    typing("c", 0x63),
    typing("d", 0x64),
    typing("e", 0x65),
    typing("f", 0x66),
    typing("g", 0x67),
    typing("h", 0x68),
    typing("i", 0x69),
    typing("j", 0x6a),
    typing("k", 0x6b),
    typing("l", 0x6c),
    typing("m", 0x6d),
    typing("n", 0x6e),
    typing("o", 0x6f),
    typing("p", 0x70),
    typing("q", 0x71),
    typing("r", 0x72),
    typing("s", 0x73),
    typing("t", 0x74),
    typing("u", 0x75),
    typing("v", 0x76),
    typing("w", 0x77),
    typing("x", 0x78),
    typing("y", 0x79),
    typing("z", 0x7a),
    typing("braceleft", 0x7b),
    typing("bar", 0x7c),
    typing("braceright", 0x7d),
    typing("asciitilde", 0x7e),
    typing("exclamdown", 0xa1),
    typing("cent", 0xa2),
    typing("sterling", 0xa3),
    typing("currency", 0xa4),
    typing("yen", 0xa5),
    typing("brokenbar", 0xa6),
    typing("section", 0xa7),
    typing("diaeresis", 0xa8),
    typing("copyright", 0xa9),
    typing("ordfeminine", 0xaa),
    typing("guillemetleft", 0xab),
    typing("notsign", 0xac),
    typing("registered", 0xae),
    typing("macron", 0xaf),
    typing("degree", 0xb0),
    typing("plusminus", 0xb1),
    typing("twosuperior", 0xb2),
    typing("threesuperior", 0xb3),
    typing("acute", 0xb4),
    typing("mu", 0xb5),
    typing("paragraph", 0xb6),
    typing("periodcentered", 0xb7),
    typing("cedilla", 0xb8),
    typing("onesuperior", 0xb9),
    typing("ordmasculine", 0xba),
    typing("guillemetright", 0xbb),
    typing("onequarter", 0xbc),
    typing("onehalf", 0xbd),
    typing("threequarters", 0xbe),
    typing("questiondown", 0xbf),
    typing("multiply", 0xd7),
    typing("ssharp", 0xdf),
    typing("agrave", 0xe0),
    typing("aacute", 0xe1),
    typing("acircumflex", 0xe2),
    typing("atilde", 0xe3),
    typing("adiaeresis", 0xe4),
    typing("aring", 0xe5),
    typing("ae", 0xe6),
    typing("ccedilla", 0xe7),
    typing("egrave", 0xe8),
    typing("eacute", 0xe9),
    typing("ecircumflex", 0xea),
    typing("ediaeresis", 0xeb),
    typing("igrave", 0xec),
    typing("iacute", 0xed),
    typing("icircumflex", 0xee),
    typing("idiaeresis", 0xef),
    typing("eth", 0xf0),
    typing("ntilde", 0xf1),
    typing("ograve", 0xf2),
    typing("oacute", 0xf3),
    typing("ocircumflex", 0xf4),
    typing("otilde", 0xf5),
    typing("odiaeresis", 0xf6),
    typing("division", 0xf7),
    typing("oslash", 0xf8),
    typing("ugrave", 0xf9),
    typing("uacute", 0xfa),
    typing("ucircumflex", 0xfb),
    typing("udiaeresis", 0xfc),
    typing("yacute", 0xfd),
    typing("thorn", 0xfe),
    typing("ydiaeresis", 0xff),
    dead("dead_grave", 0xfe50, "`"),
    dead("dead_acute", 0xfe51, "´"),
    dead("dead_circumflex", 0xfe52, "^"),
    dead("dead_tilde", 0xfe53, "~"),
    dead("dead_diaeresis", 0xfe57, "¨"),
    dead("dead_abovering", 0xfe58, "°"),
    dead("dead_cedilla", 0xfe5b, "¸"),
    function("F1", 0xffbe),
    function("F2", 0xffbf),
    function("F3", 0xffc0),
    function("F4", 0xffc1),
    function("F5", 0xffc2),
    function("F6", 0xffc3),
    function("F7", 0xffc4),
    function("F8", 0xffc5),
    function("F9", 0xffc6),
    function("F10", 0xffc7),
    function("F11", 0xffc8),
    function("F12", 0xffc9),
    function("F13", 0xffca),
    function("F14", 0xffcb),
    function("F15", 0xffcc),
    function("F16", 0xffcd),
    function("F17", 0xffce),
    function("F18", 0xffcf),
    function("F19", 0xffd0),
    function("F20", 0xffd1),
    function("F21", 0xffd2),
    function("F22", 0xffd3),
    function("F23", 0xffd4),
    function("F24", 0xffd5),
    alone("Insert", 0xff63, Label::Fixed("Insert")),
    alone("Pause", 0xff13, Label::Fixed("Pause")),
    other("Escape", 0xff1b, "Esc"),
    other("Tab", 0xff09, "Tab"),
    other("Return", 0xff0d, "Enter"),
    other("BackSpace", 0xff08, "Backspace"),
    other("Delete", 0xffff, "Delete"),
    other("Home", 0xff50, "Home"),
    other("End", 0xff57, "End"),
    key("Page_Up", 0xff55, Kind::Other, Label::Word(n_("Page Up"))),
    key(
        "Page_Down",
        0xff56,
        Kind::Other,
        Label::Word(n_("Page Down")),
    ),
    other("Left", 0xff51, "←"),
    other("Up", 0xff52, "↑"),
    other("Right", 0xff53, "→"),
    other("Down", 0xff54, "↓"),
    other("Print", 0xff61, "Print"),
    other("Scroll_Lock", 0xff14, "Scroll Lock"),
    other("Menu", 0xff67, "Menu"),
    pad("KP_0", 0xffb0, "Num 0"),
    pad("KP_1", 0xffb1, "Num 1"),
    pad("KP_2", 0xffb2, "Num 2"),
    pad("KP_3", 0xffb3, "Num 3"),
    pad("KP_4", 0xffb4, "Num 4"),
    pad("KP_5", 0xffb5, "Num 5"),
    pad("KP_6", 0xffb6, "Num 6"),
    pad("KP_7", 0xffb7, "Num 7"),
    pad("KP_8", 0xffb8, "Num 8"),
    pad("KP_9", 0xffb9, "Num 9"),
    pad("KP_Add", 0xffab, "Num +"),
    pad("KP_Subtract", 0xffad, "Num -"),
    pad("KP_Multiply", 0xffaa, "Num *"),
    pad("KP_Divide", 0xffaf, "Num /"),
    pad("KP_Decimal", 0xffae, "Num ."),
    pad("KP_Separator", 0xffac, "Num ,"),
    key("KP_Enter", 0xff8d, Kind::Other, Label::Fixed("Num Enter")),
    word("XF86AudioPlay", 0x1008ff14, n_("Play/Pause")),
    word("XF86AudioPause", 0x1008ff31, n_("Pause Media")),
    word("XF86AudioStop", 0x1008ff15, n_("Stop Media")),
    word("XF86AudioPrev", 0x1008ff16, n_("Previous Track")),
    word("XF86AudioNext", 0x1008ff17, n_("Next Track")),
    word("XF86AudioMute", 0x1008ff12, n_("Mute")),
    word("XF86AudioLowerVolume", 0x1008ff11, n_("Volume Down")),
    word("XF86AudioRaiseVolume", 0x1008ff13, n_("Volume Up")),
    word("XF86AudioMicMute", 0x1008ffb2, n_("Microphone Mute")),
    word("XF86AudioMedia", 0x1008ff32, n_("Media")),
    word("XF86Back", 0x1008ff26, n_("Back")),
    word("XF86Forward", 0x1008ff27, n_("Forward")),
    word("XF86Refresh", 0x1008ff29, n_("Refresh")),
    word("XF86Search", 0x1008ff1b, n_("Search")),
    word("XF86HomePage", 0x1008ff18, n_("Home Page")),
    word("XF86Mail", 0x1008ff19, n_("Mail")),
    word("XF86Favorites", 0x1008ff30, n_("Favorites")),
    word("XF86Calculator", 0x1008ff1d, n_("Calculator")),
    word("XF86Tools", 0x1008ff81, n_("Tools")),
    alone("XF86Launch0", 0x1008ff40, Label::Fixed("Launch 0")),
    alone("XF86Launch1", 0x1008ff41, Label::Fixed("Launch 1")),
    alone("XF86Launch2", 0x1008ff42, Label::Fixed("Launch 2")),
    alone("XF86Launch3", 0x1008ff43, Label::Fixed("Launch 3")),
    alone("XF86Launch4", 0x1008ff44, Label::Fixed("Launch 4")),
    alone("XF86Launch5", 0x1008ff45, Label::Fixed("Launch 5")),
    alone("XF86Launch6", 0x1008ff46, Label::Fixed("Launch 6")),
    alone("XF86Launch7", 0x1008ff47, Label::Fixed("Launch 7")),
    alone("XF86Launch8", 0x1008ff48, Label::Fixed("Launch 8")),
    alone("XF86Launch9", 0x1008ff49, Label::Fixed("Launch 9")),
];

const XK_ISO_LEFT_TAB: u32 = 0xfe20;
const XK_TAB: u32 = 0xff09;
const XK_SYS_REQ: u32 = 0xff15;
const XK_PRINT: u32 = 0xff61;
const XK_ESCAPE: u32 = 0xff1b;
const XK_BACKSPACE: u32 = 0xff08;
const XK_KP_HOME: u32 = 0xff95;
const XK_KP_DELETE: u32 = 0xff9f;

impl Key {
    /// How the app shows the key: `D`, `,`, `F9`, `Esc`, "Space".
    pub fn label(&self) -> String {
        match self.label {
            Label::Char => char::from_u32(self.keysym)
                .map(|c| {
                    let mut upper = c.to_uppercase();
                    match (upper.next(), upper.next()) {
                        // ß has no single upper-case letter.
                        (Some(u), None) => u.to_string(),
                        _ => c.to_string(),
                    }
                })
                .unwrap_or_default(),
            Label::Fixed(label) => label.to_owned(),
            Label::Word(word) => tr(word),
        }
    }

    /// The key types text without modifiers.
    pub fn types_text(&self) -> bool {
        self.kind == Kind::Typing
    }

    /// The key may be a shortcut without Ctrl, Alt or Super.
    pub fn works_alone(&self) -> bool {
        self.kind == Kind::Alone
    }
}

/// The key with the xkb keysym name `name`. Also takes the names triggers
/// had before the recorder (`Esc`, `Enter`, `Space`, `ScrollLock`) and a
/// single character, such as `,` or `D`, for its key.
pub fn by_name(name: &str) -> Option<&'static Key> {
    if let Some(key) = KEYS.iter().find(|key| key.name == name) {
        return Some(key);
    }
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return c
            .is_ascii_graphic()
            .then(|| by_keysym(u32::from(c.to_ascii_lowercase())))
            .flatten();
    }
    let alias = match name {
        "Esc" => "Escape",
        "Enter" => "Return",
        "Space" => "space",
        "ScrollLock" => "Scroll_Lock",
        _ => return None,
    };
    by_name(alias)
}

/// The key of a keysym.
pub fn by_keysym(keysym: u32) -> Option<&'static Key> {
    KEYS.iter().find(|key| key.keysym == keysym)
}

/// A modifier key itself, or a lock or group key: Shift, Ctrl, Alt, Meta,
/// Super, Hyper, AltGr, Caps Lock, Num Lock and the like.
pub fn is_modifier_keysym(keysym: u32) -> bool {
    matches!(
        keysym,
        // Shift_L to Hyper_R
        0xffe1..=0xffee
            // ISO_Lock to ISO_Last_Group_Lock, ISO_Level3_Shift, ISO_Level5_Shift
            | 0xfe01..=0xfe13
            | 0xff7e // Mode_switch
            | 0xff7f // Num_Lock
    )
}

/// The modifiers of a shortcut, by their logical names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
}

impl Mods {
    pub const NONE: Mods = Mods {
        ctrl: false,
        alt: false,
        shift: false,
        logo: false,
    };

    pub fn is_empty(self) -> bool {
        self == Self::NONE
    }

    /// Ctrl, Alt or Super: Shift alone does not keep a key from typing.
    fn commands(self) -> bool {
        self.ctrl || self.alt || self.logo
    }

    /// The modifiers in the XDG names, in the order triggers write them.
    fn names(self) -> impl Iterator<Item = &'static str> {
        [
            (self.ctrl, "CTRL"),
            (self.alt, "ALT"),
            (self.shift, "SHIFT"),
            (self.logo, "LOGO"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
    }

    /// The modifiers as the app shows them, translated: `Ctrl`, `Alt`,
    /// `Shift`, `Super`.
    pub fn labels(self) -> Vec<String> {
        self.names()
            .filter_map(crate::shortcuts::modifier_name)
            .collect()
    }
}

/// A key with its modifiers, read from a trigger or recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub mods: Mods,
    pub key: &'static Key,
}

impl Shortcut {
    /// Reads a trigger in the XDG shortcuts format, such as `CTRL+ALT+d`.
    /// The modifiers may come in any order and case, `SUPER` and `META`
    /// mean `LOGO`, and `NUM` (Num Lock) is ignored: the grabs work with Num
    /// Lock on or off.
    pub fn parse(trigger: &str) -> Option<Self> {
        let (modifiers, key) = match trigger.rsplit_once('+') {
            // `CTRL++` names the plus key.
            Some((modifiers, "")) => (modifiers.strip_suffix('+')?, "+"),
            Some((modifiers, key)) => (modifiers, key),
            None => ("", trigger),
        };
        let mut mods = Mods::NONE;
        for name in modifiers.split('+').filter(|m| !m.is_empty()) {
            match name.to_ascii_uppercase().as_str() {
                "CTRL" | "CONTROL" => mods.ctrl = true,
                "ALT" => mods.alt = true,
                "SHIFT" => mods.shift = true,
                "LOGO" | "SUPER" | "META" => mods.logo = true,
                "NUM" => {}
                _ => return None,
            }
        }
        Some(Self {
            mods,
            key: by_name(key)?,
        })
    }

    /// The trigger in the form the app writes: `CTRL+ALT+SHIFT+LOGO+name`.
    pub fn trigger(&self) -> String {
        self.mods
            .names()
            .chain([self.key.name])
            .collect::<Vec<_>>()
            .join("+")
    }

    /// How the app shows it: `Ctrl+Alt+D`, translated as the desktops' keys.
    pub fn label(&self) -> String {
        let mut parts = self.mods.labels();
        parts.push(self.key.label());
        parts.join("+")
    }
}

/// `trigger` in the form the app writes, so that two spellings of one
/// shortcut compare equal. `None` if it cannot be read.
pub fn canonical(trigger: &str) -> Option<String> {
    Shortcut::parse(trigger).map(|shortcut| shortcut.trigger())
}

/// A key press in the recorder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    pub mods: Mods,
    pub keysym: u32,
}

impl Candidate {
    /// The key as a shortcut names it, from the keysym the pressed key types
    /// without modifiers (`base`) and with Shift (`shifted`), as GNOME
    /// Settings does: Shift+Tab is Tab, Alt+SysRq is Print, a keypad key
    /// with Num Lock off is its digit, a key whose Shift level is a digit is
    /// that digit (the number row of AZERTY, Czech, Slovak or Lithuanian
    /// layouts, whose base level is a Latin-1, Latin-2 or Baltic letter), and
    /// a letter is lower case.
    pub fn normalize(base: u32, shifted: u32, mods: Mods) -> Self {
        let is_digit = |sym: u32| (0x30..=0x39).contains(&sym);
        let keysym = match base {
            XK_ISO_LEFT_TAB => XK_TAB,
            XK_SYS_REQ => XK_PRINT,
            sym if (XK_KP_HOME..=XK_KP_DELETE).contains(&sym) && by_keysym(shifted).is_some() => {
                shifted
            }
            sym if !is_digit(sym) && is_digit(shifted) => shifted,
            // Upper-case Latin-1 letters, apart from ×.
            sym if (0x41..=0x5a).contains(&sym)
                || ((0xc0..=0xde).contains(&sym) && sym != 0xd7) =>
            {
                sym + 0x20
            }
            sym => sym,
        };
        Self { mods, keysym }
    }
}

/// Why a key press cannot be a shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The key is not in the table.
    Unusable,
    /// A key that types or navigates, without Ctrl, Alt or Super.
    NeedsModifier,
    /// The paste keys the app presses itself, or keys the X server or the
    /// window manager keep.
    Reserved,
}

impl Reason {
    pub fn text(self) -> String {
        match self {
            Reason::Unusable => tr("This key can't be used in a shortcut. Choose another key."),
            Reason::NeedsModifier => tr(
                "Use Ctrl, Alt or Super with this key. Function keys, Insert, Pause and media keys also work alone.",
            ),
            Reason::Reserved => tr("This combination is reserved."),
        }
    }
}

/// What a key press in the recorder means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Only modifiers so far; the recorder shows them and waits.
    Incomplete,
    /// Esc alone: stop recording.
    Cancel,
    /// Backspace alone: remove the shortcut.
    Clear,
    Invalid(Reason),
    /// A shortcut, as its trigger.
    Ok(String),
}

/// Decides what `candidate` means, in this order: a modifier alone waits,
/// Esc cancels, Backspace clears, then the key must be in the table, need
/// no modifier or have one, and not be reserved.
pub fn check(candidate: &Candidate) -> Verdict {
    let Candidate { mods, keysym } = *candidate;
    if is_modifier_keysym(keysym) {
        return Verdict::Incomplete;
    }
    if mods.is_empty() && keysym == XK_ESCAPE {
        return Verdict::Cancel;
    }
    if mods.is_empty() && keysym == XK_BACKSPACE {
        return Verdict::Clear;
    }
    let Some(key) = by_keysym(keysym) else {
        return Verdict::Invalid(Reason::Unusable);
    };
    if !mods.commands() && !key.works_alone() {
        return Verdict::Invalid(Reason::NeedsModifier);
    }
    if is_reserved(mods, key.name) {
        return Verdict::Invalid(Reason::Reserved);
    }
    Verdict::Ok(Shortcut { mods, key }.trigger())
}

/// Keys a hotkey must not take: the paste keys the app presses through
/// XTEST, which a grab would catch so that nothing gets pasted, and with them
/// every other combination of V with Ctrl, because the user may still hold
/// Alt or Super from the hotkey when the paste comes, the keys the
/// X server keeps for switching to a console or ending the session, and the
/// window manager's Alt+Tab and Alt+F4.
fn is_reserved(mods: Mods, name: &str) -> bool {
    let only = |ctrl, alt, shift| {
        mods == Mods {
            ctrl,
            alt,
            shift,
            logo: false,
        }
    };
    let console = name
        .strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=12).contains(&n));
    match name {
        "v" => mods.ctrl,
        "Insert" => only(false, false, true),
        "Delete" | "BackSpace" => mods.ctrl && mods.alt,
        "Tab" => only(false, true, false),
        "F4" => only(false, true, false) || (mods.ctrl && mods.alt),
        _ if console => mods.ctrl && mods.alt,
        _ => false,
    }
}

/// The modifiers held in the recorder before a key: `Ctrl+Alt+…`.
pub fn held_label(mods: Mods) -> String {
    let mut parts = mods.labels();
    parts.push("…".to_owned());
    parts.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Mods = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    const SHIFT: Mods = Mods {
        shift: true,
        ..Mods::NONE
    };
    const ALT: Mods = Mods {
        alt: true,
        ..Mods::NONE
    };
    const CTRL_ALT: Mods = Mods {
        ctrl: true,
        alt: true,
        ..Mods::NONE
    };

    fn verdict(mods: Mods, keysym: u32) -> Verdict {
        check(&Candidate { mods, keysym })
    }

    #[test]
    fn names_and_keysyms_are_unique_and_match() {
        for (index, key) in KEYS.iter().enumerate() {
            assert!(
                KEYS[..index].iter().all(|k| k.name != key.name),
                "{} twice",
                key.name
            );
            assert_eq!(by_keysym(key.keysym).map(|k| k.name), Some(key.name));
            assert_eq!(by_name(key.name), Some(key));
            assert!(
                key.name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_'),
                "{} is no XDG key name",
                key.name
            );
            assert!(!key.label().is_empty(), "{} has no label", key.name);
            assert!(!is_modifier_keysym(key.keysym));
        }
    }

    #[test]
    fn labels_read_like_the_keys() {
        let label = |name| by_name(name).unwrap().label();
        assert_eq!(label("d"), "D");
        assert_eq!(label("comma"), ",");
        assert_eq!(label("adiaeresis"), "Ä");
        assert_eq!(label("ssharp"), "ß");
        assert_eq!(label("F9"), "F9");
        assert_eq!(label("Escape"), "Esc");
        assert_eq!(label("space"), "Space");
        assert_eq!(label("Page_Up"), "Page Up");
        assert_eq!(label("XF86AudioPlay"), "Play/Pause");
        assert_eq!(label("KP_1"), "Num 1");
    }

    #[test]
    fn reads_triggers_old_and_new() {
        let parse = |t| Shortcut::parse(t).map(|s| (s.trigger(), s.label()));
        assert_eq!(
            parse("CTRL+ALT+d"),
            Some(("CTRL+ALT+d".into(), "Ctrl+Alt+D".into()))
        );
        assert_eq!(
            parse("LOGO+ssharp"),
            Some(("LOGO+ssharp".into(), "Super+ß".into()))
        );
        assert_eq!(
            parse("alt+ctrl+NUM+D"),
            Some(("CTRL+ALT+d".into(), "Ctrl+Alt+D".into()))
        );
        assert_eq!(parse("CTRL+,").unwrap().0, "CTRL+comma");
        assert_eq!(parse("CTRL++").unwrap().0, "CTRL+plus");
        assert_eq!(parse("SUPER+Space").unwrap().0, "LOGO+space");
        assert_eq!(parse("Esc").unwrap().1, "Esc");
        assert_eq!(parse("XF86AudioPlay").unwrap().1, "Play/Pause");
        assert_eq!(parse("CTRL+ALT+KP_1").unwrap().1, "Ctrl+Alt+Num 1");
        assert_eq!(parse("CTRL+Page_Up").unwrap().1, "Ctrl+Page Up");
        assert_eq!(parse("META+SHIFT+F9").unwrap().0, "SHIFT+LOGO+F9");
        assert_eq!(parse("HYPER+d"), None);
        assert_eq!(parse("CTRL+Nonsense"), None);
        assert_eq!(parse(""), None);
        assert_eq!(canonical("Shift+Ctrl+V").as_deref(), Some("CTRL+SHIFT+v"));
    }

    #[test]
    fn normalizes_as_gnome_settings_does() {
        // AZERTY: the 1 key types & and gives 1 with Shift.
        assert_eq!(
            Candidate::normalize(0x26, 0x31, CTRL),
            Candidate {
                mods: CTRL,
                keysym: 0x31
            }
        );
        // QWERTY's 1 stays.
        assert_eq!(Candidate::normalize(0x31, 0x21, CTRL).keysym, 0x31);
        assert_eq!(
            Candidate::normalize(XK_ISO_LEFT_TAB, 0, CTRL).keysym,
            XK_TAB
        );
        assert_eq!(Candidate::normalize(XK_SYS_REQ, 0, ALT).keysym, XK_PRINT);
        // Keypad 1 with Num Lock off is KP_End.
        assert_eq!(Candidate::normalize(0xff9c, 0xffb1, CTRL).keysym, 0xffb1);
        assert_eq!(Candidate::normalize(u32::from(b'D'), 0, CTRL).keysym, 0x64);
        assert_eq!(Candidate::normalize(0xc4, 0xc4, CTRL).keysym, 0xe4);
        assert_eq!(Candidate::normalize(0xd7, 0xf7, CTRL).keysym, 0xd7);
        // Czech: the 2 key types ě (Latin-2) and gives 2 with Shift.
        assert_eq!(Candidate::normalize(0x1ec, 0x32, CTRL).keysym, 0x32);
        // Lithuanian: the 1 key types ą.
        assert_eq!(Candidate::normalize(0x1b1, 0x31, CTRL).keysym, 0x31);
        // Czech ý is Latin-1.
        assert_eq!(Candidate::normalize(0xfd, 0x37, CTRL).keysym, 0x37);
    }

    #[test]
    fn checks_keys_as_the_rules_say() {
        let ok = |t: &str| Verdict::Ok(t.to_owned());
        assert_eq!(verdict(CTRL, 0xffe9), Verdict::Incomplete, "Alt held");
        assert_eq!(verdict(Mods::NONE, 0xffe3), Verdict::Incomplete);
        assert_eq!(verdict(Mods::NONE, 0xfe03), Verdict::Incomplete, "AltGr");
        assert_eq!(verdict(Mods::NONE, XK_ESCAPE), Verdict::Cancel);
        assert_eq!(verdict(Mods::NONE, XK_BACKSPACE), Verdict::Clear);
        assert_eq!(verdict(CTRL, XK_ESCAPE), ok("CTRL+Escape"));
        assert_eq!(verdict(CTRL, XK_BACKSPACE), ok("CTRL+BackSpace"));
        // Cyrillic ф.
        assert_eq!(verdict(CTRL, 0x6c6), Verdict::Invalid(Reason::Unusable));
        let needs = Verdict::Invalid(Reason::NeedsModifier);
        assert_eq!(verdict(Mods::NONE, 0x61), needs);
        assert_eq!(verdict(SHIFT, 0x61), needs);
        assert_eq!(verdict(Mods::NONE, 0x20), needs);
        assert_eq!(verdict(Mods::NONE, 0xff0d), needs, "Return");
        assert_eq!(verdict(Mods::NONE, 0xff51), needs, "Left");
        assert_eq!(verdict(Mods::NONE, XK_PRINT), needs);
        assert_eq!(verdict(SHIFT, XK_ESCAPE), needs);
        assert_eq!(verdict(Mods::NONE, 0xffc6), ok("F9"));
        assert_eq!(verdict(SHIFT, 0xffc6), ok("SHIFT+F9"));
        assert_eq!(verdict(Mods::NONE, 0xff63), ok("Insert"));
        assert_eq!(verdict(Mods::NONE, 0xff13), ok("Pause"));
        assert_eq!(verdict(Mods::NONE, 0x1008ff14), ok("XF86AudioPlay"));
        assert_eq!(verdict(CTRL, 0x2c), ok("CTRL+comma"));
        assert_eq!(
            verdict(
                Mods {
                    logo: true,
                    ..Mods::NONE
                },
                0x20
            ),
            ok("LOGO+space")
        );
        let reserved = Verdict::Invalid(Reason::Reserved);
        assert_eq!(verdict(CTRL, 0x76), reserved, "Ctrl+V");
        assert_eq!(
            verdict(
                Mods {
                    shift: true,
                    ..CTRL
                },
                0x76
            ),
            reserved
        );
        // With Alt or Super still held from the hotkey, the app's own Ctrl+V
        // would be one of these.
        assert_eq!(verdict(CTRL_ALT, 0x76), reserved, "Ctrl+Alt+V");
        assert_eq!(
            verdict(Mods { logo: true, ..CTRL }, 0x76),
            reserved,
            "Ctrl+Super+V"
        );
        assert_eq!(verdict(ALT, 0x76), ok("ALT+v"));
        assert_eq!(verdict(SHIFT, 0xff63), reserved, "Shift+Insert");
        assert_eq!(verdict(CTRL, 0xff63), ok("CTRL+Insert"));
        assert_eq!(verdict(CTRL_ALT, 0xffbf), reserved, "Ctrl+Alt+F2");
        assert_eq!(verdict(CTRL_ALT, 0xffca), ok("CTRL+ALT+F13"));
        assert_eq!(verdict(CTRL_ALT, 0xffff), reserved, "Ctrl+Alt+Delete");
        assert_eq!(verdict(CTRL_ALT, XK_BACKSPACE), reserved);
        assert_eq!(verdict(ALT, XK_TAB), reserved);
        assert_eq!(verdict(ALT, 0xffc1), reserved, "Alt+F4");
        assert_eq!(verdict(CTRL, 0xffc1), ok("CTRL+F4"));
    }

    #[test]
    fn shows_held_modifiers() {
        assert_eq!(held_label(CTRL_ALT), "Ctrl+Alt+…");
        assert_eq!(held_label(Mods::NONE), "…");
    }
}
