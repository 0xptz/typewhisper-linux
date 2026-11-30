//! The dialog that records a hotkey's key in an X11 session, where the
//! desktop has no settings for the app's shortcuts.
//!
//! It takes the next key combination, as GNOME Settings and the macOS app
//! do: Esc cancels, Backspace removes the key, modifiers alone wait for a
//! key, and the first valid combination applies at once. Before that, a
//! connection of its own tries to grab the combination, so that one another
//! app holds is refused with the reason and the old key stays. The rules are
//! in [`tw_platform::keys`].
//!
//! While the dialog is open, the window inhibits the desktop's shortcuts: on
//! X11, GTK grabs the keyboard, so the window manager's keys such as
//! Ctrl+Alt+T and the app's own hotkeys reach the dialog instead of firing.
//! GTK lets go when the window loses the focus.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib::translate::IntoGlib;
use gtk::{gdk, glib};
use tw_platform::i18n::{tr, tr_with};
use tw_platform::keys::{self, Candidate, Mods, Reason, Verdict};
use tw_platform::shortcuts::{self, KeyProblem};

use crate::hotkeys::Action;
use crate::pages::keycap;

/// What the user recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// This trigger, in place of the one the dialog replaces, or one more.
    Set(String),
    /// Remove the key the dialog replaces.
    Clear,
}

/// What to record.
pub struct Request {
    pub action: Action,
    /// The trigger of the key to replace; `None` adds one.
    pub replacing: Option<String>,
    /// The keys the app's own hotkeys hold. A grab test would find them
    /// taken, so they skip it; the app moves such a key to this action.
    pub own: Vec<String>,
}

