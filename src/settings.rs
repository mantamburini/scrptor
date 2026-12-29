//! Settings of the whole document: the `#set` rules at its beginning.
//!
//! Existing rules are changed in place, one argument at a time; whatever cannot be
//! read is left alone and reported as unknown.

use std::ops::Range;

use typst::syntax::{LinkedNode, SyntaxKind, ast};

use crate::syntax::{call_name, is_statement};

/// Millimetres in a centimetre, points in a centimetre and so on.
const POINTS_PER_CM: f64 = 72.0 / 2.54;

/// Page margins in centimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

/// The settings in force at the start of the document.
///
/// `None` means that the value is there but is too complex to be shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub paper: Option<String>,
    pub landscape: Option<bool>,
    pub margins: Option<Margins>,
    /// The numbering pattern; empty if pages are not numbered.
    pub numbering: Option<String>,
    pub font: Option<String>,
    /// In points.
    pub size: Option<f64>,
    pub language: Option<String>,
    pub justify: Option<bool>,
    /// Space between lines, in `em`.
    pub leading: Option<f64>,
}

/// A setting to change.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    Paper(String),
    Landscape(bool),
    Margins(Margins),
    Numbering(String),
    Font(String),
    Size(f64),
    Language(String),
    Justify(bool),
    Leading(f64),
}

/// A replacement of a range of the document.
pub(crate) type Replacement = (Range<usize>, String);

/// The rules and other statements before the first visible content.
struct Preamble<'a> {
    rules: Vec<LinkedNode<'a>>,
    /// Where a new rule goes, if there are other statements.
    end: Option<usize>,
}

fn preamble<'a>(root: &LinkedNode<'a>) -> Preamble<'a> {
    let mut found = Preamble {
        rules: Vec::new(),
        end: None,
    };
    for child in root.children() {
        let kind = child.kind();
        if is_statement(kind) {
            found.end = Some(child.range().end);
            if kind == SyntaxKind::SetRule {
                found.rules.push(child);
            }
        } else if kind == SyntaxKind::Semicolon {
            found.end = Some(child.range().end);
        } else if !(kind.is_trivia() || kind == SyntaxKind::Hash) {
            break;
        }
    }
    found
}

/// The arguments of the unconditional rules for `function`, the last rule first.
fn arguments<'a>(preamble: &Preamble<'a>, function: &str) -> Vec<LinkedNode<'a>> {
    preamble
        .rules
        .iter()
        .rev()
        .filter(|rule| {
            rule.cast::<ast::SetRule>()
                .is_some_and(|r| r.condition().is_none())
                && rule
                    .children()
                    .find(|c| c.kind() == SyntaxKind::Ident)
                    .is_some_and(|name| name.leaf_text() == function)
        })
        .filter_map(|rule| rule.children().find(|c| c.kind() == SyntaxKind::Args))
        .collect()
}

/// A named argument: the whole of it and its value.
pub(crate) fn named<'a>(
    args: &LinkedNode<'a>,
    name: &str,
) -> Option<(LinkedNode<'a>, LinkedNode<'a>)> {
    let pair = args
        .children()
        .filter(|c| c.kind() == SyntaxKind::Named)
        .find(|c| {
            c.children()
                .next()
                .is_some_and(|key| key.leaf_text() == name)
        })?;
    let value = pair.children().next_back()?;
    Some((pair, value))
}

fn value<'a>(rules: &[LinkedNode<'a>], name: &str) -> Option<LinkedNode<'a>> {
    rules
        .iter()
        .find_map(|args| named(args, name))
        .map(|(_, value)| value)
}

/// The paper given without a name: `#set page("a4")`.
fn plain_paper<'a>(rules: &[LinkedNode<'a>]) -> Option<LinkedNode<'a>> {
    rules
        .iter()
        .find_map(|args| args.children().find(|c| c.kind() == SyntaxKind::Str))
}

pub(crate) fn string(node: &LinkedNode) -> Option<String> {
    node.cast::<ast::Str>().map(|s| s.get().to_string())
}

fn boolean(node: &LinkedNode) -> Option<bool> {
    node.cast::<ast::Bool>().map(|b| b.get())
}

