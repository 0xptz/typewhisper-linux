//! Hotkeys, grouped as on macOS: the dictation hotkeys and Cancel, then the
//! last transcription's. Each row shows the action's keys.
//!
//! On GNOME and KDE Plasma the desktop's global shortcuts portal binds them,
//! so the keys are the ones the desktop gave the action, and "Change…" opens
//! the desktop's settings for them. In an X11 session the user records them
//! here, as on macOS: a click on a key records another in its place, the
//! clear button removes it, "Add Shortcut" records one more, and a key that
//! another app holds says so, with "Try Again".

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use tw_platform::i18n::{tr, tr_with};
use tw_platform::shortcuts::KeyProblem;

use super::{ShortcutRow, keycap};
use crate::hotkeys::{Action, Row, RowKey};

/// Records a key for the action, in place of the given trigger if any.
type Record = Rc<dyn Fn(Action, Option<String>)>;
/// Removes the action's key with this trigger.
type Remove = Rc<dyn Fn(Action, String)>;

/// What the rows' buttons ask the app to do.
#[derive(Default)]
struct Handlers {
    record: RefCell<Option<Record>>,
    remove: RefCell<Option<Remove>>,
    /// Bind the keys again, after another app let go of one.
    retry: RefCell<Option<Rc<dyn Fn()>>>,
}

/// One action with its keys.
struct HotkeyRow {
    action: Action,
    keys: gtk::Box,
    /// What the row shows now, so that a refresh that changes nothing keeps
    /// its buttons, and the keyboard focus on them.
    shown: RefCell<Option<(Row, bool)>>,
}

impl HotkeyRow {
    fn new(action: Action) -> (Self, adw::ActionRow) {
        let row = adw::ActionRow::builder()
            .title(action.title())
            .subtitle(action.subtitle())
            .build();
        let keys = gtk::Box::builder()
            .spacing(6)
            .valign(gtk::Align::Center)
            .build();
        row.add_suffix(&keys);
        let hotkey = Self {
            action,
            keys,
            shown: RefCell::new(None),
        };
        (hotkey, row)
    }

    /// Shows the row's keys; `editable` lets the user record them now.
    fn show(&self, row: &Row, editable: bool, handlers: &Rc<Handlers>) {
        let state = Some((row.clone(), editable));
        if *self.shown.borrow() == state {
            return;
        }
        self.shown.replace(state);
        while let Some(child) = self.keys.first_child() {
            self.keys.remove(&child);
        }
        if row.recordable {
            self.show_recordable(row, editable, handlers);
            return;
        }
        for key in &row.keys {
            self.keys.append(&cap(&key.label));
        }
        if row.keys.is_empty() {
            self.keys.append(&dim(&row.missing));
        }
    }

    fn show_recordable(&self, row: &Row, editable: bool, handlers: &Rc<Handlers>) {
        let action = self.action;
        for key in &row.keys {
            self.keys.append(&self.key_box(key, editable, handlers));
        }
        let add = if row.keys.is_empty() {
            gtk::Button::builder().label(tr("Record Shortcut")).build()
        } else {
            gtk::Button::builder()
                .icon_name("list-add-symbolic")
                .tooltip_text(tr("Add Shortcut"))
                .build()
        };
        add.add_css_class("flat");
        add.set_valign(gtk::Align::Center);
        add.set_sensitive(editable);
        add.update_property(&[gtk::accessible::Property::Label(&tr_with(
            "Record shortcut for {action}",
            &[("action", &action.title())],
        ))]);
        let handlers_ = Rc::clone(handlers);
        add.connect_clicked(move |_| {
            if let Some(record) = handlers_.record.borrow().clone() {
                record(action, None);
            }
        });
        self.keys.append(&add);
    }

