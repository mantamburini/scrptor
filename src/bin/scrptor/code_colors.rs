//! The colours of the code in its panel, and the grey behind the paragraph being edited.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};
use typst::syntax::{LinkedNode, Source, Tag, highlight};

/// The colours, for a light and for a dark window.
const COLORS: [(&str, &str, &str); 8] = [
    ("comment", "#5c646d", "#a3abb3"),
    ("strong", "", ""),
    ("emph", "", ""),
    ("title", "#7a2ff0", "#c9a0ff"),
    ("sign", "#9c4a00", "#f0a35e"),
    ("keyword", "#c01c5c", "#ff7eb0"),
    ("function", "#1a5fb4", "#78aeed"),
    ("value", "#18703a", "#7ed69b"),
];

/// Behind the paragraph being edited.
const CURRENT: (&str, &str) = ("#e9e9ec", "#3a3a3e");

fn name(tag: Tag) -> Option<&'static str> {
    Some(match tag {
        Tag::Comment => "comment",
        Tag::Strong => "strong",
        Tag::Emph => "emph",
        Tag::Heading => "title",
        Tag::ListMarker | Tag::ListTerm | Tag::Escape | Tag::MathDelimiter => "sign",
        Tag::MathOperator | Tag::Keyword | Tag::Operator | Tag::Error => "keyword",
        Tag::Function | Tag::Interpolated => "function",
        Tag::Link | Tag::Raw | Tag::Label | Tag::Ref | Tag::Number | Tag::String => "value",
        Tag::Punctuation | Tag::MathGroupingParens => return None,
    })
}

pub struct Colors {
    view: gtk::TextView,
    source: RefCell<Source>,
    current: gtk::TextTag,
    /// The lines are going to be coloured.
    waiting: Cell<bool>,
}

impl Colors {
    pub fn new(view: &gtk::TextView, scroller: &gtk::ScrolledWindow) -> Rc<Self> {
        let table = view.buffer().tag_table();
        // The first is under the others and under the selection.
        let current = gtk::TextTag::new(Some("current"));
        table.add(&current);
        for (name, ..) in COLORS {
            let tag = gtk::TextTag::new(Some(name));
            match name {
                "strong" => tag.set_weight(700),
                "emph" => tag.set_style(gtk::pango::Style::Italic),
                "title" => tag.set_weight(700),
                _ => {}
            }
            table.add(&tag);
        }
        let colors = Rc::new(Self {
            view: view.clone(),
            source: RefCell::new(Source::detached("")),
            current,
            waiting: Cell::new(false),
        });
        let style = adw::StyleManager::default();
        colors.set_theme(style.is_dark());
        let this = Rc::downgrade(&colors);
        style.connect_dark_notify(move |style| {
            if let Some(this) = this.upgrade() {
                this.set_theme(style.is_dark());
            }
        });
        let this = Rc::downgrade(&colors);
        view.buffer().connect_changed(move |_| {
            if let Some(this) = this.upgrade() {
                this.paint_soon();
            }
        });
        let adjustment = scroller.vadjustment();
        for signal in ["value-changed", "changed"] {
            let this = Rc::downgrade(&colors);
            adjustment.connect_local(signal, false, move |_| {
                if let Some(this) = this.upgrade() {
                    this.paint_soon();
                }
                None
            });
        }
        colors
    }

    fn set_theme(&self, dark: bool) {
        let choose = |light: &'static str, night: &'static str| if dark { night } else { light };
        let table = self.view.buffer().tag_table();
        for (name, light, night) in COLORS.iter().filter(|(_, light, _)| !light.is_empty()) {
            if let Some(tag) = table.lookup(name) {
                tag.set_foreground(Some(choose(light, night)));
            }
        }
        let grey = gdk::RGBA::parse(choose(CURRENT.0, CURRENT.1)).ok();
        self.current.set_paragraph_background_rgba(grey.as_ref());
    }

    fn paint_soon(self: &Rc<Self>) {
        if !self.waiting.replace(true) {
            let this = self.clone();
            glib::idle_add_local_once(move || {
                this.waiting.set(false);
                this.paint();
            });
        }
    }

    /// Colours the lines that are seen: a long document would take too much.
    fn paint(&self) {
        if !self.view.is_mapped() {
            return;
        }
        let buffer = self.view.buffer();
        let (first, last) = buffer.bounds();
        let text = buffer.text(&first, &last, true);
        let mut source = self.source.borrow_mut();
        source.replace(&text);
        let seen = self.view.visible_rect();
        let (from, _) = self.view.line_at_y(seen.y());
        let (mut to, _) = self.view.line_at_y(seen.y() + seen.height());
        to.forward_line();
        for (name, ..) in COLORS {
            buffer.remove_tag_by_name(name, &from, &to);
        }
        // Typst counts bytes, the panel letters.
        let start = byte(&text, from.offset());
        let end = start + byte(&text[start..], to.offset() - from.offset());
        let mut found = Vec::new();
        collect(&LinkedNode::new(source.root()), &(start..end), &mut found);
        for (range, name) in found {
            let range = range.start.max(start)..range.end.min(end);
            let letters = |at: usize| from.offset() + text[start..at].chars().count() as i32;
            buffer.apply_tag_by_name(
                name,
                &buffer.iter_at_offset(letters(range.start)),
                &buffer.iter_at_offset(letters(range.end)),
            );
        }
    }

    /// Puts the grey behind some code of the panel, in bytes.
    pub fn mark(&self, range: &Range<usize>) {
        let buffer = self.view.buffer();
        let (first, last) = buffer.bounds();
        let text = buffer.text(&first, &last, true);
        buffer.remove_tag(&self.current, &first, &last);
        if let (Some(before), Some(inside)) = (text.get(..range.start), text.get(range.clone())) {
            let start = before.chars().count() as i32;
            let mut from = buffer.iter_at_offset(start);
            let mut to = buffer.iter_at_offset(start + inside.chars().count() as i32);
            // Whole lines, also when there is nothing in them yet.
            from.set_line_offset(0);
            to.forward_line();
            buffer.apply_tag(&self.current, &from, &to);
        }
    }
}

fn byte(text: &str, letters: i32) -> usize {
    let place = text.char_indices().nth(letters.max(0) as usize);
    place.map_or(text.len(), |(at, _)| at)
}

fn collect(node: &LinkedNode, seen: &Range<usize>, found: &mut Vec<(Range<usize>, &'static str)>) {
    let range = node.range();
    if range.end <= seen.start || seen.end <= range.start {
        return;
    }
    if let Some(name) = highlight(node).and_then(name) {
        found.push((range, name));
    }
    for child in node.children() {
        collect(&child, seen, found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The contrast between two colours, as the rules for web pages count it.
    fn contrast(a: &str, b: &str) -> f32 {
        let light = |color: &str| {
            let color = gdk::RGBA::parse(color).expect("a colour");
            let part = |v: f32| match v <= 0.04 {
                true => v / 12.92,
                false => ((v + 0.055) / 1.055).powf(2.4),
            };
            0.2126 * part(color.red()) + 0.7152 * part(color.green()) + 0.0722 * part(color.blue())
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn colours_are_read_also_on_the_current_paragraph() {
        for (name, light, dark) in COLORS.iter().filter(|(_, light, _)| !light.is_empty()) {
            assert!(contrast(light, CURRENT.0) >= 4.5, "{name}, light");
            assert!(contrast(dark, CURRENT.1) >= 4.5, "{name}, dark");
        }
    }
}
