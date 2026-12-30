//! The document as it is read aloud: only its words, letter by letter, each with its
//! place in the Typst text. Screen readers count letters, the document bytes.

use std::ops::Range;

use typst::syntax::{LinkedNode, Source};
use unicode_segmentation::UnicodeSegmentation;

use crate::model::Document;
use crate::search;

/// How much is read at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    Letter,
    Word,
    Sentence,
    Paragraph,
}

/// The words of a document; a line for each paragraph.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reading {
    letters: Vec<char>,
    /// Where each letter starts in the Typst text.
    places: Vec<usize>,
    /// Where the last one ends.
    end: usize,
}

impl Reading {
    fn new(source: &Source) -> Self {
        let mut glyphs = Vec::new();
        search::collect(&LinkedNode::new(source.root()), true, &mut glyphs);
        let mut reading = Self::default();
        // The end of a line of the file is a space only between two words.
        let trim = |reading: &mut Self| {
            if let (Some(' '), Some(place)) = (reading.letters.last(), reading.places.last())
                && source.text()[*place..].starts_with(['\n', '\r'])
            {
                reading.pop();
            }
        };
        for glyph in glyphs {
            match glyph {
                Some((letter, place)) => {
                    reading.letters.push(letter);
                    reading.places.push(place.start);
                    reading.end = place.end;
                }
                None => {
                    trim(&mut reading);
                    if reading.letters.last().is_some_and(|c| *c != '\n') {
                        reading.letters.push('\n');
                        reading.places.push(reading.end);
                    }
                }
            }
        }
        trim(&mut reading);
        if reading.letters.last() == Some(&'\n') {
            reading.pop();
        }
        reading
    }

    fn pop(&mut self) {
        self.letters.pop();
        self.end = self.places.pop().unwrap_or(self.end);
    }

    /// How many letters there are.
    pub fn len(&self) -> usize {
        self.letters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    /// The letter at a place of the Typst text, or the first one after it.
    pub fn letter(&self, place: usize) -> usize {
        self.places.partition_point(|p| *p < place)
    }

    /// The place in the Typst text of a letter.
    pub fn place(&self, letter: usize) -> usize {
        self.places.get(letter).copied().unwrap_or(self.end)
    }

    /// Some of the letters; what is past the end does not count.
    pub fn text(&self, letters: Range<usize>) -> String {
        let end = letters.end.min(self.len());
        self.letters[letters.start.min(end)..end].iter().collect()
    }

    /// The word, the sentence or the paragraph with a letter. A word has the space after
    /// it, as in the text fields of GTK.
    pub fn around(&self, letter: usize, piece: Piece) -> Range<usize> {
        let letter = letter.min(self.len());
        if piece == Piece::Letter {
            return letter..(letter + 1).min(self.len());
        }
        let start = self.letters[..letter].iter().rposition(|c| *c == '\n');
        let start = start.map_or(0, |at| at + 1);
        let end = self.letters[letter..].iter().position(|c| *c == '\n');
        let end = end.map_or(self.len(), |at| letter + at + 1);
        let paragraph = start..end;
        let text = self.text(paragraph.clone());
        let parts: Vec<&str> = match piece {
            Piece::Word => text.split_word_bounds().collect(),
            Piece::Sentence => text.split_sentence_bounds().collect(),
            Piece::Letter | Piece::Paragraph => return paragraph,
        };
        let mut found = start..start;
        for part in parts {
            // A space goes with the word before it.
            if found.end > letter && !part.trim().is_empty() {
                break;
            }
            if !part.trim().is_empty() {
                found.start = found.end;
            }
            found.end += part.chars().count();
        }
        found
    }

    /// What is different in another reading: where it starts, and where it ends in this
    /// one and in the other.
    pub fn changed(&self, new: &Self) -> (usize, usize, usize) {
        let (a, b) = (&self.letters, &new.letters);
        let start = a.iter().zip(b).take_while(|(a, b)| a == b).count();
        let same = a[start..].iter().rev().zip(b[start..].iter().rev());
        let tail = same.take_while(|(a, b)| a == b).count();
        (start, a.len() - tail, b.len() - tail)
    }
}

impl Document {
    /// The words of the document, for who listens to them.
    pub fn reading(&self) -> Reading {
        Reading::new(&Source::detached(self.text()))
    }
}