    /// A recorded key: a button with its keycap that records another in its
    /// place, what went wrong with it, and a button that removes it.
    fn key_box(&self, key: &RowKey, editable: bool, handlers: &Rc<Handlers>) -> gtk::Box {
        let action = self.action;
        let trigger = key.trigger.clone().unwrap_or_default();
        let item = gtk::Box::builder()
            .spacing(2)
            .valign(gtk::Align::Center)
            .build();
        let change = gtk::Button::builder()
            .child(&cap(&key.label))
            .css_classes(["flat"])
            .valign(gtk::Align::Center)
            .sensitive(editable)
            .tooltip_text(tr_with(
                "Current shortcut: {keys}. Click to change.",
                &[("keys", &key.label)],
            ))
            .build();
        let handlers_ = Rc::clone(handlers);
        let replacing = trigger.clone();
        change.connect_clicked(move |_| {
            if let Some(record) = handlers_.record.borrow().clone() {
                record(action, Some(replacing.clone()));
            }
        });
        item.append(&change);
        if let Some(text) = key.problem_text() {
            let warning = gtk::Image::builder()
                .icon_name("dialog-warning-symbolic")
                .css_classes(["warning"])
                .tooltip_text(&text)
                .build();
            item.append(&warning);
            item.append(&dim(&text));
            if key.problem == Some(KeyProblem::Taken) {
                let retry = gtk::Button::builder()
                    .label(tr("Try Again"))
                    .css_classes(["flat"])
                    .valign(gtk::Align::Center)
                    .sensitive(editable)
                    .build();
                let handlers_ = Rc::clone(handlers);
                retry.connect_clicked(move |_| {
                    if let Some(retry) = handlers_.retry.borrow().clone() {
                        retry();
                    }
                });
                item.append(&retry);
            }
        }
        let clear = gtk::Button::builder()
            .icon_name("edit-clear-symbolic")
            .css_classes(["flat", "circular"])
            .valign(gtk::Align::Center)
            .sensitive(editable)
            .tooltip_text(tr("Clear shortcut"))
            .build();
        clear.update_property(&[gtk::accessible::Property::Label(&tr("Clear shortcut"))]);
        let handlers_ = Rc::clone(handlers);
        clear.connect_clicked(move |_| {
            if let Some(remove) = handlers_.remove.borrow().clone() {
                remove(action, trigger.clone());
            }
        });
        item.append(&clear);
        item
    }
}

fn cap(label: &str) -> gtk::Label {
    let cap = keycap();
    cap.set_label(label);
    cap.set_visible(true);
    cap
}

fn dim(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .css_classes(["dim-label"])
        .build()
}

pub struct HotkeysPage {
    pub page: adw::PreferencesPage,
    /// What still needs doing, such as setting up or resuming; hidden while
    /// all is set.
    pub notice: ShortcutRow,
    notice_group: adw::PreferencesGroup,
    hotkeys_group: adw::PreferencesGroup,
    pub change: gtk::Button,
    rows: Vec<HotkeyRow>,
    handlers: Rc<Handlers>,
}

impl HotkeysPage {
    pub fn new() -> Self {
        let notice = ShortcutRow::new();
        let notice_group = adw::PreferencesGroup::builder().visible(false).build();
        notice_group.add(&notice.row);

        let change = gtk::Button::builder()
            .label(tr("Change…"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let hotkeys = adw::PreferencesGroup::builder()
            .title(tr("Hotkeys"))
            .description(tr("The keys are assigned in the desktop's settings."))
            .header_suffix(&change)
            .build();
        let recent = adw::PreferencesGroup::builder()
            .title(tr("Recent Transcriptions"))
            .build();
        let mut rows = Vec::new();
        for action in Action::ALL {
            let (hotkey, row) = HotkeyRow::new(action);
            match action {
                Action::CopyLast | Action::PasteLast => recent.add(&row),
                _ => hotkeys.add(&row),
            }
            rows.push(hotkey);
        }

        let page = adw::PreferencesPage::new();
        page.add(&notice_group);
        page.add(&hotkeys);
        page.add(&recent);
        let page = Self {
            page,
            notice,
            notice_group,
            hotkeys_group: hotkeys,
            change,
            rows,
            handlers: Rc::default(),
        };
        page.show_change(false, false);
        page
    }

    /// In an X11 session the user records the keys here, as the desktop has
    /// no settings for them.
    pub fn set_recordable(&self, recordable: bool) {
        if recordable {
            self.hotkeys_group.set_description(Some(&tr(
                "Click a shortcut to change it. The app takes the keys itself, as this desktop has no settings for them.",
            )));
        }
    }

    /// A record button was clicked: the action, and the trigger of the key
    /// to replace, `None` for one more.
    pub fn connect_record(&self, f: impl Fn(Action, Option<String>) + 'static) {
        self.handlers.record.replace(Some(Rc::new(f)));
    }

    /// A key's clear button was clicked: the action and the key's trigger.
    pub fn connect_remove(&self, f: impl Fn(Action, String) + 'static) {
        self.handlers.remove.replace(Some(Rc::new(f)));
    }

    /// "Try Again" next to a key that another app held.
    pub fn connect_retry(&self, f: impl Fn() + 'static) {
        self.handlers.retry.replace(Some(Rc::new(f)));
    }

    /// Shows each action's keys, or why it has none. `editable`: the user
    /// can record keys now, not while the hotkeys bind or a dictation runs.
    pub fn show_rows(&self, row: impl Fn(Action) -> Row, editable: bool) {
        for hotkey in &self.rows {
            hotkey.show(&row(hotkey.action), editable, &self.handlers);
        }
    }

    pub fn show_notice(&self, visible: bool) {
        self.notice_group.set_visible(visible);
    }

    /// "Change…" shows where the desktop has settings for the session, and
    /// works while the session is open.
    pub fn show_change(&self, visible: bool, sensitive: bool) {
        self.change.set_visible(visible);
        self.change.set_sensitive(sensitive);
    }
}
