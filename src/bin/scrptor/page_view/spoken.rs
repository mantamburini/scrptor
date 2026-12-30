//! The page as a text field for a screen reader: words, caret, selection.
//!
//! Offsets are counted in letters of the [`Reading`]. Nothing is computed until a screen
//! reader asks for something the first time.

use std::rc::Rc;

use gtk::{AccessibleTextContentChange as Change, AccessibleTextGranularity as Granularity};
use scrptor::reading::{Piece, Reading};

use super::*;

/// What there is to read.
#[derive(Default)]
pub struct Words {
    pub reading: Reading,
    /// The Typst text, and the places in it.
    pub text: String,
    pub caret: usize,
    pub selected: Vec<Range<usize>>,
    /// The cell or the like that the caret is in.
    pub around: Range<usize>,
}

impl Words {
    fn caret(&self) -> usize {
        self.reading.letter(self.caret)
    }

    fn selected(&self) -> Vec<Range<usize>> {
        let letters = |r: &Range<usize>| self.reading.letter(r.start)..self.reading.letter(r.end);
        let ranges = self.selected.iter().map(letters);
        ranges.filter(|r| !r.is_empty()).collect()
    }
}

type Source = Box<dyn Fn() -> Option<Words>>;

#[derive(Default)]
pub struct Spoken {
    /// Somebody has asked for the words.
    heard: Cell<bool>,
    words: RefCell<Rc<Words>>,
    source: RefCell<Option<Source>>,
    /// The words are those of the page shown.
    on_page: Cell<bool>,
}

impl Spoken {
    fn read(&self) -> Option<Words> {
        self.source.borrow().as_ref()?()
    }

    fn words(&self) -> Rc<Words> {
        if !self.heard.get()
            && let Some(words) = self.read()
        {
            self.heard.set(true);
            self.words.replace(Rc::new(words));
        }
        self.words.borrow().clone()
    }

    pub fn page_changed(&self) {
        self.on_page.set(false);
    }
}

impl imp::PageView {
    /// The line of the page with a letter, if the page is up to date.
    fn line(&self, words: &Words, letter: usize) -> Option<Range<usize>> {
        let layout = self.layout.borrow().clone()?;
        if !self.spoken.on_page.get() {
            return None;
        }
        let near = self.caret.get();
        let spot = match letter == words.caret() {
            true => near?,
            false => {
                let place = words.reading.place(letter);
                layout.map.locate(&words.text, place, near)?
            }
        };
        let edge = |end| {
            let place = layout
                .map
                .line_edge(&words.text, spot, end, &words.around)?;
            Some(words.reading.letter(place))
        };
        let (start, end) = (edge(false)?, edge(true)?);
        (start <= letter && letter <= end).then_some(start..end)
    }
}

impl AccessibleTextImpl for imp::PageView {
    fn contents(&self, start: u32, end: u32) -> Option<glib::Bytes> {
        let text = self
            .spoken
            .words()
            .reading
            .text(start as usize..end as usize);
        // Never nothing: GTK would not expect it.
        Some(glib::Bytes::from_owned(text))
    }

    fn contents_at(
        &self,
        offset: u32,
        granularity: Granularity,
    ) -> Option<(u32, u32, glib::Bytes)> {
        let words = self.spoken.words();
        let letter = (offset as usize).min(words.reading.len());
        let piece = match granularity {
            Granularity::Character => Piece::Letter,
            Granularity::Word => Piece::Word,
            Granularity::Sentence => Piece::Sentence,
            _ => Piece::Paragraph,
        };
        let line = (granularity == Granularity::Line)
            .then(|| self.line(&words, letter))
            .flatten();
        let range = line.unwrap_or_else(|| words.reading.around(letter, piece));
        let text = glib::Bytes::from_owned(words.reading.text(range.clone()));
        Some((range.start as u32, range.end as u32, text))
    }

    fn caret_position(&self) -> u32 {
        self.spoken.words().caret() as u32
    }

    fn selection(&self) -> Vec<gtk::AccessibleTextRange> {
        let ranges = self.spoken.words().selected();
        let range = |r: Range<usize>| gtk::AccessibleTextRange::new(r.start, r.len());
        ranges.into_iter().map(range).collect()
    }

    // Neither of the two can be empty: GTK reads the first name without looking.
    fn attributes(&self, _: u32) -> Vec<(gtk::AccessibleTextRange, glib::GString, glib::GString)> {
        let all = gtk::AccessibleTextRange::new(0, self.spoken.words().reading.len());
        vec![(all, "editable".into(), "true".into())]
    }

    fn default_attributes(&self) -> Vec<(glib::GString, glib::GString)> {
        vec![("editable".into(), "true".into())]
    }
}

impl PageView {
    /// Where the words come from, when somebody wants them.
    pub fn set_words(&self, source: impl Fn() -> Option<Words> + 'static) {
        self.imp().spoken.source.replace(Some(Box::new(source)));
    }

    /// Tells what has changed to who is listening. `on_page` says whether the page shown
    /// is that of the text.
    pub fn tell(&self, on_page: bool) {
        let spoken = &self.imp().spoken;
        spoken.on_page.set(on_page);
        if !spoken.heard.get() {
            return;
        }
        let Some(new) = spoken.read() else {
            return;
        };
        let old = spoken.words.borrow().clone();
        let (start, old_end, new_end) = old.reading.changed(&new.reading);
        let (moved, selected) = (old.caret() != new.caret(), old.selected() != new.selected());
        // While GTK is told, it asks for the words: the old ones, then the new ones.
        if start < old_end {
            self.update_contents(Change::Remove, start as u32, old_end as u32);
        }
        spoken.words.replace(Rc::new(new));
        if start < new_end {
            self.update_contents(Change::Insert, start as u32, new_end as u32);
        }
        if moved || start < old_end || start < new_end {
            self.update_caret_position();
        }
        if selected {
            self.update_selection_bound();
        }
    }
}
