//! The hotkeys as the app keeps them: the actions it binds through the
//! desktop's global shortcuts portal and the keys the desktop gave them,
//! pausing them, Esc while a dictation runs, and cancelling.
//!
//! In an X11 session the desktop has no settings for the app's shortcuts, so
//! the user records the keys on the Hotkeys page ([`Triggers`]), the app
//! grabs them itself and reports the keys it could not take.
//!
//! Nothing here touches GTK or the bus, so the tests can play the flows.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tw_platform::i18n::{n_, tr, tr_with};
use tw_platform::keys;
use tw_platform::shortcuts::{self, Binding, KeyProblem, NewBinding, ShortcutEvent, Trigger};

/// What a hotkey does. Each one is its own portal shortcut, all bound in one
/// session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Hybrid,
    PushToTalk,
    Toggle,
    /// Cancels the recording or the transcription that runs.
    Cancel,
    CopyLast,
    PasteLast,
}

impl Action {
    /// Every action, in the order the Hotkeys page lists them. All of them
    /// are bound together, so a new version that adds some shows the
    /// desktop's dialog once.
    pub const ALL: [Action; 6] = [
        Action::Hybrid,
        Action::PushToTalk,
        Action::Toggle,
        Action::Cancel,
        Action::CopyLast,
        Action::PasteLast,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Action::Hybrid => shortcuts::DICTATE,
            Action::PushToTalk => "push_to_talk",
            Action::Toggle => "toggle",
            Action::Cancel => "cancel",
            Action::CopyLast => "copy_last",
            Action::PasteLast => "paste_last",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.id() == id)
    }

    /// What the desktop's dialog and its settings call the shortcut.
    /// Hybrid keeps the text of the first version.
    fn description(self) -> &'static str {
        match self {
            Action::Hybrid => n_("Start and stop dictation"),
            Action::PushToTalk => n_("Dictate while held"),
            Action::Toggle => n_("Toggle dictation"),
            Action::Cancel => n_("Cancel dictation"),
            Action::CopyLast => n_("Copy last transcription"),
            Action::PasteLast => n_("Paste last transcription"),
        }
    }

    /// The row's title on the Hotkeys page, as on macOS.
    pub fn title(self) -> String {
        tr(match self {
            Action::Hybrid => n_("Hybrid"),
            Action::PushToTalk => n_("Push-to-Talk"),
            Action::Toggle => n_("Toggle"),
            Action::Cancel => n_("Cancel"),
            Action::CopyLast => n_("Copy last transcription shortcut"),
            Action::PasteLast => n_("Paste last transcription shortcut"),
        })
    }

    pub fn subtitle(self) -> String {
        tr(match self {
            Action::Hybrid => n_("Short press to toggle, hold to push-to-talk."),
            Action::PushToTalk => n_("Hold to record, release to stop."),
            Action::Toggle => n_("Press to start, press again to stop."),
            Action::Cancel => n_("Cancels the recording or the transcription that runs."),
            Action::CopyLast => n_("Copy your latest transcription to the clipboard."),
            Action::PasteLast => n_("Insert your latest transcription into the focused app."),
        })
    }

    /// How a dictation shortcut's presses start and stop a recording.
    pub fn trigger(self) -> Option<Trigger> {
        match self {
            Action::Hybrid => Some(Trigger::Hybrid),
            Action::PushToTalk => Some(Trigger::PushToTalk),
            Action::Toggle => Some(Trigger::Toggle),
            _ => None,
        }
    }

    /// Only Hybrid has a key at first, so that the first dialog takes no
    /// keys other apps use. The user gives the others keys in the dialog,
    /// on X11 on the Hotkeys page, or later.
    fn default_trigger(self) -> Option<&'static str> {
        (self == Action::Hybrid).then_some(shortcuts::DEFAULT_TRIGGER)
    }
}

/// The keys the user recorded for each action in an X11 session, as
/// triggers in the XDG shortcuts format (`CTRL+ALT+d`), in the order they
/// were added. Every action is in it; an empty list means no key. No trigger
/// is in two lists.
pub type Triggers = BTreeMap<Action, Vec<String>>;

/// The keys before the user recorded any: Hybrid's Ctrl+Alt+D.
pub fn default_triggers() -> Triggers {
    Action::ALL
        .into_iter()
        .map(|action| {
            let keys = action.default_trigger().map(str::to_owned);
            (action, keys.into_iter().collect())
        })
        .collect()
}

/// Reads the recorded keys from their setting,
/// [`tw_platform::settings::X11_HOTKEY_TRIGGERS`]: an object of action IDs,
/// each with a list of triggers or a single one. Without the setting, the
/// defaults. Unknown IDs and triggers that cannot be read are dropped, and
/// so is a trigger another action already has.
pub fn triggers_from_value(value: Option<&Value>) -> Triggers {
    let Some(object) = value.and_then(Value::as_object) else {
        return default_triggers();
    };
    let mut seen: Vec<String> = Vec::new();
    Action::ALL
        .into_iter()
        .map(|action| {
            let written: Vec<&str> = match object.get(action.id()) {
                Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
                Some(Value::String(trigger)) => vec![trigger.as_str()],
                _ => Vec::new(),
            };
            let mut keys = Vec::new();
            for trigger in written.into_iter().filter_map(keys::canonical) {
                if !seen.contains(&trigger) {
                    seen.push(trigger.clone());
                    keys.push(trigger);
                }
            }
            (action, keys)
        })
        .collect()
}

/// The recorded keys as their setting holds them: every action with its
/// list, also an empty one, so a key the user removed stays removed.
pub fn triggers_to_value(triggers: &Triggers) -> Value {
    Value::Object(
        Action::ALL
            .into_iter()
            .map(|action| {
                let keys = triggers.get(&action).cloned().unwrap_or_default();
                (action.id().to_owned(), json!(keys))
            })
            .collect(),
    )
}

/// `triggers` with `trigger` recorded for `action`, in place of `replacing`
/// if the action has that key, else added. A key another action has moves
/// from it, as on macOS; that action comes back with the new map. The key
/// the action already has changes nothing.
pub fn assign(
    triggers: &Triggers,
    action: Action,
    replacing: Option<&str>,
    trigger: &str,
) -> (Triggers, Option<Action>) {
    let mut triggers = triggers.clone();
    let list = triggers.entry(action).or_default();
    if list.iter().any(|t| t == trigger) {
        return (triggers, None);
    }
    match replacing.and_then(|old| list.iter().position(|t| t == old)) {
        Some(index) => list[index] = trigger.to_owned(),
        None => list.push(trigger.to_owned()),
    }
    let mut moved = None;
    for (other, keys) in triggers.iter_mut().filter(|(other, _)| **other != action) {
        if keys.iter().any(|t| t == trigger) {
            keys.retain(|t| t != trigger);
            moved = Some(*other);
        }
    }
    (triggers, moved)
}

/// `triggers` without `trigger` for `action`.
pub fn remove(triggers: &Triggers, action: Action, trigger: &str) -> Triggers {
    let mut triggers = triggers.clone();
    if let Some(keys) = triggers.get_mut(&action) {
        keys.retain(|t| t != trigger);
    }
    triggers
}

/// The shortcuts to bind for `actions`. With `triggers`, in an X11 session,
/// each gets the keys the user recorded; on the portal each suggests only
/// its default key, so the user's X11 keys are never offered to GNOME or KDE.
pub fn new_bindings(actions: &[Action], triggers: Option<&Triggers>) -> Vec<NewBinding> {
    actions
        .iter()
        .map(|action| NewBinding {
            id: action.id().to_owned(),
            description: tr(action.description()),
            triggers: match triggers {
                Some(triggers) => triggers.get(action).cloned().unwrap_or_default(),
                None => action
                    .default_trigger()
                    .map(str::to_owned)
                    .into_iter()
                    .collect(),
            },
        })
        .collect()
}

/// The ID of the one shortcut of the second session, which takes Esc while
/// a dictation runs on desktops other than GNOME and KDE Plasma.
pub const ESCAPE: &str = "escape";

/// The Esc session's shortcut.
pub fn escape_binding() -> NewBinding {
    NewBinding {
        id: ESCAPE.to_owned(),
        description: tr("Cancel dictation with Esc while it runs"),
        triggers: vec!["Escape".to_owned()],
    }
}

/// What the app remembers of the hotkeys between starts, in its state
/// folder. On the portal the keys themselves stay with the desktop; in an
/// X11 session the keys the user recorded are settings, see [`Triggers`],
/// and `keys` holds what was grabbed. The two keep separate files, see
/// [`stored_file`]: a list the user cut down in the desktop's dialog must
/// not limit what an X11 session grabs, and an X11 session, which binds
/// every action, must not make the portal show its dialog unasked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stored {
    /// The actions of the last session that bound, in order.
    pub bound: Vec<Action>,
    /// The actions the desktop's dialog has offered, added or not.
    pub offered: Vec<Action>,
    /// What the desktop showed last for each action's keys, by ID, so the
    /// keys show while the hotkeys are paused.
    pub keys: BTreeMap<String, String>,
}