/// Shows the recorder over `parent`. `done` gets what the user recorded,
/// `closed` runs when the dialog closes, in any way.
pub fn record(
    parent: &impl IsA<gtk::Widget>,
    request: Request,
    done: impl Fn(Outcome) + 'static,
    closed: impl Fn() + 'static,
) {
    let Request {
        action,
        replacing,
        own,
    } = request;
    let icon = gtk::Image::builder()
        .icon_name("input-keyboard-symbolic")
        .pixel_size(48)
        .css_classes(["dim-label"])
        .build();
    let heading = gtk::Label::builder()
        .label(tr_with(
            "Press the new shortcut for {action}",
            &[("action", &action.title())],
        ))
        .wrap(true)
        .justify(gtk::Justification::Center)
        .css_classes(["title-4"])
        .build();
    let shown = keycap();
    shown.set_label("…");
    shown.set_visible(true);
    shown.set_halign(gtk::Align::Center);
    let usual_hint = if replacing.is_some() {
        tr("Press Esc to cancel or Backspace to remove the shortcut.")
    } else {
        tr("Press Esc to cancel.")
    };
    let hint = gtk::Label::builder()
        .label(&usual_hint)
        .wrap(true)
        .justify(gtk::Justification::Center)
        .css_classes(["dim-label"])
        .build();
    let remove = gtk::Button::builder()
        .label(tr("Remove Shortcut"))
        .css_classes(["destructive-action"])
        .visible(replacing.is_some())
        .build();
    let cancel = gtk::Button::builder().label(tr("Cancel")).build();
    let buttons = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::Center)
        .margin_top(6)
        .build();
    buttons.append(&remove);
    buttons.append(&cancel);
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    for widget in [
        icon.upcast_ref::<gtk::Widget>(),
        heading.upcast_ref(),
        shown.upcast_ref(),
        hint.upcast_ref(),
        buttons.upcast_ref(),
    ] {
        content.append(widget);
    }
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&content));
    let dialog = adw::Dialog::builder()
        .title(action.title())
        .content_width(420)
        .child(&view)
        .build();

    let done: Rc<dyn Fn(Outcome)> = Rc::new(done);
    let replacing = Rc::new(replacing);
    // The user ended the dialog: a grab test that answers later must not
    // set the key it checked.
    let ended = Rc::new(Cell::new(false));
    remove.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[strong]
        done,
        #[strong]
        ended,
        move |_| {
            ended.set(true);
            done(Outcome::Clear);
            dialog.close();
        }
    ));
    cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[strong]
        ended,
        move |_| {
            ended.set(true);
            dialog.close();
        }
    ));

    // Keys that are down, so that X11's repeated presses count once.
    let down: Rc<RefCell<HashSet<u32>>> = Rc::default();
    // A grab test runs; keys wait for its answer.
    let checking = Rc::new(Cell::new(false));
    // A combination shows, rather than the modifiers held, until the next
    // press.
    let showing = Rc::new(Cell::new(false));
    let controller = gtk::EventControllerKey::new();
    controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    controller.connect_key_pressed(glib::clone!(
        #[weak]
        dialog,
        #[weak]
        shown,
        #[weak]
        hint,
        #[strong]
        down,
        #[strong]
        checking,
        #[strong]
        showing,
        #[strong]
        done,
        #[strong]
        replacing,
        #[strong]
        ended,
        #[upgrade_or]
        glib::Propagation::Stop,
        move |controller, _, keycode, state| {
            if checking.get() || !down.borrow_mut().insert(keycode) {
                return glib::Propagation::Stop;
            }
            let mods = mods_of(state);
            let candidate = candidate(controller, keycode, mods);
            let verdict = keys::check(&candidate);
            showing.set(verdict != Verdict::Incomplete);
            match verdict {
                Verdict::Incomplete => {
                    shown.set_label(&keys::held_label(with_modifier(mods, candidate.keysym)));
                }
                Verdict::Cancel => {
                    dialog.close();
                }
                Verdict::Clear => {
                    if replacing.is_some() {
                        done(Outcome::Clear);
                    }
                    dialog.close();
                }
                Verdict::Invalid(reason) => {
                    shown.set_label(&candidate_label(&candidate));
                    hint.set_label(&reason.text());
                }
                Verdict::Ok(trigger) => {
                    let label = shortcuts::trigger_label(&trigger).unwrap_or_default();
                    shown.set_label(&label);
                    if replacing.as_deref() == Some(trigger.as_str()) {
                        dialog.close();
                    } else if own.contains(&trigger) {
                        done(Outcome::Set(trigger));
                        dialog.close();
                    } else {
                        checking.set(true);
                        hint.set_label(&tr("Checking…"));
                        glib::spawn_future_local(glib::clone!(
                            #[weak]
                            dialog,
                            #[weak]
                            hint,
                            #[strong]
                            checking,
                            #[strong]
                            done,
                            #[strong]
                            ended,
                            async move {
                                let probed = trigger.clone();
                                let answer = tw_platform::x11::unblock(move || {
                                    tw_platform::x11::probe(&probed)
                                })
                                .await;
                                checking.set(false);
                                if ended.get() {
                                    return;
                                }
                                match answer {
                                    // The key is pressed now, so the layout
                                    // has it, maybe in another group.
                                    Ok(()) | Err(KeyProblem::NotInLayout) => {
                                        done(Outcome::Set(trigger));
                                        dialog.close();
                                    }
                                    Err(KeyProblem::Taken) => hint.set_label(&tr_with(
                                        "{keys} is taken by another app. Choose another shortcut.",
                                        &[("keys", &label)],
                                    )),
                                    Err(KeyProblem::Unknown) => {
                                        hint.set_label(&Reason::Unusable.text());
                                    }
                                }
                            }
                        ));
                    }
                }
            }
            glib::Propagation::Stop
        }
    ));
    controller.connect_key_released(glib::clone!(
        #[weak]
        shown,
        #[strong]
        down,
        #[strong]
        checking,
        #[strong]
        showing,
        move |controller, _, keycode, state| {
            down.borrow_mut().remove(&keycode);
            if checking.get() || showing.get() {
                return;
            }
            let released = candidate(controller, keycode, Mods::NONE).keysym;
            if keys::is_modifier_keysym(released) {
                let held = without_modifier(mods_of(state), released);
                shown.set_label(&keys::held_label(held));
            }
        }
    ));
    dialog.add_controller(controller);

    // The keyboard grab that lets the desktop's keys through, and the
    // toplevel it is on, to let go when the dialog closes.
    let inhibited: Rc<RefCell<Option<gdk::Toplevel>>> = Rc::default();
    let inhibit = glib::clone!(
        #[weak]
        dialog,
        #[strong]
        inhibited,
        move |event: Option<&gdk::Event>| {
            let Some(toplevel) = dialog
                .native()
                .and_then(|native| native.surface())
                .and_downcast::<gdk::Toplevel>()
            else {
                return;
            };
            // GTK takes the keyboard only while the window has the focus,
            // and lets go when it loses it; the next event tries again.
            if toplevel.is_shortcuts_inhibited() {
                return;
            }
            toplevel.inhibit_system_shortcuts(event);
            if toplevel.is_shortcuts_inhibited() {
                inhibited.replace(Some(toplevel));
            }
        }
    );
    // GTK 4.24 reads the time of the event it is given even without one,
    // which logs a critical warning, so the first event that reaches the
    // dialog, such as the pointer entering it, starts the grab. Without
    // one in a moment, as when a keyboard or AT-SPI opened the dialog, it
    // starts without.
    let any_event = gtk::EventControllerLegacy::new();
    any_event.set_propagation_phase(gtk::PropagationPhase::Capture);
    let first = inhibit.clone();
    any_event.connect_event(move |_, event| {
        first(Some(event));
        glib::Propagation::Proceed
    });
    dialog.add_controller(any_event);
    let closed: Rc<dyn Fn()> = Rc::new(closed);
    dialog.connect_closed(glib::clone!(
        #[strong]
        inhibited,
        #[strong]
        ended,
        move |_| {
            ended.set(true);
            if let Some(toplevel) = inhibited.borrow_mut().take() {
                toplevel.restore_system_shortcuts();
            }
            closed();
        }
    ));
    dialog.present(Some(parent));
    glib::timeout_add_local_once(INHIBIT_WITHOUT_EVENT, move || inhibit(None));
}

