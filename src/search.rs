//! Finding text as it is seen on the page, whatever the Typst text looks like.

use std::ops::Range;

use typst::syntax::{LinkedNode, SyntaxKind, ast};
use unicode_normalization::char::compose;

use crate::syntax::{body, is_marked_block, is_raw_text, is_textual, wrapper};

/// What to look for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub match_case: bool,
    pub whole_words: bool,
}

/// A visible character and the place it comes from; `None` separates paragraphs.
pub(crate) type Glyph = Option<(char, Range<usize>)>;

/// The places where the text is, from the first to the last, without overlaps.
pub(crate) fn find(root: &LinkedNode, query: &Query) -> Vec<Range<usize>> {
    let typed = query.text.chars().map(|c| Some((c, 0..0))).collect();
    let needle: Vec<char> = composed(typed)
        .into_iter()
        .flatten()
        .map(|(c, _)| simplify(c, query.match_case))
        .collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut glyphs = Vec::new();
    collect(root, true, &mut glyphs);
    let glyphs = composed(glyphs);
    let letters: Vec<Option<char>> = glyphs
        .iter()
        .map(|g| g.as_ref().map(|(c, _)| simplify(*c, query.match_case)))
        .collect();
    let wordy = |at: Option<usize>| {
        at.and_then(|i| *letters.get(i)?)
            .is_some_and(char::is_alphanumeric)
    };
    let mut found = Vec::new();
    let mut at = 0;
    while at + needle.len() <= letters.len() {
        let end = at + needle.len();
        let same = letters[at..end]
            .iter()
            .zip(&needle)
            .all(|(a, b)| *a == Some(*b));
        let whole = !query.whole_words || !wordy(at.checked_sub(1)) && !wordy(Some(end));
        if same
            && whole
            && let (Some((_, first)), Some((_, last))) = (&glyphs[at], &glyphs[end - 1])
        {
            found.push(first.start..last.end);
            at = end;
        } else {
            at += 1;
        }
    }
    found
}

/// A letter and the accent written after it are one character.
fn composed(glyphs: Vec<Glyph>) -> Vec<Glyph> {
    let mut out: Vec<Glyph> = Vec::with_capacity(glyphs.len());
    for glyph in glyphs {
        if let (Some(Some((base, place))), Some((sign, end))) = (out.last_mut(), &glyph)
            && let Some(letter) = compose(*base, *sign)
        {
            *base = letter;
            place.end = end.end;
            continue;
        }
        out.push(glyph);
    }
    out
}

/// Typographic variants that nobody types in a search box count as the plain ones.
fn simplify(c: char, match_case: bool) -> char {
    let c = match c {
        '’' | '‘' => '\'',
        '“' | '”' => '"',
        c if c.is_whitespace() => ' ',
        c => c,
    };
    if match_case {
        c
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

/// The characters of the text; with `code`, also those of raw text.
pub(crate) fn collect(node: &LinkedNode, code: bool, out: &mut Vec<Glyph>) {
    for child in node.children() {
        let range = child.range();
        let kind = child.kind();
        if is_textual(&child) {
            let shown = match kind {
                SyntaxKind::Escape => child.cast::<ast::Escape>().map(|e| e.get()),
                SyntaxKind::Shorthand => child.cast::<ast::Shorthand>().map(|s| s.get()),
                _ => None,
            };
            match shown {
                Some(c) => out.push(Some((c, range))),
                None => out.extend(child.leaf_text().char_indices().map(|(i, c)| {
                    let start = range.start + i;
                    Some((c, start..start + c.len_utf8()))
                })),
            }
        } else if kind == SyntaxKind::Space && node.kind() == SyntaxKind::Markup {
            out.push(Some((' ', range)));
        } else if wrapper(&child).is_some() {
            // Styled text goes on with the text around it.
            if let Some(inner) = body(&child) {
                collect(&inner, code, out);
            }
        } else if kind == SyntaxKind::Raw {
            if code && is_raw_text(&child) {
                collect_raw(&child, out);
            } else {
                out.push(None);
            }
        } else if is_marked_block(kind) || matches!(kind, SyntaxKind::Markup | SyntaxKind::Parbreak)
        {
            out.push(None);
            collect(&child, code, out);
            out.push(None);
        } else {
            collect(&child, code, out);
        }
    }
}

fn collect_raw(raw: &LinkedNode, out: &mut Vec<Glyph>) {
    for part in raw.children() {
        match part.kind() {
            SyntaxKind::Text => {
                out.extend(part.leaf_text().char_indices().map(|(i, c)| {
                    let start = part.offset() + i;
                    Some((c, start..start + c.len_utf8()))
                }));
            }
            // Every line is alone.
            SyntaxKind::RawTrimmed => out.push(None),
            _ => {}
        }
    }
}