/// The file in the state folder that keeps [`Stored`] for an X11 session
/// (`x11`) or for the portal.
pub fn stored_file(x11: bool) -> &'static str {
    if x11 {
        "hotkeys-x11.json"
    } else {
        "hotkeys.json"
    }
}

impl Stored {
    /// Reads what [`to_json`](Self::to_json) wrote. Unknown actions and
    /// fields of the wrong type are skipped; only text that is no JSON at
    /// all is an error.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        let value = serde_json::from_str::<Value>(text)?;
        let actions = |key: &str| -> Vec<Action> {
            value[key]
                .as_array()
                .map(|ids| {
                    ids.iter()
                        .filter_map(Value::as_str)
                        .filter_map(Action::from_id)
                        .collect()
                })
                .unwrap_or_default()
        };
        let keys = value["keys"]
            .as_object()
            .map(|keys| {
                keys.iter()
                    .filter_map(|(id, key)| Some((id.clone(), key.as_str()?.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            bound: actions("bound"),
            offered: actions("offered"),
            keys,
        })
    }

    /// The first version kept only a flag that its one shortcut was bound.
    pub fn from_first_version() -> Self {
        Self {
            bound: vec![Action::Hybrid],
            offered: vec![Action::Hybrid],
            keys: BTreeMap::new(),
        }
    }

    pub fn to_json(&self) -> String {
        let ids = |actions: &[Action]| actions.iter().map(|a| a.id()).collect::<Vec<_>>();
        json!({
            "bound": ids(&self.bound),
            "offered": ids(&self.offered),
            "keys": self.keys,
        })
        .to_string()
    }
}

/// Paste Last Transcription goes in once its keys are up. Pasting while the
/// shortcut's modifiers are still held would reach the app as, for example,
/// Ctrl+Alt+V, and the portal cannot lift keys that are physically down.
#[derive(Debug, Default)]
pub struct PasteOnRelease {
    armed: bool,
}

impl PasteOnRelease {
    /// True when the paste should go in now, after the release.
    pub fn on_event(&mut self, event: ShortcutEvent) -> bool {
        match event {
            ShortcutEvent::Pressed => {
                self.armed = true;
                false
            }
            ShortcutEvent::Released => std::mem::take(&mut self.armed),
        }
    }
}

/// How long the paste waits after the release, for modifiers that come up a
/// moment after the key, as on macOS.
pub const PASTE_AFTER_RELEASE: Duration = Duration::from_millis(150);

/// What the hotkey rows on Home and on the Hotkeys page say needs doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// All set, or a bind is under way that needs no answer from the user.
    None,
    /// The desktop shows its dialog for the hotkeys and waits for the user.
    Waiting,
    /// Nothing was ever bound.
    NotSetUp,
    /// The portal failed, with its error.
    Failed(String),
    /// The session lacks actions the user closed the desktop's dialog on.
    Missing,
    /// Bound, but no dictation hotkey has a key.
    NoKey,
    /// The same in an X11 session, where the user records the keys.
    NoRecordedKey,
    /// No dictation hotkey has a key, as another app holds one, which the
    /// text names (`Ctrl+Alt+D`). X11 only.
    Taken(String),
    /// Paused from the status menu, with the reason resuming failed, if it
    /// did.
    Paused(Option<String>),
}

impl Notice {
    /// Title, text and, if the row has one, the label of its button.
    pub fn texts(&self) -> (String, String, Option<String>) {
        match self {
            Notice::None => (String::new(), String::new(), None),
            Notice::NotSetUp => (
                tr("No hotkey"),
                tr("A hotkey still needs to be set before dictation can start."),
                Some(tr("Set Up")),
            ),
            Notice::Failed(error) => (
                tr("No hotkey"),
                tr_with("Not set: {error}", &[("error", error)]),
                Some(tr("Set Up")),
            ),
            Notice::Waiting => (
                tr("Hotkeys not set up yet"),
                tr("Confirm them in the desktop's dialog."),
                None,
            ),
            Notice::Missing => (
                tr("Some hotkeys are not set up"),
                tr("The desktop's dialog was closed before they were added."),
                Some(tr("Set Up")),
            ),
            Notice::NoKey => (
                tr("No hotkey"),
                tr("No key assigned. Assign one in the desktop's keyboard settings."),
                None,
            ),
            Notice::NoRecordedKey => (
                tr("No hotkey"),
                tr("No key assigned. Record one on the Hotkeys page."),
                None,
            ),
            Notice::Taken(keys) => (
                tr("Hotkey taken"),
                tr_with(
                    "Another app uses {keys}. Close it and try again, or choose another shortcut on the Hotkeys page.",
                    &[("keys", keys)],
                ),
                Some(tr("Try Again")),
            ),
            Notice::Paused(error) => (
                tr("Dictation hotkeys paused"),
                match error {
                    Some(error) => tr_with("Resuming failed: {error}", &[("error", error)]),
                    None => tr("The keys reach other apps until the hotkeys are resumed."),
                },
                Some(tr("Resume")),
            ),
        }
    }

    /// A step Home lists while it is open. Pausing is not a step: the
    /// status card shows it.
    pub fn is_step(&self) -> bool {
        !matches!(self, Notice::None | Notice::Paused(_))
    }
}

/// The hotkeys' state: what the desktop bound, and whether the session is
/// open, opening, paused or failed.
#[derive(Debug, Default)]
pub struct Hotkeys {
    stored: Stored,
    /// The session is open with the stored list.
    open: bool,
    /// A bind is under way; the desktop may show its dialog.
    binding: bool,
    /// The bind under way waits for the user in the desktop's dialog.
    waiting: bool,
    /// Counts the binds, so that a late check concerns only its own.
    binds: u64,
    paused: bool,
    error: Option<String>,
    /// The user closed the desktop's dialog, and no other list could bind
    /// instead, so the session stays closed until "Set Up".
    declined: bool,
    /// The desktop can show its settings for the session's shortcuts.
    configurable: bool,
    /// The keys the user recorded, in an X11 session, where the app takes
    /// them itself and the desktop shows no dialog; `None` on the portal.
    triggers: Option<Triggers>,
    /// The recorded keys the last bind could not grab: action, trigger and
    /// why.
    problems: Vec<(Action, String, KeyProblem)>,
}

impl Hotkeys {
    /// `triggers` are the recorded keys in an X11 session, `None` where the
    /// portal's desktop assigns the keys.
    pub fn new(stored: Stored, paused: bool, triggers: Option<Triggers>) -> Self {
        Self {
            stored,
            paused,
            triggers,
            ..Self::default()
        }
    }

    /// The user records the keys on the Hotkeys page: an X11 session.
    pub fn records_keys(&self) -> bool {
        self.triggers.is_some()
    }

    /// The recorded keys, in an X11 session.
    pub fn triggers(&self) -> Option<&Triggers> {
        self.triggers.as_ref()
    }

    /// The user recorded or removed keys; the next bind grabs them.
    pub fn set_triggers(&mut self, triggers: Triggers) {
        if self.triggers.is_some() {
            self.triggers = Some(triggers);
        }
    }

    /// The shortcuts to bind for `list`.
    pub fn new_bindings(&self, list: &[Action]) -> Vec<NewBinding> {
        new_bindings(list, self.triggers.as_ref())
    }

    /// The keys the session that bound could not grab, as
    /// [`tw_platform::shortcuts::ShortcutSession::problems`] reports them.
    pub fn take_problems(&mut self, problems: &[(String, String, KeyProblem)]) {
        self.problems = problems
            .iter()
            .filter_map(|(id, trigger, problem)| {
                Some((Action::from_id(id)?, trigger.clone(), *problem))
            })
            .collect();
    }

    /// Why the action's recorded key `trigger` has no grab, if it has none.
    pub fn problem(&self, action: Action, trigger: &str) -> Option<KeyProblem> {
        self.problems
            .iter()
            .find(|(a, t, _)| *a == action && t == trigger)
            .map(|(_, _, problem)| *problem)
    }

