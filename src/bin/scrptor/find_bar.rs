//! The bar to find and replace text.

use gtk::accessible::Property;
use gtk::{gdk, glib, prelude::*};
use scrptor::search::Query;

use crate::i18n::tr;

/// The widgets of the bar; what they do is in the window.
pub struct FindBar {
    pub root: gtk::Revealer,
    pub find: gtk::SearchEntry,
    pub replace: gtk::Entry,
    pub count: gtk::Label,
    pub case: gtk::ToggleButton,
    pub words: gtk::ToggleButton,
    /// Only in the file being written; seen only in a project.
    pub here: gtk::ToggleButton,
    replacing: gtk::Box,
}

fn action(label: &str, action: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(tr(label))
        .action_name(action)
        .build()
}

fn icon(name: &str, tooltip: &str, action: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(name)
        .tooltip_text(tr(tooltip))
        .action_name(action)
        .css_classes(["flat"])
        .build()
}

fn toggle(label: &str, tooltip: &str) -> gtk::ToggleButton {
    gtk::ToggleButton::builder()
        .label(label)
        .tooltip_text(tr(tooltip))
        .css_classes(["flat"])
        .build()
}

impl FindBar {
    pub fn new() -> Self {
        let find = gtk::SearchEntry::builder()
            .placeholder_text(tr("find-placeholder"))
            .search_delay(100)
            .width_chars(10)
            .max_width_chars(28)
            .build();
        let count = gtk::Label::builder()
            .css_classes(["dim-label", "numeric"])
            .width_chars(12)
            .build();
        let case = toggle("Aa", "find-case");
        let words = toggle("“ab”", "find-words");
        let here = toggle(&tr("find-here"), "find-here-use");
        here.set_visible(false);
        let replace = gtk::Entry::builder()
            .placeholder_text(tr("replace-placeholder"))
            .width_chars(10)
            .max_width_chars(28)
            .build();
        // One above the other, as wide as each other.
        let texts = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        texts.add_widget(&find);
        texts.add_widget(&replace);

        let replacing = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        replacing.append(&replace);
        replacing.append(&action("replace-one", "win.replace-one"));
        replacing.append(&action("replace-all", "win.replace-all"));

        // Tab goes from one text to the other, not through the buttons.
        for (from, to, key, state) in [
            (
                find.upcast_ref::<gtk::Widget>(),
                replace.upcast_ref::<gtk::Widget>(),
                gdk::Key::Tab,
                gdk::ModifierType::empty(),
            ),
            (
                replace.upcast_ref(),
                find.upcast_ref(),
                gdk::Key::ISO_Left_Tab,
                gdk::ModifierType::SHIFT_MASK,
            ),
        ] {
            let keys = gtk::EventControllerKey::new();
            keys.set_propagation_phase(gtk::PropagationPhase::Capture);
            let to = to.downgrade();
            keys.connect_key_pressed(move |_, pressed, _, held| {
                let held = held & gdk::ModifierType::SHIFT_MASK;
                match to.upgrade() {
                    Some(to) if pressed == key && held == state && to.is_mapped() => {
                        to.grab_focus();
                        glib::Propagation::Stop
                    }
                    _ => glib::Propagation::Proceed,
                }
            });
            from.add_controller(keys);
        }

        let first = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        first.append(&find);
        first.append(&icon(
            "go-up-symbolic",
            "find-previous",
            "win.find-previous",
        ));
        first.append(&icon("go-down-symbolic", "find-next", "win.find-next"));
        first.append(&case);
        first.append(&words);
        first.append(&here);
        first.append(&count);
        let rows = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .hexpand(true)
            .halign(gtk::Align::Center)
            .build();
        rows.append(&first);
        rows.append(&replacing);
        let content = gtk::Box::builder()
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .build();
        // As the toolbar: a narrow window is not held wide.
        let scroller = gtk::ScrolledWindow::builder()
            .child(&rows)
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_width(true)
            .hexpand(true)
            .build();
        content.append(&scroller);
        let close = icon("window-close-symbolic", "find-close", "win.find-close");
        close.set_valign(gtk::Align::Start);
        content.append(&close);
        let root = gtk::Revealer::builder().child(&content).build();
        let names = [
            (find.upcast_ref::<gtk::Widget>(), "find-placeholder"),
            (replace.upcast_ref(), "replace-placeholder"),
            (case.upcast_ref(), "find-case"),
            (words.upcast_ref(), "find-words"),
        ];
        for (widget, name) in names {
            widget.update_property(&[Property::Label(&tr(name))]);
        }
        // Tab does not stop at them.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let choices = [case.downgrade(), words.downgrade()];
        keys.connect_key_pressed(move |_, key, _, held| {
            let wanted = match key {
                gdk::Key::c | gdk::Key::C => &choices[0],
                gdk::Key::w | gdk::Key::W => &choices[1],
                _ => return glib::Propagation::Proceed,
            };
            let modifiers = gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::SHIFT_MASK
                | gdk::ModifierType::ALT_MASK;
            match wanted.upgrade() {
                Some(choice) if held & modifiers == gdk::ModifierType::ALT_MASK => {
                    choice.set_active(!choice.is_active());
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        root.add_controller(keys);
        Self {
            root,
            find,
            replace,
            count,
            case,
            words,
            here,
            replacing,
        }
    }

    /// Shows the bar, with or without the part to replace.
    pub fn open(&self, replacing: bool, text: Option<&str>) {
        self.replacing.set_visible(replacing);
        self.root.set_reveal_child(true);
        if let Some(text) = text {
            self.find.set_text(text);
        }
        self.find.grab_focus();
        self.find.select_region(0, -1);
    }

    /// What to look for.
    pub fn query(&self) -> Query {
        Query {
            text: self.find.text().into(),
            match_case: self.case.is_active(),
            whole_words: self.words.is_active(),
        }
    }
}
