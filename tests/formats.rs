//! Formats of characters, put on any selection and taken away again: only the selected
//! letters change, the state is what the toolbar says, and the code goes back to what it
//! was.
//!
//! `FORMATS_ROUNDS=20000 FORMATS_SEED=7 cargo test --test formats` looks for longer.

use std::collections::BTreeMap;

use scrptor::engine::{Engine, Layout};
use scrptor::model::{Document, Look, PLACEHOLDER};
use scrptor::syntax::Style;
use typst::layout::{Frame, FrameItem};

const STARTS: [&str; 15] = [
    "Alpha beta gamma, delta.",
    "First one here.\n\nSecond line there.\n\nThird and last.",
    "= A title here\n\nText below it.\n\n== Other title\n\nMore words.",
    "Before\n\n- one item\n- two items\n  - inner one\n\nAfter",
    "+ first thing\n+ second thing\n\n/ Term: what it means\n/ Other: more words",
    "Words with a note#footnote[Small note here.] and more after it.",
    "See @tab and #link(\"https://x.org\")[the site] or $a + b$ here.\n\n#figure(rect(), caption: [A small box]) <tab>",
    "#table(\n  columns: 2,\n  [one cell], [two],\n  [three], [four words here],\n)",
    "#align(center)[Middle words]\n\n#align(right)[\n  First.\n\n  Second.\n]",
    "One *bold word* and _slanted words_ here, *_both of them_* too.",
    "Now *bold with _slanted_ in it* and _slanted with *bold* in it_ then #underline[*bold*] end.",
    "#text(size: 9pt)[Small #text(fill: rgb(\"#ff0000\"))[red] words] with #text(size: 9pt, fill: rgb(\"#ff0000\"))[*both*] and #text(font: \"DejaVu Sans Mono\")[a font].",
    "#text(size: 9pt)[\n  First of two.\n\n  *Second* of two.\n]\n\nOut of it.",
    "Lines \\\nbroken \\\nby hand, isn't \"it\" so -- yes...",
    "#text(size: 14pt)[Big words] and #text(fill: rgb(\"#0000ff\"))[blue] with #highlight[light] ones.",
];