    pub fn stored(&self) -> &Stored {
        &self.stored
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn is_binding(&self) -> bool {
        self.binding
    }

    /// Why the last bind failed, until the next one begins.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// The desktop has shown that it has settings for the session's
    /// shortcuts; this stays known during a pause.
    pub fn configurable(&self) -> bool {
        self.configurable
    }

    pub fn can_configure(&self) -> bool {
        self.open && self.configurable && !self.binding
    }

    /// Pausing and resuming need a session to close or a list to bind again.
    /// Pausing waits while a recording runs: closing the session would lose
    /// the release of a held push-to-talk key, and the recording would go on.
    pub fn can_pause(&self, recording: bool) -> bool {
        if self.binding {
            return false;
        }
        if self.paused {
            self.records_keys() || !self.stored.bound.is_empty()
        } else {
            self.open && !recording
        }
    }

    /// What to bind at startup, if anything. A list that misses actions of
    /// this version binds all of them, which shows the desktop's dialog;
    /// once the dialog offered them, the last list that bound counts, so a
    /// closed dialog does not come back at every start. Nothing ever bound
    /// waits for "Set Up" on the portal, whose dialog must not appear
    /// unasked; an X11 session shows none and always binds every action.
    pub fn startup_list(&self) -> Option<Vec<Action>> {
        if self.paused {
            return None;
        }
        if self.records_keys() {
            return Some(Action::ALL.to_vec());
        }
        if self.stored.bound.is_empty() {
            return None;
        }
        let offered_all = Action::ALL.iter().all(|a| self.stored.offered.contains(a));
        Some(if offered_all {
            self.stored.bound.clone()
        } else {
            Action::ALL.to_vec()
        })
    }

    /// The list that "Set Up" binds: every action.
    pub fn setup_list(&self) -> Vec<Action> {
        Action::ALL.to_vec()
    }

    /// The list that resuming binds: the one that was paused, without a
    /// dialog. An X11 session binds every action, whatever list was stored.
    pub fn resume_list(&self) -> Vec<Action> {
        if self.records_keys() {
            Action::ALL.to_vec()
        } else {
            self.stored.bound.clone()
        }
    }

    /// A bind of `list` starts; the old session, if any, is closed first.
    /// The desktop asks the user about the actions the last list that bound
    /// lacked. Returns the bind's number for [`Hotkeys::still_binding`].
    pub fn begin_bind(&mut self, list: &[Action]) -> u64 {
        self.binding = true;
        // An X11 session shows no dialog.
        self.waiting = !self.records_keys() && list.iter().any(|a| !self.stored.bound.contains(a));
        self.binds += 1;
        self.open = false;
        self.error = None;
        self.declined = false;
        self.problems.clear();
        self.binds
    }

    /// The bind with this number still runs a while after it began, so the
    /// desktop waits for the user, even for actions the app bound before,
    /// as after the user removed them in the desktop's settings. True when
    /// that is news. Never in an X11 session, which shows no dialog.
    pub fn still_binding(&mut self, bind: u64) -> bool {
        let news = self.binding && self.binds == bind && !self.waiting && !self.records_keys();
        self.waiting |= news;
        news
    }

    /// `list` bound in a new session, and the desktop answered with
    /// `bindings`. Ends a pause.
    pub fn bound(&mut self, list: &[Action], bindings: &[Binding], configurable: bool) {
        self.stored.bound = list.to_vec();
        self.offer(list);
        self.take_keys(bindings);
        self.open = true;
        self.binding = false;
        self.waiting = false;
        self.paused = false;
        self.configurable = configurable;
    }

    /// The user closed the desktop's dialog for `list`. On GNOME the session
    /// then has no shortcuts at all; returns the last list that bound, which
    /// binds again without a dialog, if there is one.
    pub fn declined(&mut self, list: &[Action]) -> Option<Vec<Action>> {
        self.offer(list);
        let fallback = self.stored.bound.clone();
        self.waiting = false;
        if fallback.is_empty() || fallback == list {
            self.binding = false;
            self.declined = true;
            return None;
        }
        // The fallback binds without a dialog.
        self.binds += 1;
        Some(fallback)
    }

    pub fn failed(&mut self, error: String) {
        self.binding = false;
        self.waiting = false;
        self.open = false;
        self.error = Some(error);
    }

    /// The desktop reports the keys again, after a change in its settings or
    /// when the app lists them.
    pub fn changed(&mut self, bindings: &[Binding]) {
        if self.open {
            self.take_keys(bindings);
        }
    }

    /// The session closed for a pause; the keys reach other apps again.
    pub fn pause(&mut self) {
        self.open = false;
        self.paused = true;
        self.problems.clear();
    }

    fn offer(&mut self, list: &[Action]) {
        for action in list {
            if !self.stored.offered.contains(action) {
                self.stored.offered.push(*action);
            }
        }
    }

    /// The desktop always names every shortcut of the session, but GNOME
    /// leaves out those without a key, so a missing one has none.
    fn take_keys(&mut self, bindings: &[Binding]) {
        self.stored.keys = self
            .stored
            .bound
            .iter()
            .map(|action| {
                let key = bindings
                    .iter()
                    .find(|b| b.id == action.id())
                    .map(|b| b.trigger_description.clone())
                    .unwrap_or_default();
                (action.id().to_owned(), key)
            })
            .collect();
    }

    /// The session has the action, or had it before the pause.
    pub fn has(&self, action: Action) -> bool {
        (self.open || self.paused) && self.stored.bound.contains(&action)
    }

    /// The action's keys, readable, one by one: those the desktop gave it or
    /// the app grabbed. While paused in an X11 session, the recorded ones,
    /// which resuming grabs.
    pub fn keys(&self, action: Action) -> Vec<String> {
        if !self.has(action) {
            return Vec::new();
        }
        if self.paused
            && let Some(triggers) = &self.triggers
        {
            return triggers
                .get(&action)
                .into_iter()
                .flatten()
                .filter_map(|trigger| shortcuts::trigger_label(trigger))
                .collect();
        }
        self.stored
            .keys
            .get(action.id())
            .map(|description| shortcuts::trigger_keys(description))
            .unwrap_or_default()
    }

    /// The key to name for dictating, as in "Press Ctrl+Alt+D": Hybrid's
    /// first key, else Toggle's, else Push-to-Talk's. Empty without one.
    pub fn dictation_key(&self) -> String {
        [Action::Hybrid, Action::Toggle, Action::PushToTalk]
            .into_iter()
            .find_map(|action| self.keys(action).into_iter().next())
            .unwrap_or_default()
    }

    pub fn notice(&self) -> Notice {
        if self.paused {
            // A failed resume says why until the next attempt.
            Notice::Paused(self.error.clone())
        } else if self.binding {
            if self.waiting {
                Notice::Waiting
            } else {
                Notice::None
            }
        } else if let Some(error) = &self.error {
            Notice::Failed(error.clone())
        } else if !self.open {
            if self.stored.bound.is_empty() || self.declined {
                Notice::NotSetUp
            } else {
                // Starting: the stored list binds in a moment.
                Notice::None
            }
        } else if Action::ALL.iter().any(|a| !self.stored.bound.contains(a)) {
            Notice::Missing
        } else if self.dictation_key().is_empty() {
            if let Some(keys) = self.taken_dictation_key() {
                Notice::Taken(keys)
            } else if self.records_keys() {
                Notice::NoRecordedKey
            } else {
                Notice::NoKey
            }
        } else {
            Notice::None
        }
    }

    /// The first recorded dictation key that another app holds, readable.
    fn taken_dictation_key(&self) -> Option<String> {
        self.problems
            .iter()
            .find(|(action, _, problem)| {
                action.trigger().is_some() && *problem == KeyProblem::Taken
            })
            .and_then(|(_, trigger, _)| shortcuts::trigger_label(trigger))
    }

    /// No hotkey can start a dictation now, so Home does not invite the
    /// user to press one. Pausing is shown on its own.
    pub fn blocks_dictation(&self) -> bool {
        match self.notice() {
            Notice::NotSetUp
            | Notice::Failed(_)
            | Notice::NoKey
            | Notice::NoRecordedKey
            | Notice::Taken(_) => true,
            // The old session closed before the bind that waits.
            Notice::Waiting => true,
            // The list that bound again may have no key either.
            Notice::Missing => self.dictation_key().is_empty(),
            Notice::None | Notice::Paused(_) => false,
        }
    }

    /// What a row on the Hotkeys page shows next to the action: its keys,
    /// or why it has none. In an X11 session, the recorded keys, each with
    /// what kept the app from grabbing it.
    pub fn row(&self, action: Action) -> Row {
        if let Some(triggers) = &self.triggers {
            let keys: Vec<RowKey> = triggers
                .get(&action)
                .into_iter()
                .flatten()
                .map(|trigger| RowKey {
                    label: shortcuts::trigger_label(trigger).unwrap_or_else(|| trigger.clone()),
                    trigger: Some(trigger.clone()),
                    problem: self.problem(action, trigger),
                })
                .collect();
            let missing = if keys.is_empty() {
                tr("No key")
            } else {
                String::new()
            };
            return Row {
                keys,
                missing,
                recordable: true,
            };
        }
        let keys: Vec<RowKey> = self
            .keys(action)
            .into_iter()
            .map(|label| RowKey {
                label,
                trigger: None,
                problem: None,
            })
            .collect();
        let missing = if !keys.is_empty() {
            String::new()
        } else if self.has(action) {
            tr("No key")
        } else {
            tr("Not set up")
        };
        Row {
            keys,
            missing,
            recordable: false,
        }
    }
}

/// A key in a row of the Hotkeys page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowKey {
    /// The key as shown, such as `Ctrl+Alt+D`.
    pub label: String,
    /// The recorded trigger, in an X11 session.
    pub trigger: Option<String>,
    /// Why the app could not grab it, in an X11 session.
    pub problem: Option<KeyProblem>,
}

impl RowKey {
    /// What the row says about the key's problem, if it has one.
    pub fn problem_text(&self) -> Option<String> {
        Some(match self.problem? {
            KeyProblem::Taken => tr("Taken by another app"),
            KeyProblem::NotInLayout => tr("Not in this keyboard layout"),
            KeyProblem::Unknown => tr("Could not be set"),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub keys: Vec<RowKey>,
    /// Shown instead of keys, such as "No key".
    pub missing: String,
    /// The user records the keys here: an X11 session.
    pub recordable: bool,
}

/// What Esc does while a dictation runs, as on macOS, under its key there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CancellationBehavior {
    /// A second Esc within [`CONFIRMATION_WINDOW`] cancels.
    #[default]
    DoubleEscape,
    SingleEscape,
    /// One Esc cancels without the "Cancelled" banner.
    Instant,
    /// Esc never cancels and reaches the app in front.
    Disabled,
}

impl CancellationBehavior {
    pub const ALL: [CancellationBehavior; 4] = [
        CancellationBehavior::DoubleEscape,
        CancellationBehavior::SingleEscape,
        CancellationBehavior::Instant,
        CancellationBehavior::Disabled,
    ];

    /// The saved value; an unknown one gives the default.
    pub fn from_value(value: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|b| Some(b.value()) == value)
            .unwrap_or_default()
    }

    pub fn value(self) -> &'static str {
        match self {
            CancellationBehavior::DoubleEscape => "doubleEscape",
            CancellationBehavior::SingleEscape => "singleEscape",
            CancellationBehavior::Instant => "instant",
            CancellationBehavior::Disabled => "disabled",
        }
    }

