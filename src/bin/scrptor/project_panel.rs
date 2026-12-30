//! The panel of a project: its files in the order of the book, with their headings.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, glib, graphene};
use scrptor::project::{Project, Trouble};
use scrptor::references::Place;

use crate::i18n::{tr, tr_with};
use crate::menus;

/// What a row is about: a file, or a heading in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The position of the file among the parts of the project.
    pub part: usize,
    pub path: PathBuf,
    /// Where the heading starts; none for the file itself.
    pub heading: Option<usize>,
    text: String,
    level: usize,
    trouble: Option<Trouble>,
}

/// What a key asks for the file of a row.
const KEYS: [(gdk::Key, bool, &str); 5] = [
    (gdk::Key::Insert, false, "win.chapter-add"),
    (gdk::Key::F2, false, "win.chapter-rename"),
    (gdk::Key::Up, true, "win.chapter-up"),
    (gdk::Key::Down, true, "win.chapter-down"),
    (gdk::Key::Delete, false, "win.chapter-away"),
];

pub struct ProjectPanel {
    pub root: gtk::Box,
    pub list: gtk::ListBox,
    scroller: gtk::ScrolledWindow,
    lines: RefCell<Vec<Line>>,
    /// The file being written, as it is marked.
    active: RefCell<PathBuf>,
    /// The program is changing the list, not the user.
    updating: Cell<bool>,
    /// The part that the next command is about, if it was asked from the panel.
    chosen: Cell<Option<usize>>,
}

/// The files with their headings, as they follow each other in the book.
fn lines(project: &Project) -> Vec<Line> {
    let headings = project.outline();
    let mut out = Vec::new();
    if !project.parts().is_empty() {
        add(project, 0, &headings, &mut out);
    }
    out
}

fn add(project: &Project, index: usize, headings: &[(usize, Place)], out: &mut Vec<Line>) {
    let part = &project.parts()[index];
    let name = part.path.file_name().unwrap_or_default();
    out.push(Line {
        part: index,
        path: part.path.clone(),
        heading: None,
        text: name.to_string_lossy().into_owned(),
        level: part.depth,
        trouble: part.trouble,
    });
    let mut own = headings.iter().filter(|(p, _)| *p == index).peekable();
    let line = |place: &Place| Line {
        part: index,
        path: part.path.clone(),
        heading: Some(place.start),
        text: place.text.clone(),
        level: part.depth + place.level.clamp(1, 6),
        trouble: None,
    };
    let inside = project.parts().iter().enumerate();
    for (inner, child) in inside.filter(|(_, p)| p.parent == Some(index)) {
        while let Some((_, place)) = own.next_if(|(_, p)| p.start < child.include.start) {
            out.push(line(place));
        }
        add(project, inner, headings, out);
    }
    out.extend(own.map(|(_, place)| line(place)));
}

fn row(line: &Line) -> gtk::Box {
    let content = gtk::Box::builder()
        .spacing(6)
        .margin_start(12 * line.level as i32 + if line.heading.is_some() { 14 } else { 0 })
        .build();
    let label = gtk::Label::builder()
        .label(&line.text)
        .tooltip_text(&line.text)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .hexpand(true)
        .build();
    if line.heading.is_none() {
        let icon = match line.trouble {
            None => "text-x-generic-symbolic",
            Some(_) => "dialog-warning-symbolic",
        };
        content.append(&gtk::Image::from_icon_name(icon));
        label.add_css_class("caption-heading");
        let about = match line.trouble {
            None => line.path.display().to_string(),
            Some(trouble) => trouble_text(trouble, &line.text),
        };
        label.set_tooltip_text(Some(&about));
    }
    content.append(&label);
    content
}

/// What is wrong with a file that cannot be shown.
pub fn trouble_text(trouble: Trouble, name: &str) -> String {
    match trouble {
        Trouble::Missing => tr_with("chapter-missing", "file", name),
        Trouble::Circular => tr_with("chapter-circular", "file", name),
    }
}