/// What can be put on: its name, on, off.
type Change = (&'static str, fn(&mut Document), fn(&mut Document));

const CHANGES: &[Change] = &[
    (
        "bold",
        |d| _ = d.toggle(Style::Bold),
        |d| _ = d.toggle(Style::Bold),
    ),
    (
        "italic",
        |d| _ = d.toggle(Style::Italic),
        |d| _ = d.toggle(Style::Italic),
    ),
    (
        "underline",
        |d| _ = d.toggle(Style::Underline),
        |d| _ = d.toggle(Style::Underline),
    ),
    (
        "highlight",
        |d| _ = d.toggle(Style::Highlight),
        |d| _ = d.toggle(Style::Highlight),
    ),
    (
        "size",
        |d| _ = d.set_look(&Look::Size(Some(20.0))),
        |d| _ = d.set_look(&Look::Size(None)),
    ),
    (
        "color",
        |d| _ = d.set_look(&Look::Color(Some("#ff0000".into()))),
        |d| _ = d.set_look(&Look::Color(None)),
    ),
    (
        "font",
        |d| _ = d.set_look(&Look::Font(Some("DejaVu Sans Mono".into()))),
        |d| _ = d.set_look(&Look::Font(None)),
    ),
];

fn is_on(doc: &Document, name: &str) -> bool {
    match name {
        "bold" => doc.has_style(Style::Bold),
        "italic" => doc.has_style(Style::Italic),
        "underline" => doc.has_style(Style::Underline),
        "highlight" => doc.has_style(Style::Highlight),
        "size" => doc.looks().size == Some(20.0),
        "color" => doc.looks().color.as_deref() == Some("#ff0000"),
        _ => doc.looks().font.as_deref() == Some("DejaVu Sans Mono"),
    }
}

/// The letters of the page with all that can be seen of each.
fn letters(layout: &Layout) -> Vec<(char, String)> {
    fn walk(frame: &Frame, out: &mut Vec<(char, String)>) {
        for (_, item) in frame.items() {
            match item {
                FrameItem::Group(group) => walk(&group.frame, out),
                FrameItem::Text(text) => {
                    let info = text.font.info();
                    let look = format!(
                        "{:.1} {} {} {} {:?}",
                        text.size.to_pt(),
                        info.family,
                        info.variant.weight.to_number() >= 600,
                        info.variant.style != typst::text::FontStyle::Normal,
                        text.fill,
                    );
                    let seen = text
                        .text
                        .chars()
                        .filter(|c| !c.is_whitespace() && *c != PLACEHOLDER);
                    out.extend(seen.map(|c| (c, look.clone())));
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for page in layout.document.pages() {
        walk(&page.frame, &mut out);
    }
    out
}

fn words_of(letters: &[(char, String)]) -> String {
    letters.iter().map(|l| l.0).collect()
}

fn show(doc: &Document) -> String {
    let mut text = doc.text().to_owned();
    match doc.selection() {
        Some(r) => {
            text.insert_str(r.end, "]]");
            text.insert_str(r.start, "[[");
        }
        None => text.insert(doc.caret(), '|'),
    }
    text
}

#[test]
fn formats_come_and_go() {
    let number = |name: &str, or: u64| {
        std::env::var(name)
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(or)
    };
    let mut seed = number("FORMATS_SEED", 1) * 0x9E37_79B9;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut engine = Engine::new(None);
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for _ in 0..number("FORMATS_ROUNDS", 400) {
        let start = STARTS[next(STARTS.len())];
        let mut doc = Document::new(start);
        // Any selection that the arrows can make, of words or of letters.
        for _ in 0..next(30) {
            if next(2) == 0 {
                doc.move_word(true, false)
            } else {
                doc.move_by(true, false)
            }
        }
        let words = next(2) == 0;
        if words && next(4) > 0 {
            doc.move_word(true, false);
            doc.move_word(false, false);
        }
        for _ in 0..1 + next(12) {
            if words {
                doc.move_word(true, true)
            } else {
                doc.move_by(true, true)
            }
        }
        let Some(range) = doc.selection() else {
            continue;
        };
        if doc.text() != start
            || range.is_empty()
            || !doc.plain(&range).chars().any(char::is_alphanumeric)
        {
            continue;
        }
        let from = show(&doc);
        let words: usize = doc
            .selected_ranges()
            .iter()
            .map(|r| doc.plain(r).chars().filter(|c| !c.is_whitespace()).count())
            .sum();
        let selected = start[range.clone()].to_owned();
        let mut order: Vec<usize> = (0..CHANGES.len()).collect();
        for i in 0..order.len() {
            let j = next(order.len());
            order.swap(i, j);
        }
        order.truncate(1 + next(3));
        let before = engine.layout(&doc).map(|l| letters(&l)).unwrap();
        // Where some of them are there already, the code cannot be the first again.
        let mixed = |i: &usize| {
            start.contains('*') && *i < 2
                || start.contains("#text") && *i > 2
                || start.contains(CHANGES[*i].0)
        };
        let again = !order.iter().any(mixed);
        let names: Vec<_> = order.iter().map(|i| CHANGES[*i].0).collect();
        let mut turns: Vec<_> = order.iter().map(|i| (*i, true)).collect();
        if next(2) == 0 {
            order.reverse();
        }
        turns.extend(order.iter().map(|i| (*i, false)));
        let mut steps = vec![from.clone()];
        let mut problem = None;
        for (i, wanted) in turns {
            let (name, on, off) = CHANGES[i];
            if is_on(&doc, name) != wanted || i > 3 {
                if wanted {
                    on(&mut doc)
                } else {
                    off(&mut doc)
                }
                steps.push(show(&doc));
            }
            problem = match engine.layout(&doc).map(|l| letters(&l)) {
                _ if is_on(&doc, name) != wanted => Some(format!("{name} is not {wanted}")),
                Err(e) => Some(format!("error {e}")),
                Ok(now) if words_of(&now) != words_of(&before) => Some("words change".into()),
                Ok(now) => {
                    let changed = now.iter().zip(&before).filter(|(a, b)| a != b).count();
                    let others = changed > words && !selected.contains(['@', '$', '`', '#']);
                    others.then(|| format!("others change: {name}"))
                }
            };
            if problem.is_some() {
                break;
            }
        }
        if problem.is_none() && again && doc.text() != start {
            problem = Some("the code is not the first".into());
        }
        if let Some(problem) = problem {
            found.entry(problem).or_default().push(format!(
                "{names:?}\n    {}",
                steps
                    .iter()
                    .map(|s| format!("{s:?}"))
                    .collect::<Vec<_>>()
                    .join("\n    ")
            ));
        }
    }
    let mut report = String::new();
    for (problem, mut cases) in found {
        let n = cases.len();
        cases.sort_by_key(String::len);
        let mut seen = std::collections::BTreeSet::new();
        cases.retain(|c| seen.insert(c.lines().nth(1).unwrap().to_owned()));
        cases.truncate(number("FORMATS_SHOW", 4) as usize);
        report += &format!("\n{problem} ({n})\n  {}\n", cases.join("\n  "));
    }
    assert!(report.is_empty(), "{report}");
}
