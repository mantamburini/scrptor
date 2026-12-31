//! The quick preview of what is being written: it has to be like the page that follows.

use std::path::PathBuf;
use std::sync::Arc;

use scrptor::engine::{Engine, Image, render};
use scrptor::model::Document;
use scrptor::quick::{Base, Preview, Quick};

const SCALE: f64 = 2.0;

/// A document in a folder of its own, with a bibliography.
struct Desk {
    folder: PathBuf,
    engine: Engine,
    quick: Quick,
    /// Where the caret is, when it is not in its place.
    lost: Option<String>,
}

impl Desk {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("scrptor-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let entry = |key: &str, year: u32| {
            format!("{key}:\n  type: Book\n  title: The {key}\n  author: Rivers\n  date: {year}\n")
        };
        let sources = entry("mill", 1990) + &entry("road", 1991);
        std::fs::write(folder.join("sources.yml"), sources).unwrap();
        let main = folder.join("main.typ");
        Self {
            engine: Engine::new(Some(&main)),
            quick: Quick::new(Some(&main)),
            folder,
            lost: None,
        }
    }

    /// Puts the caret after `word` and runs some commands: the preview, the page of before
    /// and the one that follows. Where the caret has a place, the preview has it too.
    fn run(
        &mut self,
        text: &str,
        word: &str,
        commands: impl Fn(&mut Document),
    ) -> (Option<Preview>, Image, Image) {
        let mut doc = Document::new(text);
        doc.set_caret(text.find(word).expect("the word") + word.len(), false);
        let layout = self.engine.layout(&doc).expect("compiles");
        let spot = layout.map.locate(doc.text(), doc.caret(), None);
        let page = spot.expect("seen").page;
        let before = render(&layout.document.pages()[page], SCALE);
        self.quick.set_base(Base {
            text: doc.text().to_owned(),
            images: vec![(page, before.clone())],
            layout: Arc::new(layout),
            scale: SCALE,
        });
        commands(&mut doc);
        let preview = self
            .quick
            .preview(doc.text(), doc.caret(), &doc.layout_text().1);
        let real = self.engine.layout(&doc).unwrap();
        if let Some(preview) = &preview {
            let spot = real
                .map
                .locate(doc.text(), doc.caret(), None)
                .expect("seen");
            let near = |a: f32, b: f32| (a - b).abs() < 0.1;
            let same = near(preview.spot.x, spot.x) && near(preview.spot.top, spot.top);
            if !same || preview.page != spot.page {
                self.lost = Some(format!("{:?} {spot:?}", preview.spot));
            }
        }
        let after = render(&real.document.pages()[page], SCALE);
        (preview, before, after)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// How many bytes of two drawings are not the same.
fn different(a: &Image, b: &Image) -> usize {
    let (a, b) = (a.data.as_ref(), b.data.as_ref());
    a.iter()
        .zip(b)
        .filter(|(a, b)| a.abs_diff(**b) > 60)
        .count()
}

const TEXT: &str = r#"#set page(width: 300pt, height: 420pt, margin: 40pt, numbering: "1")
#set heading(numbering: "1.1")
#set par(justify: true)

= First <first>

Before#footnote[The first note of all.] there is a paragraph with a note.

== Smaller

#pagebreak()

== The mill <second>

The water of the river turns the wheel#footnote[It is made of wood.] every day of the year, as it is told in @first and in other places.

They say so in @mill, and with other words in #cite(<road>, supplement: [p. 3]), for whoever wants to know.

- a stone of the river
- a leaf of the willow

+ one road for the cart
+ another one for the feet

#figure(table(columns: 2, [flour], [bread]), caption: [What comes out])

The last words on this page are short.#footnote[And this is all.]

#bibliography("sources.yml")
"#;

type Command = fn(&mut Document);

/// A letter, more of them, and what makes or takes away lines and paragraphs.
const COMMANDS: [(&str, Command); 7] = [
    ("a letter", |d| _ = d.insert("i")),
    ("a space", |d| _ = d.insert(" ")),
    ("words", |d| {
        _ = d.insert(" and some other words of the river")
    }),
    ("Backspace", |d| _ = d.backspace()),
    ("Enter", |d| _ = d.enter()),
    ("Enter and a letter", |d| {
        _ = d.enter();
        _ = d.insert("i");
    }),
    ("Enter and Backspace", |d| {
        _ = d.insert("i");
        _ = d.enter();
        _ = d.backspace();
    }),
];

#[test]
fn previews_are_like_the_page_in_every_kind_of_place() {
    let mut wrong = Vec::new();
    for columns in ["", ", columns: 2, flipped: true"] {
        let pages = format!(", numbering: \"1\"{columns})");
        let text = TEXT.replacen(", numbering: \"1\")", &pages, 1);
        let mut desk = Desk::new(if columns.is_empty() {
            "places"
        } else {
            "places-2"
        });
        for word in [
            "The mi",
            "turns the",
            "made of",
            "told in",
            "other places.",
            "They say",
            "other words",
            "a stone",
            "of the willow",
            "another one",
            "flour",
            "What comes",
            "last words",
            "are short.",
            "this is all",
        ] {
            for (name, command) in COMMANDS {
                let (preview, before, after) = desk.run(&text, word, command);
                // Lines moved by a fraction of a pixel are drawn a little differently.
                let allowed = match name {
                    "a letter" | "a space" | "Backspace" => 0,
                    _ => after.data.as_ref().len() / 100,
                };
                let far = preview.map(|preview| different(&preview.image, &after));
                if let Some(spots) = desk.lost.take() {
                    wrong.push(format!("{columns:.10} {word}, {name}: {spots}"));
                } else if far.is_none_or(|far| far > allowed) {
                    let change = different(&before, &after);
                    wrong.push(format!("{columns:.10} {word}, {name}: {far:?} of {change}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
