//! Settings of the whole document: the `#set` rules at its beginning.
//!
//! Existing rules are changed in place, one argument at a time; whatever cannot be
//! read is left alone and reported as unknown.

use std::ops::Range;

use typst::syntax::{LinkedNode, SyntaxKind, ast};

use crate::model::escape_all;
use crate::syntax::{body, call_name, is_statement};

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
    pub columns: Option<usize>,
    /// The numbering pattern; empty if pages are not numbered.
    pub numbering: Option<String>,
    pub font: Option<String>,
    /// In points.
    pub size: Option<f64>,
    pub language: Option<String>,
    pub justify: Option<bool>,
    /// `auto`, only in justified text, `true` or `false`.
    pub hyphenate: Option<String>,
    /// Space between lines, in `em`.
    pub leading: Option<f64>,
    /// Space between paragraphs, in `em`.
    pub spacing: Option<f64>,
    /// Indentation of the first line, in `em`.
    pub indent: Option<f64>,
    /// Where page numbers are: `center`, `right + top`…
    pub number_place: Option<String>,
    /// The plain text of the header and of the footer; empty if there is none.
    pub header: Option<String>,
    pub footer: Option<String>,
    /// The numbering pattern of headings; empty if they are not numbered.
    pub heading_numbering: Option<String>,
    /// Empty if it is the font of the text.
    pub heading_font: Option<String>,
    /// As `#rrggbb`.
    pub heading_color: Option<String>,
    /// The numbering pattern of the lists, with a sign for each level.
    pub list_numbering: Option<String>,
    /// The signs of the lists without numbers, one for each level.
    pub bullets: Option<String>,
}

/// A setting to change.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    Paper(String),
    Landscape(bool),
    Margins(Margins),
    Columns(usize),
    Numbering(String),
    Font(String),
    Size(f64),
    Language(String),
    Justify(bool),
    Hyphenate(String),
    Leading(f64),
    Spacing(f64),
    Indent(f64),
    NumberPlace(String),
    Header(String),
    Footer(String),
    HeadingNumbering(String),
    HeadingFont(String),
    HeadingColor(String),
    ListNumbering(String),
    Bullets(String),
}

/// The places for page numbers that can be chosen.
pub const NUMBER_PLACES: [&str; 6] = [
    "left",
    "center",
    "right",
    "left + top",
    "center + top",
    "right + top",
];

/// The signs of the lists when the document does not say.
pub const BULLETS: &str = "•‣–";

