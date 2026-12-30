//! Reading and changing the settings of the document.

use scrptor::engine::{Engine, font_families};
use scrptor::model::{Document, new_document};
use scrptor::settings::{Margins, Setting};

const EVEN: Margins = Margins {
    top: 2.0,
    bottom: 2.0,
    left: 2.0,
    right: 2.0,
};

#[track_caller]
fn check(from: &str, setting: Setting, to: &str) {
    let mut doc = Document::new(from);
    doc.change_setting(&setting).unwrap();
    assert_eq!(doc.text(), to);
    doc.undo();
    assert_eq!(doc.text(), from);
}

#[test]
fn defaults() {
    let s = Document::new("text").settings();
    assert_eq!(s.paper.as_deref(), Some("a4"));
    assert_eq!(s.landscape, Some(false));
    assert_eq!(s.margins.map(|m| m.left), Some(2.5));
    assert_eq!(s.numbering.as_deref(), Some(""));
    assert_eq!(s.size, Some(11.0));
    assert_eq!(s.language.as_deref(), Some("en"));
    assert_eq!(s.leading, Some(0.65));
}

#[test]
fn reading() {
    let s = Document::new(
        "#import \"x.typ\": *\n#set page(\"a5\", flipped: true, margin: (x: 20mm, rest: 1in))
#set text(font: (\"A\", \"B\"), 12pt, lang: \"it\")\n#set text(size: 10pt)\n#set par(justify: true)\n\nText\n#set text(lang: \"fr\")",
    )
    .settings();
    assert_eq!(s.paper.as_deref(), Some("a5"));
    assert_eq!(s.landscape, Some(true));
    assert_eq!(
        s.margins,
        Some(Margins {
            top: 2.54,
            bottom: 2.54,
            left: 2.0,
            right: 2.0
        })
    );
    assert_eq!(s.font.as_deref(), Some("A"));
    assert_eq!(s.size, Some(10.0));
    assert_eq!(s.language.as_deref(), Some("it"));
    assert_eq!(s.justify, Some(true));
    assert_eq!(s.hyphenate.as_deref(), Some("auto"));
}

#[test]
fn hyphenation() {
    let always = "#set text(lang: \"it\", hyphenate: true)\n\na";
    check(
        "#set text(lang: \"it\")\n\na",
        Setting::Hyphenate("true".into()),
        always,
    );
    let settings = Document::new(always).settings();
    assert_eq!(settings.hyphenate.as_deref(), Some("true"));
}

#[test]
fn unreadable_values_are_unknown() {
    let s = Document::new(
        "#set page(width: 10cm, margin: (inside: 1cm), numbering: n => n)\n#set text(size: base)\na",
    )
    .settings();
    assert_eq!(
        (s.paper, s.margins, s.numbering, s.size),
        (None, None, None, None)
    );
}

#[test]
fn changing_in_place() {
    check(
        "#set page(paper: \"a4\")\n\na",
        Setting::Paper("a5".into()),
        "#set page(paper: \"a5\")\n\na",
    );
    check(
        "#set page(\"a4\")\n\na",
        Setting::Paper("a5".into()),
        "#set page(\"a5\")\n\na",
    );
    check(
        "#set page(paper: \"a4\")\n\na",
        Setting::Landscape(true),
        "#set page(paper: \"a4\", flipped: true)\n\na",
    );
    check(
        "#set page(\n  paper: \"a4\",\n)\na",
        Setting::Landscape(true),
        "#set page(\n  paper: \"a4\",\n  flipped: true,\n)\na",
    );
    check(
        "#set page(width: 10cm, height: 5cm, fill: red)\na",
        Setting::Paper("a4".into()),
        "#set page(fill: red, paper: \"a4\")\na",
    );
    check(
        "#set text(size: 9pt)\na",
        Setting::Size(10.5),
        "#set text(size: 10.5pt)\na",
    );
}

#[test]
fn adding_rules() {
    check("a", Setting::Justify(true), "#set par(justify: true)\n\na");
    check(
        "#set page(paper: \"a4\")\n\na",
        Setting::Font("X".into()),
        "#set page(paper: \"a4\")\n#set text(font: \"X\")\n\na",
    );
    check(
        "a\n#set text(lang: \"it\")",
        Setting::Language("fr".into()),
        "#set text(lang: \"fr\")\n\na\n#set text(lang: \"it\")",
    );
}