/// How long the recorder waits for an event to start its keyboard grab
/// with, see [`record`].
const INHIBIT_WITHOUT_EVENT: std::time::Duration = std::time::Duration::from_millis(250);

/// Ctrl, Alt, Shift and Super of a key event's state. Meta counts as Alt:
/// X11 layouts put Meta and Alt on one modifier. Hyper and the locks do not
/// count.
fn mods_of(state: gdk::ModifierType) -> Mods {
    Mods {
        ctrl: state.contains(gdk::ModifierType::CONTROL_MASK),
        alt: state.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::META_MASK),
        shift: state.contains(gdk::ModifierType::SHIFT_MASK),
        logo: state.contains(gdk::ModifierType::SUPER_MASK),
    }
}

/// The pressed key as a shortcut names it. A key that is not in the table
/// in the active layout, such as a Cyrillic letter, is the key of the first
/// layout that has a usable one, as apps match shortcuts there.
fn candidate(controller: &gtk::EventControllerKey, keycode: u32, mods: Mods) -> Candidate {
    let display = controller
        .widget()
        .map(|widget| widget.display())
        .unwrap_or_else(|| gdk::Display::default().expect("a display"));
    let keysym = |state, group: i32| {
        display
            .translate_key(keycode, state, group)
            .map_or(0, |(key, ..)| key.into_glib())
    };
    let at = |group: i32| {
        Candidate::normalize(
            keysym(gdk::ModifierType::empty(), group),
            keysym(gdk::ModifierType::SHIFT_MASK, group),
            mods,
        )
    };
    let active = i32::try_from(controller.group()).unwrap_or(0);
    let first = at(active);
    if keys::by_keysym(first.keysym).is_some() || keys::is_modifier_keysym(first.keysym) {
        return first;
    }
    (0..4)
        .filter(|&group| group != active)
        .map(at)
        .find(|candidate| keys::by_keysym(candidate.keysym).is_some())
        .unwrap_or(first)
}

/// How the recorder shows a press that cannot be a shortcut.
fn candidate_label(candidate: &Candidate) -> String {
    match keys::by_keysym(candidate.keysym) {
        Some(key) => keys::Shortcut {
            mods: candidate.mods,
            key,
        }
        .label(),
        None => keys::held_label(candidate.mods).replace('…', "?"),
    }
}

/// The modifier a modifier key sets, if it is one of the four.
fn modifier_of(keysym: u32) -> Option<fn(&mut Mods) -> &mut bool> {
    Some(match keysym {
        0xffe1 | 0xffe2 => |m: &mut Mods| &mut m.shift,
        0xffe3 | 0xffe4 => |m: &mut Mods| &mut m.ctrl,
        0xffe7..=0xffea => |m: &mut Mods| &mut m.alt,
        0xffeb..=0xffee => |m: &mut Mods| &mut m.logo,
        _ => return None,
    })
}

/// `mods` with the modifier of the key just pressed, which the event's
/// state does not hold yet.
fn with_modifier(mut mods: Mods, keysym: u32) -> Mods {
    if let Some(field) = modifier_of(keysym) {
        *field(&mut mods) = true;
    }
    mods
}

/// `mods` without the modifier of the key just released, which the event's
/// state still holds.
fn without_modifier(mut mods: Mods, keysym: u32) -> Mods {
    if let Some(field) = modifier_of(keysym) {
        *field(&mut mods) = false;
    }
    mods
}
