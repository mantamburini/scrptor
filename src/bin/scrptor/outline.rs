//! The panel with the headings of the document, to move around.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::accessible::Property;
use gtk::{gdk, glib, graphene};
use scrptor::references::{Place, PlaceKind};

use crate::i18n::tr;
use crate::menus;

pub struct Outline {
    pub root: gtk::Box,
    /// What is at the top: the name of the panel.
    pub title: gtk::Label,
    pub list: gtk::ListBox,
    pub scroller: gtk::ScrolledWindow,
    /// The headings shown.
    headings: RefCell<Vec<Place>>,
    /// The program is changing the list, not the user.
    updating: Cell<bool>,
}

impl Outline {
    pub fn new() -> Self {
        let title = gtk::Label::builder()
            .label(tr("outline-title"))
            .css_classes(["heading"])
            .xalign(0.0)
            .hexpand(true)
            .build();
        let close = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(tr("outline-close"))
            .action_name("win.outline")
            .css_classes(["flat"])
            .build();
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        head.append(&title);
        head.append(&close);
        let list = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .build();
        list.update_property(&[Property::Label(&tr("outline-title"))]);
        let empty = gtk::Label::builder()
            .label(tr("outline-empty"))
            .wrap(true)
            .xalign(0.0)
            .valign(gtk::Align::Start)
            .margin_top(12)
            .css_classes(["dim-label"])
            .build();
        list.set_placeholder(Some(&empty));
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .css_classes(["side"])
            .width_request(230)
            .visible(false)
            .build();
        root.append(&head);
        root.append(&scroller);
        Self {
            root,
            title,
            list,
            scroller,
            headings: RefCell::default(),
            updating: Cell::new(false),
        }
    }

    /// Shows the headings among `places` and marks the one that `caret` is under.
    pub fn update(&self, mut places: Vec<Place>, caret: usize) {
        places.retain(|place| place.kind == PlaceKind::Heading);
        let same = {
            let old = self.headings.borrow();
            let looks = |place: &Place| (place.level, place.text.clone());
            old.len() == places.len() && old.iter().map(looks).eq(places.iter().map(looks))
        };
        self.updating.set(true);
        // The rows made again would leave the keyboard to nobody.
        let focused = self.list.focus_child().is_some();
        if !same {
            // Not `remove_all`, which takes away also what an empty list says.
            while let Some(row) = self.list.row_at_index(0) {
                self.list.remove(&row);
            }
            for place in &places {
                let label = gtk::Label::builder()
                    .label(&place.text)
                    .tooltip_text(&place.text)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .xalign(0.0)
                    .margin_start(14 * (place.level.clamp(1, 6) as i32 - 1))
                    .build();
                match place.level {
                    1 => label.add_css_class("main"),
                    2 => {}
                    _ => label.add_css_class("dim-label"),
                }
                let row = gtk::ListBoxRow::builder().child(&label).build();
                let level = Property::Level(place.level as i32);
                row.update_property(&[Property::Label(&place.text), level]);
                self.list.append(&row);
            }
        }
        let current = places.iter().rposition(|place| place.start <= caret);
        let row = current.and_then(|index| self.list.row_at_index(index as i32));
        self.list.select_row(row.as_ref());
        self.headings.replace(places);
        if !same && focused && !self.focus() {
            self.root.child_focus(gtk::DirectionType::TabForward);
        }
        self.updating.set(false);
    }

    /// Gives the keyboard to the current heading, or to the first one; false if there
    /// is none to see.
    pub fn focus(&self) -> bool {
        let row = self.list.selected_row();
        let row = row.or_else(|| self.list.row_at_index(0));
        self.root.is_mapped() && row.is_some_and(|row| row.grab_focus())
    }

    /// The arrows in the list lead to the headings as a click does, without leaving it:
    /// the commands on sections are then for the one that is selected.
    pub fn connect_moved(self: &Rc<Self>, go: impl Fn(usize) + 'static) {
        let outline = Rc::downgrade(self);
        self.list.connect_row_selected(move |list, row| {
            if let (Some(outline), Some(row)) = (outline.upgrade(), row)
                && !outline.updating.get()
                && list.focus_child().is_some()
                && let Some(place) = outline.place(row)
            {
                go(place);
            }
        });
    }