/// What `arguments` calls the rule `show heading: set text(…)`.
const HEADING_TEXT: &str = "heading text";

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
    // Whether we are still on the line of the last statement.
    let mut same_line = false;
    for child in root.children() {
        let kind = child.kind();
        let comment = matches!(kind, SyntaxKind::LineComment | SyntaxKind::BlockComment);
        if same_line && comment {
            found.end = Some(child.range().end);
        }
        same_line = is_statement(kind)
            || kind == SyntaxKind::Semicolon
            || same_line && kind.is_trivia() && !child.leaf_text().contains('\n');
        if is_statement(kind) {
            found.end = Some(child.range().end);
            if matches!(kind, SyntaxKind::SetRule | SyntaxKind::ShowRule) {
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
        .filter_map(|rule| {
            if function != HEADING_TEXT {
                return (rule.kind() == SyntaxKind::SetRule).then(|| rule.clone());
            }
            let mut parts = rule.children().filter(|c| !c.kind().is_trivia());
            (rule.kind() == SyntaxKind::ShowRule
                && parts.nth(1).is_some_and(|n| n.leaf_text() == "heading"))
            .then(|| rule.children().find(|c| c.kind() == SyntaxKind::SetRule))
            .flatten()
        })
        .filter(|rule| {
            rule.cast::<ast::SetRule>()
                .is_some_and(|r| r.condition().is_none())
                && rule
                    .children()
                    .find(|c| c.kind() == SyntaxKind::Ident)
                    .is_some_and(|name| {
                        name.leaf_text() == function.split(' ').next_back().unwrap_or(function)
                    })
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
        // `(3cm)` is the same as `3cm`.
        SyntaxKind::Parenthesized => n
            .children()
            .find_map(|c| length(&c, false))
            .map(|points| round(points / POINTS_PER_CM)),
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

/// The signs of a list, if each is a single letter.
fn signs(node: &LinkedNode) -> Option<String> {
    if node.kind() == SyntaxKind::Array {
        let items = node
            .children()
            .filter(|c| c.kind() == SyntaxKind::ContentBlock);
        return items.map(|c| signs(&c)).collect();
    }
    let sign = plain(node)?;
    (sign.chars().count() == 1).then_some(sign)
}

/// Reads the settings of a document.
pub fn read(root: &LinkedNode) -> Settings {
    let preamble = preamble(root);
    let page = arguments(&preamble, "page");
    let text = arguments(&preamble, "text");
    let par = arguments(&preamble, "par");
    let heading = arguments(&preamble, "heading");
    let heading_text = arguments(&preamble, HEADING_TEXT);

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
        columns: value(&page, "columns").map_or(Some(1), |n| {
            let number = (n.kind() == SyntaxKind::Int).then(|| source_text(&n))?;
            number.parse().ok()
        }),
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
        hyphenate: value(&text, "hyphenate").map_or(Some("auto".into()), |n| {
            let code = n.leaf_text().to_string();
            ["auto", "true", "false"]
                .contains(&code.as_str())
                .then_some(code)
        }),
        leading: value(&par, "leading").map_or(Some(0.65), |n| length(&n, true)),
        spacing: value(&par, "spacing").map_or(Some(1.2), |n| length(&n, true)),
        indent: value(&par, "first-line-indent").map_or(Some(0.0), |n| length(&n, true)),
        number_place: value(&page, "number-align").map_or(Some("center".into()), |n| {
            let place = source_text(&n).replace(" + bottom", "");
            NUMBER_PLACES.contains(&place.as_str()).then_some(place)
        }),
        header: value(&page, "header").map_or(Some(String::new()), |n| plain(&n)),
        footer: value(&page, "footer").map_or(Some(String::new()), |n| plain(&n)),
        heading_numbering: match value(&heading, "numbering") {
            Some(node) if node.kind() == SyntaxKind::None => Some(String::new()),
            Some(node) => string(&node),
            None => Some(String::new()),
        },
        heading_font: value(&heading_text, "font").map_or(Some(String::new()), |n| string(&n)),
        list_numbering: value(&arguments(&preamble, "enum"), "numbering")
            .map_or(Some("1.".into()), |n| string(&n)),
        bullets: value(&arguments(&preamble, "list"), "marker")
            .map_or(Some(BULLETS.into()), |n| signs(&n)),
        heading_color: value(&heading_text, "fill").map_or(Some("#000000".into()), |n| color(&n)),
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

/// The code of a node.
fn source_text(node: &LinkedNode) -> String {
    node.get().full_text().to_string()
}

/// Plain text as content.
fn content(text: &str) -> String {
    if text.is_empty() {
        "none".into()
    } else {
        format!("[{}]", escape_all(text))
    }
}

/// The text of a content block, if there is nothing else in it.
fn plain(node: &LinkedNode) -> Option<String> {
    if node.kind() == SyntaxKind::None {
        return Some(String::new());
    }
    let mut text = String::new();
    for part in body(node)?.children() {
        match part.kind() {
            SyntaxKind::Text | SyntaxKind::Space | SyntaxKind::SmartQuote => {
                text.push_str(part.leaf_text());
            }
            SyntaxKind::Escape => text.push(part.cast::<ast::Escape>()?.get()),
            _ => return None,
        }
    }
    Some(text)
}

/// The edits that change a setting.
pub(crate) fn change(root: &LinkedNode, setting: &Setting) -> Vec<Replacement> {
    let (function, name, new) = match setting {
        Setting::Paper(paper) => ("page", "paper", quoted(paper)),
        Setting::Landscape(on) => ("page", "flipped", on.to_string()),
        Setting::Margins(margins) => ("page", "margin", margins_value(margins)),
        Setting::Columns(count) => ("page", "columns", count.to_string()),
        Setting::Numbering(pattern) if pattern.is_empty() => ("page", "numbering", "none".into()),
        Setting::Numbering(pattern) => ("page", "numbering", quoted(pattern)),
        Setting::Font(font) => ("text", "font", quoted(font)),
        Setting::Size(points) => ("text", "size", format!("{}pt", number(*points))),
        Setting::Language(code) => ("text", "lang", quoted(code)),
        Setting::Justify(on) => ("par", "justify", on.to_string()),
        Setting::Hyphenate(when) => ("text", "hyphenate", when.clone()),
        Setting::Spacing(em) => ("par", "spacing", format!("{}em", number(*em))),
        Setting::Indent(em) => ("par", "first-line-indent", format!("{}em", number(*em))),
        Setting::NumberPlace(place) => ("page", "number-align", place.clone()),
        Setting::Header(text) => ("page", "header", content(text)),
        Setting::Footer(text) => ("page", "footer", content(text)),
        Setting::HeadingNumbering(pattern) if pattern.is_empty() => {
            ("heading", "numbering", "none".into())
        }
        Setting::HeadingNumbering(pattern) => ("heading", "numbering", quoted(pattern)),
        Setting::HeadingFont(font) => (HEADING_TEXT, "font", quoted(font)),
        Setting::HeadingColor(color) => (HEADING_TEXT, "fill", color_code(color)),
        Setting::ListNumbering(pattern) => ("enum", "numbering", quoted(pattern)),
        Setting::Bullets(signs) => ("list", "marker", {
            let signs: Vec<_> = signs.chars().map(|c| format!("[{c}]")).collect();
            match &signs[..] {
                [one] => one.clone(),
                _ => format!("({})", signs.join(", ")),
            }
        }),
        Setting::Leading(em) => ("par", "leading", format!("{}em", number(*em))),
    };
    let preamble = preamble(root);
    let rules = arguments(&preamble, function);
    let mut edits = Vec::new();
    if *setting == Setting::HeadingFont(String::new()) {
        // The font of the text again.
        return rules
            .iter()
            .filter_map(|args| Some((args, named(args, name)?.0)))
            .map(|(args, pair)| (without_comma(args, &pair), String::new()))
            .collect();
    }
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
        edits.extend(added(args, &format!("{name}: {new}")));
    } else {
        let rule = if function == HEADING_TEXT {
            format!("#show heading: set text({name}: {new})")
        } else {
            format!("#set {function}({name}: {new})")
        };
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
    if !comma {
        // The last one: the comma before it has nothing to divide any more.
        range.end = pair.range().end;
        for previous in children[..index].iter().rev() {
            match previous.kind() {
                SyntaxKind::Space => {}
                SyntaxKind::Comma => range.start = previous.offset(),
                _ => break,
            }
        }
    } else if children[index + 1..]
        .iter()
        .find(|c| c.kind() != SyntaxKind::Space && c.kind() != SyntaxKind::Comma)
        .is_some_and(|c| c.kind() == SyntaxKind::RightParen)
        && let Some(space) = index.checked_sub(1).map(|i| &children[i])
        && space.kind() == SyntaxKind::Space
        && let Some(end) = children[index + 1..]
            .iter()
            .find(|c| c.kind() == SyntaxKind::Comma)
    {
        // The last one of a list with lines: the bracket stays where it is.
        range = space.offset()..end.range().end;
    }
    range
}

/// Adds an argument at the end of the list, on a line of its own if the others are.
pub(crate) fn added(args: &LinkedNode, argument: &str) -> Vec<Replacement> {
    let parts: Vec<_> = args.children().collect();
    let close = parts.last().map_or(args.range().end, |c| c.offset());
    let last = parts
        .iter()
        .rposition(|c| !c.kind().is_trivia() && c.kind() != SyntaxKind::RightParen)
        .filter(|i| parts[*i].kind() != SyntaxKind::LeftParen);
    let Some(last) = last else {
        return vec![(close..close, argument.to_owned())];
    };
    let comma = parts[last].kind() == SyntaxKind::Comma;
    let item = parts[..last + usize::from(!comma)]
        .iter()
        .rposition(|c| !c.kind().is_trivia());
    // The new line and the spaces before the last one.
    let line = item
        .and_then(|i| parts.get(i.checked_sub(1)?))
        .filter(|c| c.kind() == SyntaxKind::Space && c.leaf_text().contains('\n'));
    let at = parts[last].range().end;
    let Some(line) = line else {
        let comma = if comma { " " } else { ", " };
        return vec![(at..at, format!("{comma}{argument}"))];
    };
    // The comment at the end of the line stays there.
    let end = parts[last + 1..]
        .iter()
        .take_while(|c| c.kind().is_trivia() && !c.leaf_text().contains('\n'))
        .filter(|c| c.kind() != SyntaxKind::Space)
        .last()
        .map_or(at, |c| c.range().end);
    let line = line.leaf_text();
    if comma {
        vec![(end..end, format!("{line}{argument},"))]
    } else if end == at {
        vec![(at..at, format!(",{line}{argument}"))]
    } else {
        vec![
            (at..at, ",".to_owned()),
            (end..end, format!("{line}{argument}")),
        ]
    }
}

/// The rule that lets tables in figures go on to the next page, if the document does
/// not say anything about it: Typst would cut them at the end of the page.
pub(crate) fn tables_across_pages(root: &LinkedNode) -> Option<Replacement> {
    let preamble = preamble(root);
    let known = preamble
        .rules
        .iter()
        .any(|rule| rule.kind() == SyntaxKind::ShowRule && mentions(rule, "breakable"));
    if known {
        return None;
    }
    let rule = "#show figure.where(kind: table): set block(breakable: true)";
    Some(match preamble.end {
        Some(end) => (end..end, format!("\n{rule}")),
        None => (0..0, format!("{rule}\n\n")),
    })
}

fn mentions(node: &LinkedNode, name: &str) -> bool {
    node.leaf_text() == name || node.children().any(|child| mentions(&child, name))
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
