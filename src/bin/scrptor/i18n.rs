//! Labels in the language of the system. The texts are in the `i18n` folder.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use gtk::glib;

/// The available languages; the first one is used when nothing else fits.
const LANGUAGES: [(&str, &str); 2] = [
    ("en", include_str!("../../../i18n/en.ftl")),
    ("it", include_str!("../../../i18n/it.ftl")),
];

thread_local! {
    static CHOSEN: FluentBundle<FluentResource> = bundle(choose(
        glib::language_names().iter().map(|name| name.as_str()),
    ));
    static FALLBACK: FluentBundle<FluentResource> = bundle(0);
}

/// The first available language among those the user prefers.
fn choose<'a>(mut preferred: impl Iterator<Item = &'a str>) -> usize {
    preferred
        .find_map(|name| {
            let code = name.split(['_', '.', '@']).next()?;
            LANGUAGES.iter().position(|(language, _)| *language == code)
        })
        .unwrap_or(0)
}

fn bundle(index: usize) -> FluentBundle<FluentResource> {
    let (code, text) = LANGUAGES[index];
    let mut bundle = FluentBundle::new(vec![code.parse().expect("a language code")]);
    // The invisible marks around arguments are only useful with mixed directions.
    bundle.set_use_isolating(false);
    let resource = FluentResource::try_new(text.to_owned()).unwrap_or_else(|(partial, _)| partial);
    let _ = bundle.add_resource(resource);
    bundle
}

fn format(
    bundle: &FluentBundle<FluentResource>,
    key: &str,
    args: Option<&FluentArgs>,
) -> Option<String> {
    let pattern = bundle.get_message(key)?.value()?;
    Some(
        bundle
            .format_pattern(pattern, args, &mut Vec::new())
            .into_owned(),
    )
}

/// The label for `key`.
pub fn tr(key: &str) -> String {
    translate(key, None)
}

/// The label for `key` in the language of a document; in English if it is not there.
pub fn tr_in(language: &str, key: &str) -> String {
    format(&bundle(choose([language].into_iter())), key, None).unwrap_or_else(|| key.to_owned())
}

/// The label for `key`, with a value in it.
pub fn tr_with(key: &str, name: &str, value: &str) -> String {
    let mut args = FluentArgs::new();
    args.set(name.to_owned(), value.to_owned());
    translate(key, Some(&args))
}

fn translate(key: &str, args: Option<&FluentArgs>) -> String {
    CHOSEN
        .with(|chosen| format(chosen, key, args))
        .or_else(|| FALLBACK.with(|fallback| format(fallback, key, args)))
        .unwrap_or_else(|| key.to_owned())
}

/// The language of new documents: the user's, even if the labels lack it.
pub fn document_language() -> String {
    glib::language_names()
        .iter()
        .filter_map(|name| name.split(['_', '.', '@']).next())
        .find(|code| (2..=3).contains(&code.len()) && code.chars().all(|c| c.is_ascii_lowercase()))
        .unwrap_or("en")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn keys(text: &str) -> BTreeSet<&str> {
        text.lines()
            .filter(|line| !line.starts_with(['#', ' ']))
            .filter_map(|line| line.split_once(" = "))
            .map(|(key, _)| key)
            .collect()
    }

    #[test]
    fn languages_are_complete_and_valid() {
        let english = keys(LANGUAGES[0].1);
        for (code, text) in LANGUAGES {
            assert!(FluentResource::try_new(text.to_owned()).is_ok(), "{code}");
            assert_eq!(keys(text), english, "{code}");
        }
    }

    /// Every label the code asks for exists, and every label is used.
    #[test]
    fn labels_match_the_code() {
        let code = [
            include_str!("menus.rs"),
            include_str!("window.rs"),
            include_str!("setup.rs"),
            include_str!("symbols.rs"),
            include_str!("find_bar.rs"),
            include_str!("code_panel.rs"),
            include_str!("picker.rs"),
            include_str!("outline.rs"),
            include_str!("universe.rs"),
        ]
        .concat();
        let words: BTreeSet<&str> = code.split('"').skip(1).step_by(1).collect();
        for key in keys(LANGUAGES[0].1) {
            assert!(words.contains(key), "unused label {key}");
        }
        for call in code
            .split("tr(\"")
            .skip(1)
            .chain(code.split("tr_with(\"").skip(1))
        {
            let key = call.split('"').next().expect("a key");
            assert!(keys(LANGUAGES[0].1).contains(key), "missing label {key}");
        }
    }

    /// Every command of the menus is in the manual, with the name it has there.
    #[test]
    fn the_manual_has_every_command() {
        let manual = include_str!("../../../docs/manual.md").to_lowercase();
        for key in keys(LANGUAGES[0].1) {
            if key.starts_with("menu-") {
                let label = format(&bundle(0), key, None).expect("a label");
                let name = label.replace(['_', '…'], "").to_lowercase();
                assert!(manual.contains(&name), "{name} is not in the manual");
            }
        }
    }

    #[test]
    fn language_choice() {
        assert_eq!(choose(["it_IT.UTF-8", "it", "C"].into_iter()), 1);
        assert_eq!(choose(["en_GB", "en", "it"].into_iter()), 0);
        assert_eq!(choose(["xx", "C"].into_iter()), 0);
        let text = format(&bundle(1), "menu-new", None);
        assert_eq!(text.as_deref(), Some("_Nuovo"));
    }
}