impl ProjectPanel {
    pub fn new() -> Self {
        let list = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .build();
        list.update_property(&[gtk::accessible::Property::Label(&tr("chapter-list"))]);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let commands = gtk::Box::builder()
            .halign(gtk::Align::Center)
            .css_classes(["toolbar"])
            .build();
        for (icon, tip, action) in [
            ("list-add-symbolic", "tip-chapter-add", "win.chapter-add"),
            ("go-up-symbolic", "tip-chapter-up", "win.chapter-up"),
            ("go-down-symbolic", "tip-chapter-down", "win.chapter-down"),
            (
                "document-edit-symbolic",
                "tip-chapter-rename",
                "win.chapter-rename",
            ),
            (
                "list-remove-symbolic",
                "tip-chapter-away",
                "win.chapter-away",
            ),
        ] {
            let button = gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(tr(tip))
                .action_name(action)
                .focus_on_click(false)
                .css_classes(["flat"])
                .build();
            commands.append(&button);
        }
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .visible(false)
            .build();
        root.append(&scroller);
        root.append(&commands);
        Self {
            root,
            list,
            scroller,
            lines: RefCell::default(),
            active: RefCell::default(),
            updating: Cell::new(false),
            chosen: Cell::new(None),
        }
    }

    /// Shows the project, and marks the file being written and the heading above `caret`.
    pub fn update(&self, project: &Project, active: &std::path::Path, caret: usize) {
        let new = lines(project);
        let same = {
            let old = self.lines.borrow();
            let looks = |l: &Line| Line {
                heading: l.heading.map(|_| 0),
                ..l.clone()
            };
            old.len() == new.len() && old.iter().map(looks).eq(new.iter().map(looks))
        };
        self.updating.set(true);
        // Whoever is in the panel with the keys stays on the same file.
        let focused = self.has_keys();
        let kept = self.selected().filter(|_| focused);
        if !same {
            while let Some(row) = self.list.row_at_index(0) {
                self.list.remove(&row);
            }
            for line in &new {
                let shown = gtk::ListBoxRow::builder().child(&row(line)).build();
                let level = gtk::accessible::Property::Level(line.level as i32 + 1);
                let name = gtk::accessible::Property::Label(&line.text);
                shown.update_property(&[name, level]);
                self.list.append(&shown);
            }
        }
        let moved = *self.active.borrow() != active;
        if !same || moved {
            for (index, line) in new.iter().enumerate() {
                let Some(row) = self.list.row_at_index(index as i32) else {
                    continue;
                };
                if line.heading.is_none() && line.path == active {
                    row.add_css_class("active-file");
                } else {
                    row.remove_css_class("active-file");
                }
            }
            self.active.replace(active.to_owned());
        }
        let current = match &kept {
            Some(kept) => new
                .iter()
                .position(|l| l.path == kept.path && l.text == kept.text),
            None => None,
        };
        let above = |l: &Line| l.path == active && l.heading.is_none_or(|start| start <= caret);
        let current = current.or_else(|| {
            let part = new.iter().find(|l| l.path == active)?.part;
            new.iter().rposition(|l| l.part == part && above(l))
        });
        self.lines.replace(new);
        let row = current.and_then(|index| self.list.row_at_index(index as i32));
        self.list.select_row(row.as_ref());
        if let Some(row) = row.filter(|_| focused && !same) {
            row.grab_focus();
        }
        self.updating.set(false);
        if moved {
            self.show_active();
        }
    }

    /// Scrolls to the file being written, if it is out of sight, once the rows have a place.
    fn show_active(&self) {
        let (scroller, waited) = (self.scroller.clone(), Cell::new(0));
        self.list.add_tick_callback(move |list, _| {
            waited.set(waited.get() + 1);
            let mut row = list.first_child();
            while let Some(other) = row.take_if(|r| !r.has_css_class("active-file")) {
                row = other.next_sibling();
            }
            let current = list.selected_row();
            let (first, last) = match (&row, &current) {
                (Some(row), Some(last)) => (row, last.upcast_ref()),
                (Some(row), None) => (row, row),
                _ => return glib::ControlFlow::Break,
            };
            let place = |row: &gtk::Widget| row.compute_bounds(list).filter(|b| b.height() > 0.0);
            // New rows are given a place after the first time.
            let (Some(first), Some(last), 2..) = (place(first), place(last), waited.get()) else {
                return match waited.get() {
                    ..60 => glib::ControlFlow::Continue,
                    _ => glib::ControlFlow::Break,
                };
            };
            let sight = scroller.vadjustment();
            let (start, height) = (sight.value(), sight.page_size());
            let (top, bottom) = (f64::from(first.y()), f64::from(last.y() + last.height()));
            if top < start || bottom > start + height {
                // With something of what is before; a long chapter is where the caret is.
                sight.set_value((top - height / 4.0).max(bottom - height));
            }
            glib::ControlFlow::Break
        });
    }

    /// Whether the keyboard is in the list.
    pub fn has_keys(&self) -> bool {
        self.root.is_mapped() && self.list.focus_child().is_some_and(|row| row.has_focus())
    }

