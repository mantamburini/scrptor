//! The panel with the headings of the document, to move around.

use std::cell::RefCell;

use adw::prelude::*;
use scrptor::references::{Place, PlaceKind};

use crate::i18n::tr;

pub struct Outline {
    pub root: gtk::Box,
    pub list: gtk::ListBox,
    /// The headings shown.
    headings: RefCell<Vec<Place>>,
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
        let empty = gtk::Label::builder()
            .label(tr("outline-empty"))
            .wrap(true)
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
            .margin_start(8)
            .margin_end(8)
            .margin_top(8)
            .width_request(220)
            .visible(false)
            .build();
        root.append(&head);
        root.append(&scroller);
        Self {
            root,
            list,
            headings: RefCell::default(),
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
        if !same {
            self.list.remove_all();
            for place in &places {
                let label = gtk::Label::builder()
                    .label(&place.text)
                    .tooltip_text(&place.text)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .xalign(0.0)
                    .margin_start(14 * (place.level.clamp(1, 6) as i32 - 1))
                    .build();
                self.list.append(&label);
            }
        }
        let current = places.iter().rposition(|place| place.start <= caret);
        let row = current.and_then(|index| self.list.row_at_index(index as i32));
        self.list.select_row(row.as_ref());
        self.headings.replace(places);
    }

    /// Where the heading of a row starts.
    pub fn place(&self, row: &gtk::ListBoxRow) -> Option<usize> {
        let index = usize::try_from(row.index()).ok()?;
        self.headings.borrow().get(index).map(|place| place.start)
    }
}