/// A length in points, or in `em` if `relative`.
pub(crate) fn length(node: &LinkedNode, relative: bool) -> Option<f64> {
    if node.kind() != SyntaxKind::Numeric {
        return None;
    }
    let text = node.leaf_text();
    let split = text.find(|c: char| c.is_ascii_alphabetic() || c == '%')?;
    let number: f64 = text[..split].parse().ok()?;
    let unit = match (&text[split..], relative) {
        ("em", true) => 1.0,
        ("pt", false) => 1.0,
        ("mm", false) => POINTS_PER_CM / 10.0,
        ("cm", false) => POINTS_PER_CM,
        ("in", false) => 72.0,
        _ => return None,
    };
    Some(number * unit)
}

fn margins(node: &LinkedNode, automatic: f64) -> Option<Margins> {
    let cm = |n: &LinkedNode| match n.kind() {
        SyntaxKind::Auto => Some(automatic),
        _ => length(n, false).map(|points| round(points / POINTS_PER_CM)),
    };
    if let Some(all) = cm(node) {
        return Some(Margins {
            top: all,
            bottom: all,
            left: all,
            right: all,
        });
    }
    if node.kind() != SyntaxKind::Dict {
        return None;
    }
    let mut sides = [None; 7];
    const NAMES: [&str; 7] = ["top", "bottom", "left", "right", "x", "y", "rest"];
    for pair in node.children().filter(|c| c.kind() == SyntaxKind::Named) {
        let key = pair.children().next()?;
        let index = NAMES.iter().position(|n| key.leaf_text() == *n)?;
        sides[index] = Some(cm(&pair.children().next_back()?)?);
    }
    let [top, bottom, left, right, x, y, rest] = sides;
    let rest = rest.unwrap_or(automatic);
    Some(Margins {
        top: top.or(y).unwrap_or(rest),
        bottom: bottom.or(y).unwrap_or(rest),
        left: left.or(x).unwrap_or(rest),
        right: right.or(x).unwrap_or(rest),
    })
}

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Reads the settings of a document.
pub fn read(root: &LinkedNode) -> Settings {
    let preamble = preamble(root);
    let page = arguments(&preamble, "page");
    let text = arguments(&preamble, "text");
    let par = arguments(&preamble, "par");

    let free = value(&page, "width").is_some() || value(&page, "height").is_some();
    let paper = value(&page, "paper").or_else(|| plain_paper(&page));
    // Typst uses 2.5/21 of the shorter side.
    let automatic = match paper.as_ref().and_then(string).as_deref() {
        Some("a3") => 3.54,
        Some("a5") => 1.76,
        Some("us-letter" | "us-legal") => 2.57,
        _ => 2.5,
    };
    Settings {
        paper: match paper {
            _ if free => None,
            Some(node) => string(&node),
            None => Some("a4".into()),
        },
        landscape: value(&page, "flipped").map_or(Some(false), |n| boolean(&n)),
        margins: match value(&page, "margin") {
            Some(node) => margins(&node, automatic),
            None => Some(Margins {
                top: automatic,
                bottom: automatic,
                left: automatic,
                right: automatic,
            }),
        },
        numbering: match value(&page, "numbering") {
            Some(node) if node.kind() == SyntaxKind::None => Some(String::new()),
            Some(node) => string(&node),
            None => Some(String::new()),
        },
        font: match value(&text, "font") {
            // The first of the list is the one normally used.
            Some(node) if node.kind() == SyntaxKind::Array => node
                .children()
                .find(|c| c.kind() == SyntaxKind::Str)
                .and_then(|c| string(&c)),
            Some(node) => string(&node),
            None => Some("Libertinus Serif".into()),
        },
        size: value(&text, "size").map_or(Some(11.0), |n| length(&n, false)),
        language: value(&text, "lang").map_or(Some("en".into()), |n| string(&n)),
        justify: value(&par, "justify").map_or(Some(false), |n| boolean(&n)),
        leading: value(&par, "leading").map_or(Some(0.65), |n| length(&n, true)),
    }
}

pub(crate) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

pub(crate) fn number(value: f64) -> String {
    round(value).to_string()
}

fn margins_value(m: &Margins) -> String {
    let cm = |v: f64| format!("{}cm", number(v));
    if m.top == m.bottom && m.left == m.right {
        if m.top == m.left {
            return cm(m.top);
        }
        return format!("(x: {}, y: {})", cm(m.left), cm(m.top));
    }
    format!(
        "(top: {}, bottom: {}, left: {}, right: {})",
        cm(m.top),
        cm(m.bottom),
        cm(m.left),
        cm(m.right)
    )
}

