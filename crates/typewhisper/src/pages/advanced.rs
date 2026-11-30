//! Advanced. For now only its Recording group, as on macOS: when a local
//! model is unloaded, how short or quiet recordings are judged, and what Esc
//! does while a dictation runs.

use adw::prelude::*;
use tw_platform::i18n::tr;

use crate::engine_setup::AutoUnload;
use crate::hotkeys::{CancellationBehavior, EscapeRoute};

/// Why Esc cannot cancel, if it cannot. `cancel` says whether the Cancel
/// hotkey has a key, so the note may point to it instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscapeNote {
    None,
    /// GNOME Shell on Wayland without the TypeWhisper extension.
    NeedsExtension {
        cancel: bool,
    },
    /// The desktop bound Esc without a key.
    NoKey {
        cancel: bool,
    },
    /// Another global shortcut of KDE Plasma has Esc.
    Taken {
        cancel: bool,
    },
    /// In an X11 session, another app grabbed Esc before the app could.
    TakenByApp {
        cancel: bool,
    },
}

/// What the note on Esc depends on besides its route.
#[derive(Clone, Copy, Debug, Default)]
pub struct EscapeFacts {
    /// An X11 session, where the app grabs Esc itself.
    pub x11: bool,
    /// The desktop runs GNOME Shell, see [`crate::hotkeys::gnome_shell`].
    pub gnome_shell: bool,
    /// The hotkeys are bound and not paused.
    pub hotkeys_bound: bool,
    /// The Cancel hotkey has a key that works now: bound, or in an X11
    /// session grabbed. Only Hybrid has a key by default, so after a plain
    /// setup Cancel has none.
    pub cancel_has_key: bool,
    /// The desktop gave the session for Esc no key, or in an X11 session
    /// another app grabbed it.
    pub unassigned: bool,
    /// KDE Plasma refused Esc to KGlobalAccel.
    pub refused: bool,
}

impl EscapeNote {
    /// The note Advanced shows for `route`.
    ///
    /// Only GNOME Shell on Wayland needs the extension, and only there the
    /// note says so, and only while the hotkeys are bound. Where the hotkeys
    /// do not bind at all, for want of a session bus or a portal, or are
    /// paused, the hotkeys' notice says why, and a second note would
    /// contradict it. A note points to the Cancel hotkey only while it has a
    /// key; without one, it says to give it one or leaves it out.
    pub fn new(route: EscapeRoute, facts: EscapeFacts) -> Self {
        let cancel = facts.hotkeys_bound && facts.cancel_has_key;
        match route {
            EscapeRoute::None if !facts.x11 && facts.gnome_shell && facts.hotkeys_bound => {
                EscapeNote::NeedsExtension { cancel }
            }
            EscapeRoute::None => EscapeNote::None,
            // The X11 grab of Esc failed: another app holds it.
            EscapeRoute::Portal if facts.unassigned && facts.x11 => {
                EscapeNote::TakenByApp { cancel }
            }
            EscapeRoute::Portal if facts.unassigned => EscapeNote::NoKey { cancel },
            EscapeRoute::KGlobalAccel if facts.refused => EscapeNote::Taken { cancel },
            _ => EscapeNote::None,
        }
    }
}

pub struct AdvancedPage {
    pub page: adw::PreferencesPage,
    /// "Auto-unload model", with the choices in the order of
    /// `AutoUnload::ALL`.
    pub auto_unload: adw::ComboRow,
    pub quiet_clips: adw::SwitchRow,
    pub cancellation: adw::ComboRow,
}

impl AdvancedPage {
    pub fn new() -> Self {
        let titles: Vec<String> = AutoUnload::ALL.iter().map(|a| a.title()).collect();
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        let auto_unload = adw::ComboRow::builder()
            .title(tr("Auto-unload model"))
            .subtitle(tr(
                "Automatically unloads local models from memory after inactivity. It reloads when needed. Does not affect cloud engines.",
            ))
            .model(&gtk::StringList::new(&titles))
            .build();
        // The explanation beside it would cut "Immediate" short.
        super::show_whole_choices(&auto_unload);
        let quiet_clips = adw::SwitchRow::builder()
            .title(tr("Transcribe short / quiet clips more aggressively"))
            .subtitle(tr(
                "Still discards accidental ultra-short taps, but keeps more very short or quiet recordings instead of classifying them as no speech.",
            ))
            .build();
        let titles: Vec<String> = CancellationBehavior::ALL
            .iter()
            .map(|b| b.title())
            .collect();
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        let cancellation = adw::ComboRow::builder()
            .title(tr("Cancellation behavior"))
            .model(&gtk::StringList::new(&titles))
            .build();
        let recording = adw::PreferencesGroup::builder()
            .title(tr("Recording"))
            .build();
        recording.add(&auto_unload);
        recording.add(&quiet_clips);
        recording.add(&cancellation);
        let page = adw::PreferencesPage::new();
        page.add(&recording);
        let page = Self {
            page,
            auto_unload,
            quiet_clips,
            cancellation,
        };
        page.show_escape(EscapeNote::None);
        page
    }

    pub fn show_auto_unload(&self, choice: AutoUnload) {
        let index = AutoUnload::ALL
            .iter()
            .position(|a| *a == choice)
            .unwrap_or_default();
        self.auto_unload.set_selected(index as u32);
    }

    /// The time the user picked.
    pub fn auto_unload_choice(&self) -> AutoUnload {
        AutoUnload::ALL
            .get(self.auto_unload.selected() as usize)
            .copied()
            .unwrap_or(AutoUnload::DEFAULT)
    }

    pub fn show_behavior(&self, behavior: CancellationBehavior) {
        let index = CancellationBehavior::ALL
            .iter()
            .position(|b| *b == behavior)
            .unwrap_or_default();
        self.cancellation.set_selected(index as u32);
    }

