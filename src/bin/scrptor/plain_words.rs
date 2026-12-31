//! What Typst and the libraries say of an error, for who does not know Typst. They speak
//! English, and of what the program does inside.

use crate::i18n::{tr, tr_with};

/// The start of a message, how it goes on after what changes, and its label.
const KNOWN: [(&str, &str, &str); 19] = [
    ("unknown variable: ", "", "error-unknown"),
    ("file not found", "", "error-no-file"),
    ("failed to load file (access denied)", "", "error-denied"),
    ("label `", "does not exist", "error-no-label"),
    ("label `", "occurs", "error-same-label"),
    ("key `", "does not exist", "error-no-key"),
    (
        "the document does not contain a bibliography",
        "",
        "error-no-bibliography",
    ),
    (
        "cannot reference heading without numbering",
        "",
        "error-no-numbers",
    ),
    ("unclosed ", "", "error-unclosed"),
    ("missing argument: ", "", "error-missing"),
    ("unexpected argument: ", "", "error-unexpected"),
    ("package not found", "", "error-no-package"),
    ("failed to download", "", "error-offline"),
    ("Network Error", "", "error-offline"),
    ("Connection Failed", "", "error-offline"),
    ("Dns Failed", "", "error-offline"),
    ("Typst stopped on this document", "", "error-crashed"),
    ("nothing of this file is on the pages", "", "error-no-pages"),
    (
        "a list of contents cannot be in a note of a title or of a caption",
        "",
        "error-endless",
    ),
];

/// The errors of `message` in plain words. Those that are not known stay as they are:
/// who wrote the code can still look for them.
pub fn plain(message: &str) -> String {
    let mut said: Vec<String> = Vec::new();
    for one in message.split("; ").map(explain) {
        if !said.contains(&one) {
            said.push(one);
        }
    }
    said.join("; ")
}

fn explain(message: &str) -> String {
    for (start, then, label) in KNOWN {
        // Before it there can be the name of the file.
        let Some(at) = message.find(start) else {
            continue;
        };
        let (before, rest) = (&message[..at], &message[at + start.len()..]);
        if !(before.is_empty() || before.ends_with(": ")) || !rest.contains(then) {
            continue;
        }
        let what = match label {
            // The whole path is too long to be read in a line.
            "error-no-file" => rest.trim_end_matches(')').rsplit(['/', '\\']).next(),
            "error-no-package" => rest
                .split_once("searched for ")
                .map(|(_, name)| name.trim_end_matches(')')),
            _ => rest.split('`').next(),
        };
        let what = what.unwrap_or(rest).trim_matches(['<', '>', ' ']);
        return match label {
            // The address is of no use.
            "error-offline" => tr(label),
            _ => format!("{before}{}", say(label, what)),
        };
    }
    // The number of an error of the system says nothing to anybody.
    let end = message.find(" (os error").unwrap_or(message.len());
    message[..end].to_owned()
}

fn say(label: &str, what: &str) -> String {
    match what {
        "" => tr(label),
        _ => tr_with(label, "what", what),
    }
}

#[cfg(test)]
mod tests {
    use scrptor::engine::Engine;

    use super::*;

    /// The messages come from Typst itself: another version could say them differently.
    #[test]
    fn errors_of_typst_are_said_in_plain_words() {
        let cases = [
            ("#pippo", "error-unknown", "pippo"),
            ("#image(\"images/sea.png\")", "error-no-file", "sea.png"),
            ("See @sea.", "error-no-label", "sea"),
            ("= Sea <a>\n\n= Sky <a>\n\n@a", "error-same-label", "a"),
            ("= Sea <a>\n\n@a", "error-no-numbers", ""),
            ("#cite(<sea>)", "error-no-bibliography", ""),
            ("#text(size: 12pt", "error-unclosed", "delimiter"),
            ("#image()", "error-missing", "source"),
            ("#text(sea: 1)[a]", "error-unexpected", "sea"),
            (
                "= Sea#footnote[#outline()]",
                "error-endless",
                ": #outline()",
            ),
        ];
        for (text, label, what) in cases {
            let error = Engine::new(None).layout_text(text, Vec::new());
            let error = error.err().unwrap_or_else(|| panic!("no error: {text}"));
            assert_eq!(plain(&error), say(label, what), "{text}: {error}");
        }
    }

    #[test]
    fn the_name_of_the_file_and_unknown_errors_stay() {
        assert_eq!(
            plain("one.typ: unknown variable: sea; one.typ: unknown variable: sea; odd"),
            format!("one.typ: {}; odd", say("error-unknown", "sea"))
        );
        assert_eq!(
            plain("package not found (searched for @preview/sea:1.0.0)"),
            say("error-no-package", "@preview/sea:1.0.0")
        );
        assert_eq!(
            plain("https://packages.typst.org/index.json: Dns Failed: resolve dns name"),
            tr("error-offline")
        );
        assert_eq!(
            plain("Permission denied (os error 13)"),
            "Permission denied"
        );
    }
}