    pub fn title(self) -> String {
        tr(match self {
            CancellationBehavior::DoubleEscape => n_("Double"),
            CancellationBehavior::SingleEscape => n_("Single"),
            CancellationBehavior::Instant => n_("Instant"),
            CancellationBehavior::Disabled => n_("Disabled"),
        })
    }

    /// The "Cancelled" banner shows after a cancel. The Cancel hotkey
    /// follows this too.
    pub fn shows_banner(self) -> bool {
        self != CancellationBehavior::Instant
    }

    /// Esc is taken from other apps while a dictation runs.
    pub fn takes_escape(self) -> bool {
        self != CancellationBehavior::Disabled
    }
}

/// How long the first Esc waits for the second, as on macOS.
pub const CONFIRMATION_WINDOW: Duration = Duration::from_secs(3);
/// How long "Cancelled" shows, as on macOS.
pub const CANCELLED_FEEDBACK: Duration = Duration::from_millis(1500);

/// What can be cancelled now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancelTarget {
    Recording,
    Transcription,
}

impl CancelTarget {
    /// The text the indicator shows after the first of two Esc presses.
    pub fn warning(self) -> String {
        match self {
            CancelTarget::Recording => tr("Press Esc again to cancel recording"),
            CancelTarget::Transcription => tr("Press Esc again to cancel transcription"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscapeOutcome {
    Cancel,
    /// Shows the warning for the target; the next Esc in time cancels.
    Warn(CancelTarget),
    Ignore,
}

/// Counts Esc presses for [`CancellationBehavior::DoubleEscape`].
#[derive(Debug, Default)]
pub struct EscapeConfirmation {
    armed: Option<(CancelTarget, Instant)>,
}

impl EscapeConfirmation {
    pub fn on_escape(
        &mut self,
        behavior: CancellationBehavior,
        target: Option<CancelTarget>,
        now: Instant,
    ) -> EscapeOutcome {
        let armed = self.armed.take();
        let Some(target) = target.filter(|_| behavior.takes_escape()) else {
            return EscapeOutcome::Ignore;
        };
        if behavior != CancellationBehavior::DoubleEscape {
            return EscapeOutcome::Cancel;
        }
        match armed {
            Some((armed, at))
                if armed == target && now.duration_since(at) < CONFIRMATION_WINDOW =>
            {
                EscapeOutcome::Cancel
            }
            _ => {
                self.armed = Some((target, now));
                EscapeOutcome::Warn(target)
            }
        }
    }

    /// The target of a warning that still shows. It lasts the confirmation
    /// window and only while its target runs.
    pub fn warning(&self, target: Option<CancelTarget>, now: Instant) -> Option<CancelTarget> {
        let (armed, at) = self.armed?;
        (Some(armed) == target && now.duration_since(at) < CONFIRMATION_WINDOW).then_some(armed)
    }

    pub fn clear(&mut self) {
        self.armed = None;
    }
}

/// Numbers the dictations, so that a transcription that comes back after
/// its dictation was cancelled is dropped. A cancelled dictation is over at
/// once, also for the engine setup; the plugin finishes the transcription
/// in the background, and the next one waits for it.
#[derive(Debug, Default)]
pub struct Runs {
    last: u64,
    running: Option<u64>,
}

impl Runs {
    /// A recording starts; returns its number.
    pub fn begin(&mut self) -> u64 {
        self.last += 1;
        self.running = Some(self.last);
        self.last
    }

    /// A recording or its transcription runs and can still be cancelled.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Dictation `run` has not been cancelled, and its text is not back.
    pub fn is_current(&self, run: u64) -> bool {
        self.running == Some(run)
    }

    /// Cancels the dictation that runs. True if one ran: it is over now,
    /// and the setup hears so.
    pub fn cancel(&mut self) -> bool {
        self.running.take().is_some()
    }

    /// The transcription of dictation `run` is back. True if it still counts:
    /// the text goes in and the setup hears that the dictation ended. From
    /// here on it can no longer be cancelled.
    pub fn finish(&mut self, run: u64) -> bool {
        self.running.take_if(|r| *r == run).is_some()
    }
}

/// How Esc reaches the app while a dictation runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscapeRoute {
    /// The GNOME Shell extension takes it.
    Extension,
    /// KDE Plasma's KGlobalAccel, in a component of the app's own. See
    /// [`crate::kglobalaccel`].
    KGlobalAccel,
    /// A second portal session binds only Esc. GNOME stores exactly the list
    /// a session binds, so this would make it forget the other hotkeys, and
    /// KDE Plasma 6.0.5 to 6.7.3 deletes them. In an X11 session the second
    /// session is the app's own grab of Esc, which also hears Esc while a
    /// held hotkey's grab takes every key.
    Portal,
    /// GNOME Shell's Wayland session without the extension, or no portal.
    None,
}

/// What the desktop offers for taking Esc.
#[derive(Clone, Copy, Debug, Default)]
pub struct EscapeMeans {
    /// An X11 session, where the app grabs the keys itself.
    pub x11: bool,
    /// The desktop runs GNOME Shell, see [`gnome_shell`].
    pub gnome_shell: bool,
    /// The GNOME Shell extension runs and can take Esc.
    pub extension: bool,
    /// Someone owns `org.kde.kglobalaccel` on the session bus.
    pub kglobalaccel: bool,
    /// The app reaches the portals.
    pub portal: bool,
}

/// Whether `XDG_CURRENT_DESKTOP` names a GNOME Shell session. GNOME Shell
/// stores exactly the shortcuts a session binds, per app, so a second
/// session for Esc would make it forget the others; there Esc goes only
/// through the extension.
///
/// Every GNOME Shell session lists GNOME, often after the distribution's
/// name: `GNOME`, `ubuntu:GNOME`, `pop:GNOME`, `GNOME-Classic:GNOME`. Some
/// desktops without GNOME Shell list GNOME as well, so that apps fall back
/// to its settings: Budgie, GNOME Flashback and Phosh. They can get Esc
/// from a second portal session. An unknown desktop that lists GNOME counts
/// as GNOME Shell, since a second session would cost the hotkeys there,
/// while the other way round costs only Esc.
pub fn gnome_shell(desktops: &str) -> bool {
    const NOT_SHELL: [&str; 5] = ["Budgie", "GNOME-Flashback", "Phosh", "Pantheon", "Unity"];
    let has = |name: &str| {
        desktops
            .split(':')
            .any(|d| d.trim().eq_ignore_ascii_case(name))
    };
    has("GNOME") && !NOT_SHELL.into_iter().any(has)
}

impl EscapeRoute {
    /// The first that works of the extension, KGlobalAccel and a portal
    /// session. GNOME Shell takes Esc only through the extension. An X11 session,
    /// GNOME on Xorg and Plasma on X11 included, always grabs Esc itself:
    /// while a held push-to-talk key's grab is active, X sends every key to
    /// the app, so neither the extension nor KGlobalAccel would hear Esc.
    pub fn new(means: EscapeMeans) -> Self {
        if means.x11 {
            if means.portal {
                EscapeRoute::Portal
            } else {
                EscapeRoute::None
            }
        } else if means.extension {
            EscapeRoute::Extension
        } else if means.gnome_shell {
            EscapeRoute::None
        } else if means.kglobalaccel {
            EscapeRoute::KGlobalAccel
        } else if means.portal {
            EscapeRoute::Portal
        } else {
            EscapeRoute::None
        }
    }
}

/// What to tell KGlobalAccel next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrabStep {
    /// Take Esc; the answer comes back with this number.
    Grab(u64),
    /// Give Esc back and remove the shortcut.
    Release,
    Nothing,
}

/// How KGlobalAccel answered a grab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrabAnswer {
    Taken,
    /// Another global shortcut has Esc.
    Refused,
    /// The call failed.
    Failed,
}

/// Esc through KGlobalAccel while a dictation runs. The calls go out in
/// order on one connection, so the daemon ends up as the last one says; this
/// remembers what was asked last and what went wrong.
#[derive(Debug, Default)]
pub struct EscapeGrab {
    held: bool,
    /// Counts the grabs, so that the answer to an earlier one is ignored.
    grabs: u64,
    /// The last grab did not take Esc. It is not tried again until Esc is no
    /// longer wanted, so one dictation does not ask over and over.
    failed: bool,
    /// Another shortcut had Esc at the last answer; Advanced says so.
    refused: bool,
}

impl EscapeGrab {
    /// The app wants Esc now, or no longer.
    pub fn want(&mut self, wanted: bool) -> GrabStep {
        if !wanted {
            self.failed = false;
            if !self.held {
                return GrabStep::Nothing;
            }
            self.held = false;
            return GrabStep::Release;
        }
        if self.held || self.failed {
            return GrabStep::Nothing;
        }
        self.held = true;
        self.grabs += 1;
        GrabStep::Grab(self.grabs)
    }

