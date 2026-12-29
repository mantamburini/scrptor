//! The side panel where the Typst code of the document can be edited.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gtk::prelude::*;

use crate::i18n::tr;

/// Label and code of the pieces of formula; `|` is where the caret goes.
const PIECES: [(&str, &str); 28] = [
    ("a⁄b", "frac(|, )"),
    ("√", "sqrt(|)"),
    ("ⁿ√", "root(3, |)"),
    ("x²", "^(|)"),
    ("x₂", "_(|)"),
    ("∑", "sum_(i=1)^n |"),
    ("∏", "product_(i=1)^n |"),
    ("∫", "integral_a^b | dif x"),
    ("lim", "lim_(x -> oo) |"),
    ("( )", "lr((|))"),
    ("|x|", "abs(|)"),
    ("[ ]", "mat(|, ; , )"),
    ("{", "cases(|, )"),
    ("v⃗", "arrow(|)"),
    ("α", "alpha "),
    ("β", "beta "),
    ("γ", "gamma "),
    ("Δ", "Delta "),
    ("λ", "lambda "),
    ("π", "pi "),
    ("∞", "oo "),
    ("±", "plus.minus "),
    ("·", "dot "),
    ("≤", "<= "),
    ("≥", ">= "),
    ("≠", "!= "),
    ("→", "-> "),
    ("∈", "in "),
];

/// The panel and the piece of document it shows.
pub struct CodePanel {
    pub root: gtk::Box,
    /// Pieces of formula, shown when the code is one.
    pieces: gtk::FlowBox,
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
        let pieces = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(12)
            .visible(false)
            .build();
        root.append(&head);
        root.append(&pieces);
        root.append(&scroller);
        root.append(&error);
        Self {
            root,
            pieces,
            view,
            wider,
            error,
            range: RefCell::default(),
            shown: RefCell::default(),
            loading: Cell::new(false),
        }
    }

    /// Fills the palette of formulas; to call once.
    pub fn connect_pieces(self: &Rc<Self>) {
        for (label, piece) in PIECES {
            let button = gtk::Button::builder()
                .label(label)
                .tooltip_text(piece.replace('|', ""))
                .css_classes(["flat"])
                .build();
            let panel = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(panel) = panel.upgrade() {
                    panel.insert(piece);
                }
            });
            self.pieces.append(&button);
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
        self.pieces.set_visible(code.starts_with('$'));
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

    /// Selects a formula without its delimiters, to write another in its place.
    pub fn select_inside(&self) {
        let buffer = self.view.buffer();
        let code = self.shown.borrow();
        let inner = code.trim_matches(['$', ' ']);
        let start = code.find(inner).map_or(0, |at| code[..at].chars().count());
        let end = start + inner.chars().count();
        buffer.select_range(
            &buffer.iter_at_offset(start as i32),
            &buffer.iter_at_offset(end as i32),
        );
    }

    /// Writes a piece of formula at the caret, around the selection if there is one:
    /// `|` is where it goes, or where the caret stays.
    fn insert(&self, piece: &str) {
        let buffer = self.view.buffer();
        let selected = match buffer.selection_bounds() {
            Some((start, end)) => buffer.text(&start, &end, true).to_string(),
            None => String::new(),
        };
        let (before, after) = piece.split_once('|').unwrap_or((piece, ""));
        buffer.begin_user_action();
        buffer.delete_selection(true, true);
        buffer.insert_at_cursor(&format!("{before}{selected}{after}"));
        buffer.end_user_action();
        let mut place = buffer.iter_at_mark(&buffer.get_insert());
        place.backward_chars(after.chars().count() as i32);
        buffer.place_cursor(&place);
        self.view.grab_focus();
    }

    pub fn show_error(&self, message: Option<&str>) {
        self.error.set_text(message.unwrap_or_default());
        self.error.set_visible(message.is_some());
    }
}
