//! The side panel where the Typst code of the document can be edited.

use std::cell::{Cell, RefCell};
use std::ops::Range;

use gtk::prelude::*;

use crate::i18n::tr;

/// The panel and the piece of document it shows.
pub struct CodePanel {
    pub root: gtk::Box,
    pub view: gtk::TextView,
    pub wider: gtk::Button,
    error: gtk::Label,
    range: RefCell<Range<usize>>,
    /// The code as it is in the document.
    shown: RefCell<String>,
    /// The program is writing in the panel, not the user.
    loading: Cell<bool>,
}

impl CodePanel {
    pub fn new() -> Self {
        let title = gtk::Label::builder()
            .label(tr("code-title"))
            .css_classes(["heading"])
            .xalign(0.0)
            .hexpand(true)
            .build();
        let wider = gtk::Button::builder()
            .icon_name("go-up-symbolic")
            .tooltip_text(tr("code-wider"))
            .css_classes(["flat"])
            .build();
        let close = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(tr("code-close"))
            .action_name("win.code-close")
            .css_classes(["flat"])
            .build();
        let head = gtk::Box::builder().spacing(6).build();
        head.append(&title);
        head.append(&wider);
        head.append(&close);

        let view = gtk::TextView::builder()
            .monospace(true)
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(8)
            .right_margin(8)
            .accepts_tab(true)
            .build();
        view.update_property(&[gtk::accessible::Property::Label(&tr("code-title"))]);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&view)
            .vexpand(true)
            .has_frame(true)
            .build();
        let error = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .selectable(true)
            .css_classes(["error"])
            .visible(false)
            .build();
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .width_request(300)
            .visible(false)
            .build();
        root.append(&head);
        root.append(&scroller);
        root.append(&error);
        Self {
            root,
            view,
            wider,
            error,
            range: RefCell::default(),
            shown: RefCell::default(),
            loading: Cell::new(false),
        }
    }

    pub fn is_open(&self) -> bool {
        self.root.is_visible()
    }

    pub fn range(&self) -> Range<usize> {
        self.range.borrow().clone()
    }

    /// Shows a piece of the document.
    pub fn load(&self, text: &str, range: Range<usize>) {
        let code = text[range.clone()].to_owned();
        self.wider.set_sensitive(range != (0..text.len()));
        self.loading.set(true);
        self.view.buffer().set_text(&code);
        self.loading.set(false);
        self.shown.replace(code);
        self.range.replace(range);
        self.show_error(None);
    }

    /// What the user wrote, if it differs from the document.
    pub fn changed(&self) -> Option<String> {
        if self.loading.get() || !self.is_open() {
            return None;
        }
        let buffer = self.view.buffer();
        let (start, end) = buffer.bounds();
        let code = buffer.text(&start, &end, true).to_string();
        (code != *self.shown.borrow()).then_some(code)
    }

    /// The document has taken the change.
    pub fn accepted(&self, code: String, range: Range<usize>) {
        self.shown.replace(code);
        self.range.replace(range);
        self.show_error(None);
    }

    /// Follows the document after an edit made elsewhere. Returns false if the code
    /// is not there any more.
    pub fn follow(&self, old_length: usize, text: &str) -> bool {
        let shown = self.shown.borrow();
        let mut range = self.range.borrow_mut();
        let moved = (range.start + text.len()).checked_sub(old_length);
        for start in [Some(range.start), moved].into_iter().flatten() {
            let candidate = start..start + shown.len();
            if text.get(candidate.clone()) == Some(shown.as_str()) {
                *range = candidate;
                return true;
            }
        }
        false
    }

    pub fn show_error(&self, message: Option<&str>) {
        self.error.set_text(message.unwrap_or_default());
        self.error.set_visible(message.is_some());
    }
}