    /// A heading dragged to another place takes its section there: `done` has the place
    /// of the heading and that of the one it goes before, or none for the end.
    pub fn connect_drag(self: &Rc<Self>, done: impl Fn(usize, Option<usize>) + 'static) {
        let source = gtk::DragSource::new();
        source.set_actions(gdk::DragAction::MOVE);
        let list = self.list.clone();
        source.connect_prepare(move |source, _, y| {
            let row = list.row_at_y(y as i32)?;
            let icon = gtk::WidgetPaintable::new(Some(&row));
            source.set_icon(Some(&icon), 8, 8);
            Some(gdk::ContentProvider::for_value(&row.index().to_value()))
        });
        self.list.add_controller(source);

        let target = gtk::DropTarget::new(i32::static_type(), gdk::DragAction::MOVE);
        let outline = Rc::downgrade(self);
        target.connect_motion(move |_, _, y| {
            if let Some(outline) = outline.upgrade() {
                outline.mark_place(Some(outline.gap(y)));
            }
            gdk::DragAction::MOVE
        });
        let outline = Rc::downgrade(self);
        target.connect_leave(move |_| {
            if let Some(outline) = outline.upgrade() {
                outline.mark_place(None);
            }
        });
        let outline = Rc::downgrade(self);
        target.connect_drop(move |_, value, _, y| {
            let Some(outline) = outline.upgrade() else {
                return false;
            };
            outline.mark_place(None);
            let start = |index: usize| outline.headings.borrow().get(index).map(|p| p.start);
            let from = value.get::<i32>().ok().and_then(|i| start(i as usize));
            let before = start(outline.gap(y));
            if let Some(from) = from {
                done(from, before);
            }
            from.is_some()
        });
        self.list.add_controller(target);
    }

    /// The row that something dropped at a height goes before.
    fn gap(&self, y: f64) -> usize {
        let count = self.headings.borrow().len();
        let Some(row) = self.list.row_at_y(y as i32) else {
            // The space above the first one, or under the last.
            return if y < 12.0 { 0 } else { count };
        };
        let middle = row
            .compute_bounds(&self.list)
            .map_or(0.0, |b| b.y() + b.height() / 2.0);
        row.index() as usize + usize::from(y as f32 > middle)
    }

    /// A line where the dragged heading would go.
    fn mark_place(&self, gap: Option<usize>) {
        let count = self.headings.borrow().len();
        for i in 0..count {
            let Some(row) = self.list.row_at_index(i as i32) else {
                continue;
            };
            let end = gap == Some(count) && i + 1 == count;
            for (class, on) in [("goes-before", gap == Some(i)), ("goes-after", end)] {
                if on {
                    row.add_css_class(class);
                } else {
                    row.remove_css_class(class);
                }
            }
        }
    }

    /// The right button chooses a heading, with the commands for its section.
    /// The Menu key and Shift+F10 do it for the row with the keyboard.
    pub fn connect_menu(self: &Rc<Self>, choose: impl Fn(usize) + 'static) {
        let menu = gtk::PopoverMenu::from_model(Some(&menus::sections()));
        menu.set_has_arrow(false);
        menu.set_parent(&self.root);
        // The keyboard goes back to the list: the row it was on may be another one now.
        let by_keys = Rc::new(Cell::new(false));
        let outline = Rc::downgrade(self);
        let opened = by_keys.clone();
        menu.connect_closed(move |_| {
            let outline = outline.clone();
            if opened.take() {
                glib::idle_add_local_once(move || {
                    if let Some(outline) = outline.upgrade() {
                        outline.focus();
                    }
                });
            }
        });
        let click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .build();
        let outline = Rc::downgrade(self);
        let open = Rc::new(move |x: f64, y: f64| {
            let Some(outline) = outline.upgrade() else {
                return;
            };
            let place = outline
                .list
                .row_at_y(y as i32)
                .and_then(|row| outline.place(&row));
            if let Some(place) = place {
                choose(place);
                let point = graphene::Point::new(x as f32, y as f32);
                let point = outline.list.compute_point(&outline.root, &point);
                let (x, y) = point.map_or((0, 0), |p| (p.x() as i32, p.y() as i32));
                menu.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
                menu.popup();
            }
        });
        let at = open.clone();
        click.connect_pressed(move |_, _, x, y| at(x, y));
        self.list.add_controller(click);
        let keys = gtk::EventControllerKey::new();
        let list = self.list.downgrade();
        keys.connect_key_pressed(move |_, key, _, held| {
            let shift = held.contains(gdk::ModifierType::SHIFT_MASK);
            if key != gdk::Key::Menu && !(key == gdk::Key::F10 && shift) {
                return glib::Propagation::Proceed;
            }
            let row = list.upgrade().and_then(|list| {
                let row = list.focus_child()?;
                row.compute_bounds(&list)
            });
            if let Some(row) = row {
                by_keys.set(true);
                open(24.0, f64::from(row.y() + row.height() / 2.0));
            }
            glib::Propagation::Stop
        });
        self.list.add_controller(keys);
    }

    /// Where the heading of a row starts.
    pub fn place(&self, row: &gtk::ListBoxRow) -> Option<usize> {
        let index = usize::try_from(row.index()).ok()?;
        self.headings.borrow().get(index).map(|place| place.start)
    }
}
