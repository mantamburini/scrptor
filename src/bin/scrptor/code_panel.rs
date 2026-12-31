//! The side panel where the Typst code of the document can be edited.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::glib;
use gtk::prelude::*;

use crate::code_colors::Colors;
use crate::i18n::tr;
use crate::plain_words::plain;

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
    title: gtk::Label,
    /// Pieces of formula, shown when the code is one.
    pieces: gtk::FlowBox,
    pub view: gtk::TextView,
    pub wider: gtk::Button,
    colors: Rc<Colors>,
    error: gtk::Label,
    range: RefCell<Range<usize>>,
    /// The whole document is shown, however long it becomes.
    whole: Cell<bool>,
    /// The code as it is in the document.
    shown: RefCell<String>,
    /// The document did not take what was written.
    refused: Cell<bool>,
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
        view.update_property(&[Property::Label(&tr("code-title"))]);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&view)
            .vexpand(true)
            .has_frame(true)
            .build();
        let colors = Colors::new(&view, &scroller);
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
            .css_classes(["side"])
            .width_request(320)
            .visible(false)
            .build();
        let pieces = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(12)
            .visible(false)
            .build();
        pieces.update_property(&[Property::Label(&tr("formula-title"))]);
        root.append(&head);
        root.append(&pieces);
        root.append(&scroller);
        root.append(&error);
        Self {
            root,
            title,
            pieces,
            view,
            wider,
            colors,
            error,
            range: RefCell::default(),
            whole: Cell::new(false),
            shown: RefCell::default(),
            refused: Cell::new(false),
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
            // The code is read better than its picture.
            let code = piece.replace('|', "");
            button.update_property(&[Property::Label(code.trim())]);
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

    pub fn is_whole(&self) -> bool {
        self.whole.get()
    }

    /// Whether it shows one formula.
    pub fn is_formula(&self) -> bool {
        !self.whole.get() && self.shown.borrow().starts_with('$')
    }

    /// Shows a piece of the document, and in it the place of the caret.
    pub fn load(&self, text: &str, range: Range<usize>, caret: usize) {
        let code = text[range.clone()].to_owned();
        let formula = code.starts_with('$') && range != (0..text.len());
        self.pieces.set_visible(formula);
        self.title.set_text(&tr(match formula {
            true => "formula-title",
            false => "code-title",
        }));
        self.whole.set(range == (0..text.len()));
        self.wider.set_sensitive(!self.whole.get());
        self.loading.set(true);
        self.write(&code);
        self.loading.set(false);
        if range.contains(&caret) || caret == range.end {
            let buffer = self.view.buffer();
            let at = text[range.start..caret].chars().count();
            buffer.place_cursor(&buffer.iter_at_offset(at as i32));
            self.show_caret(0.1);
        }
        self.accepted(code, range);
    }

    /// The place of the caret of the panel in the document.
    pub fn caret(&self) -> usize {
        let buffer = self.view.buffer();
        let place = buffer.iter_at_mark(&buffer.get_insert());
        let before = buffer.text(&buffer.start_iter(), &place, true);
        self.range.borrow().start + before.len()
    }

    /// Marks the paragraph being edited; with `caret`, that of the page, goes there.
    pub fn track(&self, block: &Range<usize>, caret: Option<usize>) {
        let own = self.range.borrow().clone();
        let inside = |pos: usize| pos.clamp(own.start, own.end) - own.start;
        self.colors.mark(&(inside(block.start)..inside(block.end)));
        let shown = self.shown.borrow();
        if let Some(before) = caret.and_then(|caret| shown.get(..inside(caret))) {
            let buffer = self.view.buffer();
            let place = buffer.iter_at_offset(before.chars().count() as i32);
            buffer.place_cursor(&place);
            self.show_caret(0.15);
        }
    }

    /// Brings the caret in view. A panel that is just opening has no size yet, and scrolled
    /// now it would stay blank: it is done when it is on screen.
    fn show_caret(&self, margin: f64) {
        let view = self.view.clone();
        let scroll = move |view: &gtk::TextView| {
            view.scroll_to_mark(&view.buffer().get_insert(), margin, false, 0.0, 0.0);
        };
        if view.is_mapped() && view.height() > 0 {
            scroll(&view);
            return;
        }
        view.add_tick_callback(move |view, _| match view.height() > 0 {
            true => {
                scroll(view);
                glib::ControlFlow::Break
            }
            false => glib::ControlFlow::Continue,
        });
    }

    /// Changes only what is different, so that the rest stays where it is.
    fn write(&self, code: &str) {
        let buffer = self.view.buffer();
        let (start, end) = buffer.bounds();
        let old: Vec<char> = buffer.text(&start, &end, true).chars().collect();
        let new: Vec<char> = code.chars().collect();
        let same = |(a, b): &(&char, &char)| a == b;
        let head = old.iter().zip(&new).take_while(same).count();
        let tail = old[head..]
            .iter()
            .rev()
            .zip(new[head..].iter().rev())
            .take_while(same)
            .count();
        buffer.delete(
            &mut buffer.iter_at_offset(head as i32),
            &mut buffer.iter_at_offset((old.len() - tail) as i32),
        );
        let added: String = new[head..new.len() - tail].iter().collect();
        buffer.insert(&mut buffer.iter_at_offset(head as i32), &added);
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

    /// Whether the document refused what is written here.
    pub fn is_refused(&self) -> bool {
        self.refused.get() && self.changed().is_some()
    }

    /// Forgets that something was refused; true if it was.
    pub fn forgive(&self) -> bool {
        let refused = self.refused.replace(false);
        if refused {
            self.show_error(None);
        }
        refused
    }

    /// The document has not taken the change, for this reason.
    pub fn refuse(&self, message: &str) {
        self.refused.set(true);
        self.show_error(Some(message));
    }

    /// The document has taken the change.
    pub fn accepted(&self, code: String, range: Range<usize>) {
        self.refused.set(false);
        self.shown.replace(code);
        self.range.replace(range);
        self.show_error(None);
    }

    /// Follows the document after an edit made elsewhere. Returns false if the code
    /// is not there any more.
    pub fn follow(&self, old_length: usize, text: &str) -> bool {
        let shown = self.shown.borrow();
        let mut range = self.range.borrow_mut();
        if self.whole.get() {
            return *shown == text;
        }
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
        self.error.set_text(&message.map(plain).unwrap_or_default());
        self.error.set_visible(message.is_some());
    }
}