/// The edits that change a setting.
pub(crate) fn change(root: &LinkedNode, setting: &Setting) -> Vec<Replacement> {
    let (function, name, new) = match setting {
        Setting::Paper(paper) => ("page", "paper", quoted(paper)),
        Setting::Landscape(on) => ("page", "flipped", on.to_string()),
        Setting::Margins(margins) => ("page", "margin", margins_value(margins)),
        Setting::Numbering(pattern) if pattern.is_empty() => ("page", "numbering", "none".into()),
        Setting::Numbering(pattern) => ("page", "numbering", quoted(pattern)),
        Setting::Font(font) => ("text", "font", quoted(font)),
        Setting::Size(points) => ("text", "size", format!("{}pt", number(*points))),
        Setting::Language(code) => ("text", "lang", quoted(code)),
        Setting::Justify(on) => ("par", "justify", on.to_string()),
        Setting::Leading(em) => ("par", "leading", format!("{}em", number(*em))),
    };
    let preamble = preamble(root);
    let rules = arguments(&preamble, function);
    let mut edits = Vec::new();
    if name == "paper" {
        // An explicit size would win over the paper.
        for args in &rules {
            for side in ["width", "height"] {
                if let Some((pair, _)) = named(args, side) {
                    edits.push((without_comma(args, &pair), String::new()));
                }
            }
        }
    }
    let existing = value(&rules, name).or_else(|| {
        if name == "paper" {
            plain_paper(&rules)
        } else {
            None
        }
    });
    if let Some(node) = existing {
        edits.push((node.range(), new));
    } else if let Some(args) = rules.first() {
        edits.push(added(args, &format!("{name}: {new}")));
    } else {
        let rule = format!("#set {function}({name}: {new})");
        edits.push(match preamble.end {
            Some(end) => (end..end, format!("\n{rule}")),
            None => (0..0, format!("{rule}\n\n")),
        });
    }
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    edits
}

/// An argument together with the comma and the space that follow or precede it.
pub(crate) fn without_comma(args: &LinkedNode, pair: &LinkedNode) -> Range<usize> {
    let children: Vec<_> = args.children().collect();
    let index = children
        .iter()
        .position(|c| c.offset() == pair.offset())
        .unwrap_or(0);
    let mut range = pair.range();
    let mut comma = false;
    for next in &children[index + 1..] {
        if next.kind() == SyntaxKind::Comma && !comma {
            comma = true;
        } else if next.kind() != SyntaxKind::Space {
            break;
        }
        range.end = next.range().end;
    }
    range
}

/// Adds an argument at the end of the list.
pub(crate) fn added(args: &LinkedNode, argument: &str) -> Replacement {
    let close = args
        .children()
        .next_back()
        .map_or(args.range().end, |c| c.offset());
    let last = args
        .children()
        .filter(|c| !c.kind().is_trivia() && c.kind() != SyntaxKind::RightParen)
        .next_back();
    match last {
        Some(node) if node.kind() == SyntaxKind::LeftParen => (close..close, argument.to_owned()),
        Some(node) => {
            let at = node.range().end;
            let comma = if node.kind() == SyntaxKind::Comma {
                " "
            } else {
                ", "
            };
            (at..at, format!("{comma}{argument}"))
        }
        None => (close..close, argument.to_owned()),
    }
}

/// A colour given as `#rrggbb`.
pub(crate) fn color_code(color: &str) -> String {
    format!("rgb({})", quoted(color))
}

/// Reads a colour written with `rgb("#rrggbb")`, or black.
pub(crate) fn color(node: &LinkedNode) -> Option<String> {
    if node.kind() == SyntaxKind::Ident && node.leaf_text() == "black" {
        return Some("#000000".into());
    }
    if call_name(node)? != "rgb" {
        return None;
    }
    let args = node.children().next_back()?;
    let code = args.children().find_map(|c| string(&c))?;
    let digits = code.trim_start_matches('#').to_lowercase();
    match digits.len() {
        6 => Some(format!("#{digits}")),
        3 => Some(
            digits
                .chars()
                .fold("#".into(), |out: String, c| format!("{out}{c}{c}")),
        ),
        _ => None,
    }
    .filter(|_| digits.chars().all(|c| c.is_ascii_hexdigit()))
}
