//! An invented long document, for the measurements.

fn words(count: usize, n: &mut usize) -> String {
    let words = [
        "mountain", "path", "water", "light", "café", "walking", "stone", "wind", "evening", "long",
    ];
    let mut text = String::new();
    for _ in 0..count {
        *n = (*n * 31 + 17) % 10_007;
        text += words[*n % words.len()];
        text.push(' ');
    }
    text
}

/// What it cites, in `sources.yml`.
#[allow(dead_code, reason = "not everybody has a folder")]
pub const SOURCES: &str =
    "invented:\n  type: Book\n  title: An invented book\n  author: Nobody\n  date: 1990\n";

/// Chapters of about three pages with notes, citations, references, lists and tables.
pub fn sample(chapters: usize, columns: usize) -> String {
    let mut text = format!(
        "#set page(paper: \"a4\", numbering: \"1\", columns: {columns})\n#set text(lang: \"en\")\n#set par(justify: true)\n#set heading(numbering: \"1.1\")\n\n#outline()\n\n"
    );
    let mut n = 7;
    for c in 1..=chapters {
        let mut w = |count| words(count, &mut n);
        text += &format!("= Chapter {c} <chapter-{c}>\n\n");
        for _ in 0..3 {
            text += &format!("{}plainly {}end.\n\n", w(60), w(60));
        }
        text += &format!(
            "{}noted {}end#footnote[An invented note, {}inwardly so.] and {}end.\n\n",
            w(40),
            w(20),
            w(8),
            w(30)
        );
        text += &format!(
            "{}cited {}as in @invented and {}end.\n\n",
            w(40),
            w(20),
            w(30)
        );
        text += &format!(
            "{}referred {}as in @chapter-{} and {}end.\n\n",
            w(40),
            w(20),
            c.max(2) - 1,
            w(30)
        );
        text += &format!("{}computed $x^2 + y_1$ {}end.\n\n", w(30), w(40));
        text += &format!(
            "{}linked #link(\"https://example.org\")[here] {}end.\n\n",
            w(30),
            w(40)
        );
        text += &format!("- {}\n- {}listed {}\n- {}\n\n", w(12), w(15), w(12), w(8));
        text += &format!("+ {}\n+ {}numbered {}\n+ {}\n\n", w(12), w(15), w(12), w(8));
        text += &format!("#quote(block: true)[{}quoted {}]\n\n", w(15), w(15));
        text += &format!(
            "#table(\n  columns: 3,\n  [{}], [tabled], [{}],\n  [one], [two], [three],\n)\n\n",
            w(2),
            w(2)
        );
        for _ in 0..3 {
            text += &format!("{}{}end.\n\n", w(60), w(60));
        }
    }
    text + "#bibliography(\"sources.yml\")\n"
}