    /// KGlobalAccel answered grab `grab`. A grab that did not take Esc is
    /// released, which removes the shortcut it left without a key.
    pub fn answered(&mut self, grab: u64, answer: GrabAnswer) -> GrabStep {
        if !self.held || grab != self.grabs {
            return GrabStep::Nothing;
        }
        self.refused = answer == GrabAnswer::Refused;
        if answer == GrabAnswer::Taken {
            return GrabStep::Nothing;
        }
        self.held = false;
        self.failed = true;
        GrabStep::Release
    }

    /// Another shortcut had Esc when the app last asked.
    pub fn refused(&self) -> bool {
        self.refused
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding(id: &str, trigger: &str) -> Binding {
        Binding {
            id: id.to_owned(),
            trigger_description: trigger.to_owned(),
        }
    }

    fn all_bound() -> Vec<Binding> {
        vec![
            binding("dictate", "Press <Control><Alt>d"),
            binding("push_to_talk", ""),
            binding("toggle", "Press <Control><Alt>t or Pause"),
            binding("cancel", ""),
            binding("copy_last", ""),
            binding("paste_last", ""),
        ]
    }

    #[test]
    fn ids_stay_and_only_hybrid_suggests_a_key() {
        assert_eq!(Action::Hybrid.id(), "dictate");
        for action in Action::ALL {
            assert_eq!(Action::from_id(action.id()), Some(action));
        }
        assert_eq!(Action::from_id("escape"), None);
        let new = new_bindings(&Action::ALL, None);
        assert_eq!(new.len(), 6);
        assert_eq!(new[0].triggers, ["CTRL+ALT+d"]);
        assert_eq!(new[0].description, "Start and stop dictation");
        assert!(new[1..].iter().all(|n| n.triggers.is_empty()));
    }

    #[test]
    fn paste_last_waits_for_the_release() {
        use ShortcutEvent::{Pressed, Released};
        let mut paste = PasteOnRelease::default();
        // A tap, and a long hold: GNOME's repeats are filtered before.
        assert!(!paste.on_event(Pressed));
        assert!(paste.on_event(Released));
        assert!(!paste.on_event(Pressed));
        assert!(paste.on_event(Released));
        // A release without its press, such as after resuming, does nothing.
        assert!(!paste.on_event(Released));
    }

    #[test]
    fn a_new_user_sets_up_every_action() {
        let mut hotkeys = Hotkeys::new(Stored::default(), false, None);
        assert_eq!(hotkeys.startup_list(), None);
        assert_eq!(hotkeys.notice(), Notice::NotSetUp);
        assert!(hotkeys.blocks_dictation());
        assert!(!hotkeys.can_pause(false));

        // The desktop asks about every action.
        hotkeys.begin_bind(&hotkeys.setup_list());
        assert_eq!(hotkeys.notice(), Notice::Waiting);
        assert!(hotkeys.notice().is_step());
        assert!(hotkeys.blocks_dictation());
        let (title, text, button) = hotkeys.notice().texts();
        assert_eq!(title, "Hotkeys not set up yet");
        assert_eq!(text, "Confirm them in the desktop's dialog.");
        assert_eq!(button, None);
        hotkeys.bound(&hotkeys.setup_list(), &all_bound(), true);
        assert_eq!(hotkeys.notice(), Notice::None);
        assert_eq!(hotkeys.dictation_key(), "Ctrl+Alt+D");
        assert_eq!(hotkeys.keys(Action::Toggle), ["Ctrl+Alt+T", "Pause"]);
        assert_eq!(
            hotkeys.row(Action::Cancel),
            Row {
                keys: vec![],
                missing: "No key".into(),
                recordable: false,
            }
        );
        let toggle = hotkeys.row(Action::Toggle);
        assert_eq!(toggle.keys[1].label, "Pause");
        assert_eq!(toggle.keys[1].trigger, None);
        assert!(hotkeys.can_configure());
        assert!(hotkeys.can_pause(false));
        // Not while a recording runs; a held key's release would be lost.
        assert!(!hotkeys.can_pause(true));
        // The next start binds the same list, without a dialog.
        assert_eq!(hotkeys.startup_list(), Some(Action::ALL.to_vec()));
    }

    #[test]
    fn closing_the_first_dialog_leaves_the_hotkeys_not_set_up() {
        let mut hotkeys = Hotkeys::new(Stored::default(), false, None);
        hotkeys.begin_bind(&Action::ALL);
        assert_eq!(hotkeys.declined(&Action::ALL), None);
        assert_eq!(hotkeys.notice(), Notice::NotSetUp);
        assert!(!hotkeys.is_binding());
        // No dialog at the next start; "Set Up" shows it again.
        assert_eq!(hotkeys.startup_list(), None);
    }

    #[test]
    fn the_first_version_binds_every_action_once() {
        let mut hotkeys = Hotkeys::new(Stored::from_first_version(), false, None);
        // The new actions bind with the old one: GNOME shows its dialog
        // for all of them, KDE for the new ones.
        assert_eq!(hotkeys.startup_list(), Some(Action::ALL.to_vec()));

        // KDE: closing the dialog binds the new ones without keys.
        let mut kde = Hotkeys::new(Stored::from_first_version(), false, None);
        kde.begin_bind(&Action::ALL);
        let mut bindings = all_bound();
        bindings[2].trigger_description.clear();
        kde.bound(&Action::ALL, &bindings, true);
        assert_eq!(kde.notice(), Notice::None);
        assert_eq!(kde.row(Action::Toggle).missing, "No key");

        // GNOME: closing it leaves the session without shortcuts, so the
        // old list binds again at once, without a dialog.
        let bind = hotkeys.begin_bind(&Action::ALL);
        assert_eq!(hotkeys.notice(), Notice::Waiting);
        let fallback = hotkeys.declined(&Action::ALL);
        assert_eq!(fallback, Some(vec![Action::Hybrid]));
        assert!(hotkeys.is_binding());
        assert_eq!(hotkeys.notice(), Notice::None);
        // A late check of the first bind does not concern the fallback.
        assert!(!hotkeys.still_binding(bind));
        assert_eq!(hotkeys.notice(), Notice::None);
        hotkeys.bound(
            &[Action::Hybrid],
            &[binding("dictate", "Press <Control><Alt>d")],
            true,
        );
        assert_eq!(hotkeys.notice(), Notice::Missing);
        assert!(!hotkeys.blocks_dictation());
        assert!(hotkeys.notice().is_step());
        assert_eq!(hotkeys.dictation_key(), "Ctrl+Alt+D");
        assert_eq!(hotkeys.row(Action::Toggle).missing, "Not set up");
        // The dialog does not come back at every start; "Set Up" brings it.
        assert_eq!(hotkeys.startup_list(), Some(vec![Action::Hybrid]));
        assert_eq!(hotkeys.setup_list(), Action::ALL.to_vec());
    }

    #[test]
    fn pausing_keeps_the_keys_and_resumes_the_same_list() {
        let mut hotkeys = Hotkeys::new(Stored::default(), false, None);
        hotkeys.begin_bind(&Action::ALL);
        hotkeys.bound(&Action::ALL, &all_bound(), true);
        hotkeys.pause();
        assert!(hotkeys.is_paused());
        assert_eq!(hotkeys.notice(), Notice::Paused(None));
        assert!(!hotkeys.notice().is_step());
        assert!(!hotkeys.can_configure());
        assert!(hotkeys.can_pause(false), "resuming is possible");
        assert!(hotkeys.can_pause(true), "also while recording");
        assert_eq!(hotkeys.dictation_key(), "Ctrl+Alt+D");
        assert_eq!(hotkeys.resume_list(), Action::ALL.to_vec());

        // Paused across a restart: nothing binds until the user resumes.
        let restarted = Hotkeys::new(hotkeys.stored().clone(), true, None);
        assert_eq!(restarted.startup_list(), None);
        assert_eq!(restarted.notice(), Notice::Paused(None));
        assert_eq!(restarted.dictation_key(), "Ctrl+Alt+D");

        hotkeys.begin_bind(&hotkeys.resume_list());
        hotkeys.bound(&hotkeys.resume_list(), &all_bound(), true);
        assert!(!hotkeys.is_paused());
        assert_eq!(hotkeys.notice(), Notice::None);
    }

    #[test]
    fn gnome_names_only_shortcuts_with_a_key() {
        // GNOME's answer after "Add" with five shortcuts still disabled.
        let mut hotkeys = Hotkeys::new(Stored::from_first_version(), false, None);
        hotkeys.begin_bind(&Action::ALL);
        hotkeys.bound(
            &Action::ALL,
            &[binding("dictate", "Press <Control><Alt>y")],
            true,
        );
        assert_eq!(hotkeys.notice(), Notice::None);
        assert_eq!(hotkeys.dictation_key(), "Ctrl+Alt+Y");
        assert_eq!(hotkeys.row(Action::Toggle).missing, "No key");
        assert_eq!(hotkeys.startup_list(), Some(Action::ALL.to_vec()));
    }

    #[test]
    fn a_bind_that_takes_a_while_waits_for_the_dialog() {
        // The app bound every action before, but the desktop no longer has
        // them, so it asks again at the start.
        let mut hotkeys = Hotkeys::new(Stored::default(), false, None);
        hotkeys.begin_bind(&Action::ALL);
        hotkeys.bound(&Action::ALL, &all_bound(), true);
        let list = hotkeys.startup_list().unwrap_or_default();
        let bind = hotkeys.begin_bind(&list);
        assert_eq!(hotkeys.notice(), Notice::None, "most binds need no dialog");
        assert!(hotkeys.still_binding(bind));
        assert_eq!(hotkeys.notice(), Notice::Waiting);
        assert!(!hotkeys.still_binding(bind), "no news the second time");
        hotkeys.bound(&list, &all_bound(), true);
        assert_eq!(hotkeys.notice(), Notice::None);
        // A check that comes after the bind, or for an older one, changes nothing.
        assert!(!hotkeys.still_binding(bind));
        let older = hotkeys.begin_bind(&list);
        let newer = hotkeys.begin_bind(&list);
        assert!(!hotkeys.still_binding(older));
        assert!(hotkeys.still_binding(newer));
        hotkeys.failed("no portal".into());
        assert_eq!(hotkeys.notice(), Notice::Failed("no portal".into()));
    }

    #[test]
    fn a_declined_startup_bind_offers_set_up_again() {
        // The stored list itself brought the dialog back, and the user
        // closed it: there is nothing else to bind.
        let mut hotkeys = Hotkeys::new(Stored::from_first_version(), false, None);
        hotkeys.begin_bind(&Action::ALL);
        hotkeys.bound(&Action::ALL, &all_bound(), true);
        hotkeys.begin_bind(&Action::ALL);
        assert_eq!(hotkeys.declined(&Action::ALL), None);
        assert_eq!(hotkeys.notice(), Notice::NotSetUp);
        assert!(hotkeys.blocks_dictation());
        let (_, _, button) = hotkeys.notice().texts();
        assert_eq!(button.as_deref(), Some("Set Up"));
        // "Set Up" starts over.
        hotkeys.begin_bind(&hotkeys.setup_list());
        assert_eq!(hotkeys.notice(), Notice::None);
        hotkeys.bound(&Action::ALL, &all_bound(), true);
        assert_eq!(hotkeys.notice(), Notice::None);
    }

    #[test]
    fn a_failed_resume_says_why() {
        let mut hotkeys = Hotkeys::new(Stored::default(), false, None);
        hotkeys.begin_bind(&Action::ALL);
        hotkeys.bound(&Action::ALL, &all_bound(), true);
        hotkeys.pause();
        hotkeys.begin_bind(&hotkeys.resume_list());
        hotkeys.failed("no portal".into());
        assert!(hotkeys.is_paused());
        assert_eq!(hotkeys.notice(), Notice::Paused(Some("no portal".into())));
        let (title, text, button) = hotkeys.notice().texts();
        assert_eq!(title, "Dictation hotkeys paused");
        assert_eq!(text, "Resuming failed: no portal");
        assert_eq!(button.as_deref(), Some("Resume"));
        // The next attempt clears it.
        hotkeys.begin_bind(&hotkeys.resume_list());
        assert_eq!(hotkeys.notice(), Notice::Paused(None));
    }

    #[test]
    fn a_fallback_without_a_dictation_key_blocks_dictation() {
        let mut hotkeys = Hotkeys::new(Stored::from_first_version(), false, None);
        hotkeys.begin_bind(&Action::ALL);
        hotkeys.declined(&Action::ALL);
        hotkeys.bound(&[Action::Hybrid], &[binding("dictate", "")], true);
        assert_eq!(hotkeys.notice(), Notice::Missing);
        assert!(hotkeys.blocks_dictation());
        assert_eq!(hotkeys.dictation_key(), "");
    }

    #[test]
    fn follows_changes_from_the_desktop() {
        let mut hotkeys = Hotkeys::new(Stored::default(), false, None);
        hotkeys.begin_bind(&Action::ALL);
        hotkeys.bound(&Action::ALL, &all_bound(), false);
        assert!(!hotkeys.can_configure(), "portal version 1");
        // Each change names the session's shortcuts again: KDE all of them,
        // GNOME those with a key.
        hotkeys.changed(&[
            binding("dictate", "Press <Control><Alt>d"),
            binding("push_to_talk", "Ctrl+Alt+P, Pause"),
        ]);
        assert_eq!(hotkeys.keys(Action::PushToTalk), ["Ctrl+Alt+P", "Pause"]);
        assert_eq!(hotkeys.dictation_key(), "Ctrl+Alt+D");
        assert!(
            hotkeys.keys(Action::Toggle).is_empty(),
            "its key was removed"
        );
        // The user removed every dictation key in the desktop's settings.
        hotkeys.changed(&[binding("copy_last", "Press <Control><Alt>c")]);
        assert_eq!(hotkeys.notice(), Notice::NoKey);
        assert!(hotkeys.blocks_dictation());
        assert_eq!(hotkeys.keys(Action::CopyLast), ["Ctrl+Alt+C"]);
        // Unknown IDs are ignored.
        hotkeys.changed(&[binding("escape", "Esc")]);
        assert!(!hotkeys.stored().keys.contains_key("escape"));
    }

    #[test]
    fn a_portal_error_shows_until_a_bind_works() {
        let mut hotkeys = Hotkeys::new(Stored::default(), false, None);
        hotkeys.begin_bind(&Action::ALL);
        hotkeys.failed("no portal".into());
        assert_eq!(hotkeys.notice(), Notice::Failed("no portal".into()));
        let (_, text, button) = hotkeys.notice().texts();
        assert_eq!(text, "Not set: no portal");
        assert_eq!(button.as_deref(), Some("Set Up"));
        hotkeys.begin_bind(&Action::ALL);
        hotkeys.bound(&Action::ALL, &all_bound(), true);
        assert_eq!(hotkeys.notice(), Notice::None);
    }

    #[test]
    fn stored_state_reads_back_and_skips_unknown_ids() {
        let mut stored = Stored::from_first_version();
        stored.offered.push(Action::PasteLast);
        stored
            .keys
            .insert("dictate".into(), "Press <Control><Alt>d".into());
        assert_eq!(Stored::from_json(&stored.to_json()).unwrap(), stored);
        let read = Stored::from_json(
            r#"{"bound": ["dictate", "palette", 3], "offered": ["toggle"], "keys": {"toggle": 1}}"#,
        )
        .unwrap();
        assert_eq!(read.bound, [Action::Hybrid]);
        assert_eq!(read.offered, [Action::Toggle]);
        assert!(read.keys.is_empty());
        assert!(Stored::from_json("not json").is_err());
        assert_eq!(Stored::from_json("[]").unwrap(), Stored::default());
    }

    fn x11(stored: Stored, paused: bool) -> Hotkeys {
        Hotkeys::new(stored, paused, Some(default_triggers()))
    }

    fn problem(id: &str, trigger: &str, problem: KeyProblem) -> (String, String, KeyProblem) {
        (id.to_owned(), trigger.to_owned(), problem)
    }

    fn x11_bound(hotkeys: &Hotkeys) -> Vec<Binding> {
        let triggers = hotkeys.triggers().unwrap();
        Action::ALL
            .into_iter()
            .map(|action| {
                let keys: Vec<String> = triggers[&action]
                    .iter()
                    .filter(|t| hotkeys.problem(action, t).is_none())
                    .filter_map(|t| shortcuts::trigger_label(t))
                    .collect();
                binding(action.id(), &keys.join(", "))
            })
            .collect()
    }

    #[test]
    fn x11_binds_every_action_at_the_first_start() {
        let mut hotkeys = x11(Stored::default(), false);
        assert!(hotkeys.records_keys());
        assert_eq!(hotkeys.startup_list(), Some(Action::ALL.to_vec()));
        let bind = hotkeys.begin_bind(&Action::ALL);
        assert_eq!(hotkeys.notice(), Notice::None, "no dialog to wait for");
        assert!(!hotkeys.still_binding(bind));
        assert_eq!(hotkeys.notice(), Notice::None);
        let new = hotkeys.new_bindings(&Action::ALL);
        assert_eq!(new[0].triggers, ["CTRL+ALT+d"]);
        let bindings = x11_bound(&hotkeys);
        hotkeys.bound(&Action::ALL, &bindings, false);
        assert_eq!(hotkeys.notice(), Notice::None);
        assert_eq!(hotkeys.dictation_key(), "Ctrl+Alt+D");
        let row = hotkeys.row(Action::Hybrid);
        assert!(row.recordable);
        assert_eq!(row.keys[0].label, "Ctrl+Alt+D");
        assert_eq!(row.keys[0].trigger.as_deref(), Some("CTRL+ALT+d"));
        assert_eq!(hotkeys.row(Action::Toggle).missing, "No key");
        // Paused across a restart, nothing binds there either.
        assert_eq!(x11(Stored::default(), true).startup_list(), None);
        // The portal keeps its Set Up step.
        assert_eq!(
            Hotkeys::new(Stored::default(), false, None).startup_list(),
            None
        );
    }

    #[test]
    fn x11_binds_every_action_whatever_list_was_stored() {
        // A list cut down in a portal dialog never limits an X11 session.
        let stored = Stored {
            bound: vec![Action::Hybrid],
            offered: Action::ALL.to_vec(),
            keys: BTreeMap::new(),
        };
        let hotkeys = x11(stored.clone(), false);
        assert_eq!(hotkeys.startup_list(), Some(Action::ALL.to_vec()));
        assert_eq!(hotkeys.resume_list(), Action::ALL.to_vec());
        // The portal keeps its cut-down list.
        let portal = Hotkeys::new(stored, false, None);
        assert_eq!(portal.startup_list(), Some(vec![Action::Hybrid]));
        assert_eq!(portal.resume_list(), [Action::Hybrid]);
        // Paused with nothing stored for X11, resuming still binds.
        assert!(x11(Stored::default(), true).can_pause(false));
        assert!(!Hotkeys::new(Stored::default(), true, None).can_pause(false));
        // Each keeps its own file.
        assert_ne!(stored_file(true), stored_file(false));
    }

    #[test]
    fn x11_names_a_taken_key_and_tries_again() {
        let mut hotkeys = x11(Stored::default(), false);
        hotkeys.begin_bind(&Action::ALL);
        hotkeys.take_problems(&[
            problem("dictate", "CTRL+ALT+d", KeyProblem::Taken),
            problem("escape", "Escape", KeyProblem::Taken),
        ]);
        let bindings = x11_bound(&hotkeys);
        hotkeys.bound(&Action::ALL, &bindings, false);
        assert_eq!(hotkeys.notice(), Notice::Taken("Ctrl+Alt+D".into()));
        assert!(hotkeys.blocks_dictation());
        let (title, text, button) = hotkeys.notice().texts();
        assert_eq!(title, "Hotkey taken");
        assert_eq!(
            text,
            "Another app uses Ctrl+Alt+D. Close it and try again, or choose another shortcut on the Hotkeys page."
        );
        assert_eq!(button.as_deref(), Some("Try Again"));
        let key = &hotkeys.row(Action::Hybrid).keys[0];
        assert_eq!(key.problem, Some(KeyProblem::Taken));
        assert_eq!(key.problem_text().as_deref(), Some("Taken by another app"));

        // Try Again binds the same list; the key is free now.
        hotkeys.begin_bind(&hotkeys.resume_list());
        assert_eq!(hotkeys.problem(Action::Hybrid, "CTRL+ALT+d"), None);
        let bindings = x11_bound(&hotkeys);
        hotkeys.bound(&Action::ALL, &bindings, false);
        assert_eq!(hotkeys.notice(), Notice::None);

        // A second dictation key that works keeps dictation going.
        let mut triggers = default_triggers();
        triggers.insert(Action::Toggle, vec!["F9".into()]);
        hotkeys.set_triggers(triggers);
        hotkeys.begin_bind(&Action::ALL);
        hotkeys.take_problems(&[problem("dictate", "CTRL+ALT+d", KeyProblem::Taken)]);
        let bindings = x11_bound(&hotkeys);
        hotkeys.bound(&Action::ALL, &bindings, false);
        assert_eq!(hotkeys.notice(), Notice::None);
        assert_eq!(hotkeys.dictation_key(), "F9");

        // Without any dictation key, the notice points at the Hotkeys page.
        let mut none = default_triggers();
        none.insert(Action::Hybrid, Vec::new());
        hotkeys.set_triggers(none);
        hotkeys.begin_bind(&Action::ALL);
        let bindings = x11_bound(&hotkeys);
        hotkeys.bound(&Action::ALL, &bindings, false);
        assert_eq!(hotkeys.notice(), Notice::NoRecordedKey);
        assert_eq!(
            hotkeys.notice().texts().1,
            "No key assigned. Record one on the Hotkeys page."
        );
        assert!(hotkeys.blocks_dictation());
    }

    #[test]
    fn x11_keys_recorded_while_paused_show_until_resumed() {
        let mut hotkeys = x11(Stored::default(), false);
        hotkeys.begin_bind(&Action::ALL);
        let bindings = x11_bound(&hotkeys);
        hotkeys.bound(&Action::ALL, &bindings, false);
        hotkeys.pause();
        let (triggers, _) = assign(hotkeys.triggers().unwrap(), Action::Hybrid, None, "F9");
        hotkeys.set_triggers(triggers);
        assert_eq!(hotkeys.keys(Action::Hybrid), ["Ctrl+Alt+D", "F9"]);
        // The portal ignores recorded keys.
        let mut portal = Hotkeys::new(Stored::default(), false, None);
        portal.set_triggers(default_triggers());
        assert!(portal.triggers().is_none());
        assert!(
            portal.new_bindings(&[Action::Toggle])[0]
                .triggers
                .is_empty()
        );
    }

    #[test]
    fn recorded_keys_read_back_and_skip_garbage() {
        assert_eq!(triggers_from_value(None), default_triggers());
        assert_eq!(default_triggers()[&Action::Hybrid], ["CTRL+ALT+d"]);
        assert!(default_triggers()[&Action::Cancel].is_empty());
        let mut triggers = default_triggers();
        triggers.insert(Action::PushToTalk, vec!["F9".into(), "LOGO+space".into()]);
        triggers.insert(Action::Hybrid, Vec::new());
        let value = triggers_to_value(&triggers);
        assert_eq!(value["dictate"], json!([]));
        assert_eq!(triggers_from_value(Some(&value)), triggers);

        let read = triggers_from_value(Some(&json!({
            "dictate": "alt+ctrl+D",
            "push_to_talk": ["F9", "CTRL+Nonsense", 3, "CTRL+ALT+d"],
            "toggle": "F9",
            "palette": ["F10"],
            "cancel": 7,
        })));
        assert_eq!(read[&Action::Hybrid], ["CTRL+ALT+d"]);
        assert_eq!(read[&Action::PushToTalk], ["F9"], "later duplicates go");
        assert!(read[&Action::Toggle].is_empty());
        assert!(read[&Action::Cancel].is_empty());
        assert_eq!(read.len(), Action::ALL.len());
        // A setting that is no object gives the defaults.
        assert_eq!(triggers_from_value(Some(&json!("x"))), default_triggers());
    }

    #[test]
    fn a_recorded_key_moves_from_another_action() {
        let triggers = default_triggers();
        let (added, moved) = assign(&triggers, Action::Toggle, None, "F9");
        assert_eq!(moved, None);
        assert_eq!(added[&Action::Toggle], ["F9"]);
        let (moved_map, moved) = assign(&added, Action::PushToTalk, None, "CTRL+ALT+d");
        assert_eq!(moved, Some(Action::Hybrid));
        assert!(moved_map[&Action::Hybrid].is_empty());
        assert_eq!(moved_map[&Action::PushToTalk], ["CTRL+ALT+d"]);
        // Replacing keeps the place in the list.
        let (two, _) = assign(&added, Action::Toggle, None, "F10");
        let (replaced, _) = assign(&two, Action::Toggle, Some("F9"), "F11");
        assert_eq!(replaced[&Action::Toggle], ["F11", "F10"]);
        // The key the action has changes nothing.
        let (same, moved) = assign(&two, Action::Toggle, Some("F9"), "F10");
        assert_eq!((same, moved), (two.clone(), None));
        let removed = remove(&two, Action::Toggle, "F9");
        assert_eq!(removed[&Action::Toggle], ["F10"]);
        assert_eq!(
            new_bindings(&[Action::Toggle], Some(&two))[0].triggers,
            ["F9", "F10"]
        );
    }

    #[test]
    fn double_escape_cancels_on_the_second_press_in_time() {
        use CancelTarget::{Recording, Transcription};
        use CancellationBehavior::DoubleEscape;
        let t = Instant::now();
        let mut esc = EscapeConfirmation::default();
        assert_eq!(
            esc.on_escape(DoubleEscape, Some(Recording), t),
            EscapeOutcome::Warn(Recording)
        );
        assert_eq!(
            esc.warning(Some(Recording), t + Duration::from_secs(1)),
            Some(Recording)
        );
        assert_eq!(
            esc.on_escape(DoubleEscape, Some(Recording), t + Duration::from_secs(2)),
            EscapeOutcome::Cancel
        );
        assert_eq!(
            esc.warning(Some(Recording), t + Duration::from_secs(2)),
            None
        );

        // Too late: the second press warns again.
        assert_eq!(
            esc.on_escape(DoubleEscape, Some(Recording), t),
            EscapeOutcome::Warn(Recording)
        );
        assert_eq!(esc.warning(Some(Recording), t + CONFIRMATION_WINDOW), None);
        assert_eq!(
            esc.on_escape(DoubleEscape, Some(Recording), t + CONFIRMATION_WINDOW),
            EscapeOutcome::Warn(Recording)
        );

        // The recording turned into a transcription in between: the warning
        // was for something else.
        let mut esc = EscapeConfirmation::default();
        esc.on_escape(DoubleEscape, Some(Recording), t);
        assert_eq!(esc.warning(Some(Transcription), t), None);
        assert_eq!(
            esc.on_escape(
                DoubleEscape,
                Some(Transcription),
                t + Duration::from_secs(1)
            ),
            EscapeOutcome::Warn(Transcription)
        );
        assert_eq!(
            esc.on_escape(
                DoubleEscape,
                Some(Transcription),
                t + Duration::from_secs(2)
            ),
            EscapeOutcome::Cancel
        );
    }

    #[test]
    fn single_instant_and_disabled_escape() {
        use CancelTarget::Transcription;
        use CancellationBehavior::{Disabled, DoubleEscape, Instant as Now, SingleEscape};
        let t = Instant::now();
        let mut esc = EscapeConfirmation::default();
        for behavior in [SingleEscape, Now] {
            assert_eq!(
                esc.on_escape(behavior, Some(Transcription), t),
                EscapeOutcome::Cancel
            );
        }
        assert!(SingleEscape.shows_banner());
        assert!(!Now.shows_banner());
        assert_eq!(
            esc.on_escape(Disabled, Some(Transcription), t),
            EscapeOutcome::Ignore
        );
        assert!(!Disabled.takes_escape());
        // Nothing runs: Esc does nothing, and forgets a warning.
        esc.on_escape(DoubleEscape, Some(Transcription), t);
        assert_eq!(esc.on_escape(DoubleEscape, None, t), EscapeOutcome::Ignore);
        assert_eq!(
            esc.on_escape(DoubleEscape, Some(Transcription), t),
            EscapeOutcome::Warn(Transcription)
        );
    }

    #[test]
    fn cancellation_behavior_uses_the_mac_values() {
        assert_eq!(
            CancellationBehavior::from_value(None),
            CancellationBehavior::DoubleEscape
        );
        assert_eq!(
            CancellationBehavior::from_value(Some("instant")),
            CancellationBehavior::Instant
        );
        assert_eq!(
            CancellationBehavior::from_value(Some("unknown")),
            CancellationBehavior::DoubleEscape
        );
        let values: Vec<&str> = CancellationBehavior::ALL
            .iter()
            .map(|b| b.value())
            .collect();
        assert_eq!(
            values,
            ["doubleEscape", "singleEscape", "instant", "disabled"]
        );
    }

    #[test]
    fn a_cancelled_transcription_that_comes_back_is_dropped() {
        let mut runs = Runs::default();
        let first = runs.begin();
        assert!(runs.is_running());
        assert!(runs.cancel());
        assert!(!runs.is_running());
        assert!(!runs.cancel(), "only once");
        let second = runs.begin();
        // The first one's text comes back while the second one records.
        assert!(!runs.finish(first));
        assert!(runs.is_running());
        assert!(runs.finish(second));
        // Inserting can no longer be cancelled.
        assert!(!runs.cancel());
    }

    #[test]
    fn escape_goes_through_the_extension_then_kglobalaccel_then_a_portal_session() {
        let route = |gnome_shell, extension, kglobalaccel, portal| {
            EscapeRoute::new(EscapeMeans {
                x11: false,
                gnome_shell,
                extension,
                kglobalaccel,
                portal,
            })
        };
        // GNOME: only the extension, whatever else runs.
        assert_eq!(route(true, true, true, true), EscapeRoute::Extension);
        assert_eq!(route(true, false, true, true), EscapeRoute::None);
        assert_eq!(route(true, false, false, true), EscapeRoute::None);
        // KDE Plasma: KGlobalAccel, also without the portals.
        assert_eq!(route(false, false, true, true), EscapeRoute::KGlobalAccel);
        assert_eq!(route(false, false, true, false), EscapeRoute::KGlobalAccel);
        // Flatpak without the bus name, and other desktops: the portal.
        assert_eq!(route(false, false, false, true), EscapeRoute::Portal);
        assert_eq!(route(false, false, false, false), EscapeRoute::None);
        // The extension wins elsewhere too.
        assert_eq!(route(false, true, true, true), EscapeRoute::Extension);
        // X11 sessions grab Esc themselves, also on GNOME and KDE Plasma.
        let x11 = |gnome_shell, extension, kglobalaccel, portal| {
            EscapeRoute::new(EscapeMeans {
                x11: true,
                gnome_shell,
                extension,
                kglobalaccel,
                portal,
            })
        };
        assert_eq!(x11(true, false, false, true), EscapeRoute::Portal);
        assert_eq!(x11(true, true, false, true), EscapeRoute::Portal);
        assert_eq!(x11(false, false, true, true), EscapeRoute::Portal);
        assert_eq!(x11(false, false, false, false), EscapeRoute::None);
    }

    #[test]
    fn gnome_shell_is_told_apart_from_desktops_that_borrow_gnome() {
        for shell in [
            "GNOME",
            "gnome",
            "ubuntu:GNOME",
            "pop:GNOME",
            "zorin:GNOME",
            "GNOME-Classic:GNOME",
            "Foo:GNOME",
        ] {
            assert!(gnome_shell(shell), "{shell}");
        }
        for other in [
            "Budgie:GNOME",
            "budgie:gnome",
            "GNOME-Flashback:GNOME",
            "Phosh:GNOME",
            "Pantheon:GNOME",
            "Pantheon",
            "Unity:Unity7:ubuntu",
            "X-Cinnamon",
            "KDE",
            "GNOME-Classic",
            "",
        ] {
            assert!(!gnome_shell(other), "{other}");
        }
    }

    #[test]
    fn esc_is_grabbed_once_per_dictation_and_released_at_its_end() {
        let mut grab = EscapeGrab::default();
        assert_eq!(grab.want(false), GrabStep::Nothing, "nothing to give back");
        assert_eq!(grab.want(true), GrabStep::Grab(1));
        // Recording, then processing: still the same grab.
        assert_eq!(grab.want(true), GrabStep::Nothing);
        assert_eq!(grab.answered(1, GrabAnswer::Taken), GrabStep::Nothing);
        assert_eq!(grab.want(true), GrabStep::Nothing);
        assert_eq!(grab.want(false), GrabStep::Release);
        assert_eq!(grab.want(false), GrabStep::Nothing, "only once");
        assert_eq!(grab.want(true), GrabStep::Grab(2), "the next dictation");
        assert!(!grab.refused());
    }

    #[test]
    fn a_grab_that_fails_is_removed_and_not_retried_until_the_next_dictation() {
        for answer in [GrabAnswer::Refused, GrabAnswer::Failed] {
            let mut grab = EscapeGrab::default();
            assert_eq!(grab.want(true), GrabStep::Grab(1));
            // The shortcut was registered without a key, or maybe not at all.
            assert_eq!(grab.answered(1, answer), GrabStep::Release);
            assert_eq!(grab.refused(), answer == GrabAnswer::Refused);
            assert_eq!(grab.want(true), GrabStep::Nothing, "no loop");
            assert_eq!(grab.want(false), GrabStep::Nothing, "already given back");
            assert_eq!(grab.want(true), GrabStep::Grab(2));
            // Advanced keeps the note until a grab takes Esc.
            assert_eq!(grab.refused(), answer == GrabAnswer::Refused);
            assert_eq!(grab.answered(2, GrabAnswer::Taken), GrabStep::Nothing);
            assert!(!grab.refused());
        }
    }

    #[test]
    fn a_late_answer_to_a_grab_given_back_meanwhile_is_ignored() {
        let mut grab = EscapeGrab::default();
        assert_eq!(grab.want(true), GrabStep::Grab(1));
        assert_eq!(grab.want(false), GrabStep::Release);
        assert_eq!(grab.answered(1, GrabAnswer::Refused), GrabStep::Nothing);
        assert!(!grab.refused());
        assert_eq!(grab.want(true), GrabStep::Grab(2));
        assert_eq!(grab.answered(1, GrabAnswer::Failed), GrabStep::Nothing);
        assert_eq!(grab.want(true), GrabStep::Nothing, "grab 2 still holds");
        assert_eq!(grab.answered(2, GrabAnswer::Taken), GrabStep::Nothing);
        assert_eq!(grab.want(false), GrabStep::Release);
    }
}