    /// Gives the keyboard to the current row; false if the panel is not seen.
    pub fn focus(&self) -> bool {
        let row = self.list.selected_row();
        let row = row.or_else(|| self.list.row_at_index(0));
        self.root.is_mapped() && row.is_some_and(|row| row.grab_focus())
    }

    /// A row was chosen with the arrows or with the right button.
    pub fn connect_moved(self: &Rc<Self>, go: impl Fn(Line) + 'static) {
        let panel = Rc::downgrade(self);
        self.list.connect_row_selected(move |_, row| {
            if let (Some(panel), Some(row)) = (panel.upgrade(), row)
                && !panel.updating.get()
                && let Some(line) = panel.line(row)
            {
                go(line);
            }
        });
    }

    pub fn line(&self, row: &gtk::ListBoxRow) -> Option<Line> {
        let index = usize::try_from(row.index()).ok()?;
        self.lines.borrow().get(index).cloned()
    }

    fn selected(&self) -> Option<Line> {
        self.list.selected_row().and_then(|row| self.line(&row))
    }

    /// The part that a command is about: the one it was asked on in the panel, or else the
    /// first with the file being written.
    pub fn part(&self) -> Option<usize> {
        let selected = || self.selected().map(|line| line.part);
        self.chosen
            .take()
            .or_else(|| selected().filter(|_| self.has_keys()))
    }

    /// The right button and the keys give commands for the file of a row.
    pub fn connect_commands(self: &Rc<Self>) {
        let panel = Rc::downgrade(self);
        self.list.connect_map(move |_| {
            if let Some(panel) = panel.upgrade() {
                panel.show_active();
            }
        });
        let menu = gtk::PopoverMenu::from_model(Some(&menus::chapters()));
        menu.set_has_arrow(false);
        menu.set_parent(&self.root);
        let panel = Rc::downgrade(self);
        // Opened with the keys, it gives them back to the list.
        let by_keys = Rc::new(Cell::new(false));
        let opened = by_keys.clone();
        menu.connect_closed(move |_| {
            if opened.take() {
                let panel = panel.clone();
                glib::idle_add_local_once(move || {
                    if let Some(panel) = panel.upgrade() {
                        panel.focus();
                    }
                });
            }
            // The command comes after the menu is closed.
            let panel = panel.clone();
            glib::timeout_add_local_once(Duration::from_millis(300), move || {
                if let Some(panel) = panel.upgrade() {
                    panel.chosen.set(None);
                }
            });
        });
        let click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .build();
        let (panel, popup) = (Rc::downgrade(self), menu.clone());
        click.connect_pressed(move |_, _, x, y| {
            if let Some(panel) = panel.upgrade()
                && let Some(row) = panel.list.row_at_y(y as i32)
            {
                panel.open_menu(&popup, &row, x as f32, y as f32);
            }
        });
        self.list.add_controller(click);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let panel = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, held| {
            let Some(panel) = panel.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let Some(row) = panel.list.focus_child().and_downcast::<gtk::ListBoxRow>() else {
                return glib::Propagation::Proceed;
            };
            let alt = held.contains(gdk::ModifierType::ALT_MASK);
            let shift = held.contains(gdk::ModifierType::SHIFT_MASK);
            if key == gdk::Key::Menu || (key == gdk::Key::F10 && shift) {
                let bounds = row.compute_bounds(&panel.list);
                let y = bounds.map_or(0.0, |b| b.y() + b.height() / 2.0);
                by_keys.set(true);
                panel.open_menu(&menu, &row, 40.0, y);
                return glib::Propagation::Stop;
            }
            let asked = KEYS.iter().find(|(k, with, _)| *k == key && *with == alt);
            let Some((_, _, action)) = asked else {
                return glib::Propagation::Proceed;
            };
            panel.list.select_row(Some(&row));
            panel.chosen.set(panel.line(&row).map(|line| line.part));
            let _ = panel.list.activate_action(action, None);
            glib::Propagation::Stop
        });
        self.list.add_controller(keys);
    }

    fn open_menu(&self, menu: &gtk::PopoverMenu, row: &gtk::ListBoxRow, x: f32, y: f32) {
        self.list.select_row(Some(row));
        let line = self.line(row);
        self.chosen.set(line.as_ref().map(|line| line.part));
        let commands = menus::chapters();
        if line.is_some_and(|line| line.heading.is_some()) {
            commands.prepend_section(None, &menus::sections());
        }
        menu.set_menu_model(Some(&commands));
        let point = graphene::Point::new(x, y);
        let point = self.list.compute_point(&self.root, &point);
        let (x, y) = point.map_or((0, 0), |p| (p.x() as i32, p.y() as i32));
        menu.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
        menu.popup();
    }
}