    /// The behavior the user picked.
    pub fn behavior(&self) -> CancellationBehavior {
        CancellationBehavior::ALL
            .get(self.cancellation.selected() as usize)
            .copied()
            .unwrap_or_default()
    }

    /// Explains the choices and, where Esc cannot cancel, says why first.
    pub fn show_escape(&self, note: EscapeNote) {
        let choices = tr(
            "Double: press Esc twice to cancel. Single: press Esc once. Both show a cancellation banner for 1.5 seconds. Instant: press Esc once without a banner. Disabled: Esc never cancels and passes through to the app. Applies to recording and processing.",
        );
        let note = match note {
            EscapeNote::None => {
                self.cancellation.set_subtitle(&choices);
                return;
            }
            EscapeNote::NeedsExtension { cancel: true } => tr(
                "Esc needs the TypeWhisper extension for GNOME Shell. Without it, the Cancel hotkey still cancels.",
            ),
            EscapeNote::NeedsExtension { cancel: false } => tr(
                "Esc needs the TypeWhisper extension for GNOME Shell. Without it, assign a key to the Cancel hotkey in the desktop's keyboard settings to cancel.",
            ),
            EscapeNote::NoKey { cancel: true } => tr(
                "The desktop gave cancelling with Esc no key. Assign one in its keyboard settings; the Cancel hotkey still cancels.",
            ),
            EscapeNote::NoKey { cancel: false } => tr(
                "The desktop gave cancelling with Esc no key. Assign one in its keyboard settings.",
            ),
            EscapeNote::Taken { cancel: true } => tr(
                "Another shortcut in the desktop's keyboard settings uses Esc. Free Esc there to cancel with it; the Cancel hotkey still cancels.",
            ),
            EscapeNote::Taken { cancel: false } => tr(
                "Another shortcut in the desktop's keyboard settings uses Esc. Free Esc there to cancel with it.",
            ),
            EscapeNote::TakenByApp { cancel: true } => tr(
                "Another app uses Esc. Close it to cancel with Esc; the Cancel hotkey still cancels.",
            ),
            EscapeNote::TakenByApp { cancel: false } => {
                tr("Another app uses Esc. Close it to cancel with Esc.")
            }
        };
        self.cancellation.set_subtitle(&format!("{note} {choices}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(route: EscapeRoute, facts: EscapeFacts) -> EscapeNote {
        EscapeNote::new(route, facts)
    }

    #[test]
    fn only_gnome_shell_with_bound_hotkeys_asks_for_the_extension() {
        let bound = EscapeFacts {
            gnome_shell: true,
            hotkeys_bound: true,
            cancel_has_key: true,
            ..EscapeFacts::default()
        };
        assert_eq!(
            note(EscapeRoute::None, bound),
            EscapeNote::NeedsExtension { cancel: true }
        );
        // Paused, failed or without a portal: the hotkeys' notice speaks.
        let unbound = EscapeFacts {
            hotkeys_bound: false,
            ..bound
        };
        assert_eq!(note(EscapeRoute::None, unbound), EscapeNote::None);
        // Another Wayland desktop without a route has no portal; no
        // extension would help there.
        let other = EscapeFacts {
            gnome_shell: false,
            ..bound
        };
        assert_eq!(note(EscapeRoute::None, other), EscapeNote::None);
        // X11 needs no extension.
        let x11 = EscapeFacts { x11: true, ..bound };
        assert_eq!(note(EscapeRoute::None, x11), EscapeNote::None);
    }

    #[test]
    fn a_cancel_hotkey_without_a_key_is_not_promised() {
        // A plain setup on GNOME Shell: the desktop gives only Hybrid a key.
        let bound = EscapeFacts {
            gnome_shell: true,
            hotkeys_bound: true,
            cancel_has_key: false,
            ..EscapeFacts::default()
        };
        assert_eq!(
            note(EscapeRoute::None, bound),
            EscapeNote::NeedsExtension { cancel: false }
        );
        // A key that is not bound, as while paused, cancels nothing.
        let unbound = EscapeFacts {
            cancel_has_key: true,
            hotkeys_bound: false,
            unassigned: true,
            ..EscapeFacts::default()
        };
        assert_eq!(
            note(EscapeRoute::Portal, unbound),
            EscapeNote::NoKey { cancel: false }
        );
    }

    #[test]
    fn a_route_that_failed_says_how() {
        let unassigned = EscapeFacts {
            unassigned: true,
            hotkeys_bound: true,
            cancel_has_key: true,
            ..EscapeFacts::default()
        };
        assert_eq!(
            note(EscapeRoute::Portal, unassigned),
            EscapeNote::NoKey { cancel: true }
        );
        let x11 = EscapeFacts {
            x11: true,
            ..unassigned
        };
        assert_eq!(
            note(EscapeRoute::Portal, x11),
            EscapeNote::TakenByApp { cancel: true }
        );
        let no_cancel = EscapeFacts {
            cancel_has_key: false,
            ..x11
        };
        assert_eq!(
            note(EscapeRoute::Portal, no_cancel),
            EscapeNote::TakenByApp { cancel: false }
        );
        let refused = EscapeFacts {
            refused: true,
            hotkeys_bound: true,
            cancel_has_key: true,
            ..EscapeFacts::default()
        };
        assert_eq!(
            note(EscapeRoute::KGlobalAccel, refused),
            EscapeNote::Taken { cancel: true }
        );
        assert_eq!(note(EscapeRoute::Portal, refused), EscapeNote::None);
        assert_eq!(note(EscapeRoute::Extension, unassigned), EscapeNote::None);
    }
}