#[test]
fn margins() {
    check("a", Setting::Margins(EVEN), "#set page(margin: 2cm)\n\na");
    check(
        "a",
        Setting::Margins(Margins {
            left: 3.0,
            right: 3.0,
            ..EVEN
        }),
        "#set page(margin: (x: 3cm, y: 2cm))\n\na",
    );
    check(
        "a",
        Setting::Margins(Margins { left: 3.0, ..EVEN }),
        "#set page(margin: (top: 2cm, bottom: 2cm, left: 3cm, right: 2cm))\n\na",
    );
}

#[test]
fn everything_compiles_and_reads_back() {
    let mut doc = Document::new(&new_document("it"));
    let font = font_families().into_iter().next().expect("a font");
    let changes = [
        Setting::Paper("us-letter".into()),
        Setting::Landscape(true),
        Setting::Margins(EVEN),
        Setting::Numbering("1 / 1".into()),
        Setting::Font(font.clone()),
        Setting::Size(14.0),
        Setting::Language("la".into()),
        Setting::Justify(true),
        Setting::Hyphenate("false".into()),
        Setting::Leading(1.0),
        Setting::Spacing(2.0),
        Setting::Indent(1.5),
        Setting::NumberPlace("right + top".into()),
        Setting::Header("- A #1 [x] \"y\"".into()),
        Setting::Footer("= $5*".into()),
        Setting::HeadingNumbering("1.a".into()),
        Setting::HeadingFont("Libertinus Serif".into()),
        Setting::HeadingColor("#336699".into()),
        Setting::ListNumbering("1)a)i)".into()),
        Setting::Bullets("•◦".into()),
    ];
    let group = doc.start_group();
    for change in &changes {
        doc.change_setting(change).unwrap();
    }
    doc.end_group(group);
    let s = doc.settings();
    assert_eq!(s.list_numbering.as_deref(), Some("1)a)i)"));
    assert_eq!(s.bullets.as_deref(), Some("•◦"));
    assert!(doc.text().contains("#set list(marker: ([•], [◦]))"));
    assert_eq!(s.font, Some(font));
    assert_eq!(
        (s.size, s.leading, s.margins),
        (Some(14.0), Some(1.0), Some(EVEN))
    );
    let layout = Engine::new(None).layout(&doc).unwrap();
    let size = layout.document.pages()[0].frame.size();
    assert!((size.x.to_pt() - 792.0).abs() < 1.0, "{size:?}");
    doc.undo();
    assert_eq!(doc.text(), new_document("it"));
}

#[test]
fn styles_of_headings() {
    check(
        "#show heading: set text(font: \"A\", fill: red)\n\nx",
        Setting::HeadingFont(String::new()),
        "#show heading: set text(fill: red)\n\nx",
    );
    check(
        "#show heading: set text(font: \"A\")\n\nx",
        Setting::HeadingColor("#112233".into()),
        "#show heading: set text(font: \"A\", fill: rgb(\"#112233\"))\n\nx",
    );
    check(
        "#show emph: set text(red)\n\nx",
        Setting::HeadingFont("B".into()),
        "#show emph: set text(red)\n#show heading: set text(font: \"B\")\n\nx",
    );
}

#[test]
fn a_new_argument_has_its_line() {
    let size = || Setting::Size(12.0);
    check(
        "#set text(\n  lang: \"it\", // the language\n)\n\na",
        size(),
        "#set text(\n  lang: \"it\", // the language\n  size: 12pt,\n)\n\na",
    );
    check(
        "#set text(\n  lang: \"it\" /* x */\n)\n\na",
        size(),
        "#set text(\n  lang: \"it\", /* x */\n  size: 12pt\n)\n\na",
    );
    check(
        "#set text(lang: \"it\",\n  weight: 500)\n\na",
        size(),
        "#set text(lang: \"it\",\n  weight: 500,\n  size: 12pt)\n\na",
    );
    check(
        "#set text(lang: \"it\",)\n\na",
        size(),
        "#set text(lang: \"it\", size: 12pt)\n\na",
    );
}

#[test]
fn a_margin_in_brackets() {
    let margins = Document::new("#set page(margin: (\n  3.5cm\n))\n\na")
        .settings()
        .margins;
    assert_eq!(margins.map(|m| (m.top, m.right)), Some((3.5, 3.5)));
}

#[test]
fn the_comment_of_the_last_rule_stays_with_it() {
    check(
        "#let a = 1 // one\n\na",
        Setting::Size(12.0),
        "#let a = 1 // one\n#set text(size: 12pt)\n\na",
    );
}
