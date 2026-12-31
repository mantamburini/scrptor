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

/// A number as it is written in the language of the labels: with a comma in Italian.
pub fn number(text: &str) -> String {
    text.replace('.', &tr("decimal-sign"))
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
    use std::collections::{BTreeMap, BTreeSet};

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
            // Only the first of two with the same name would be used.
            let lines = text.lines().filter(|l| !l.starts_with(['#', ' ']));
            let all = lines.filter(|l| l.contains(" = ")).count();
            assert_eq!(all, english.len(), "{code}: a label is there twice");
        }
    }

    /// Every label the code asks for exists, and every label is used.
    #[test]
    fn labels_match_the_code() {
        let code = [
            include_str!("i18n.rs"),
            include_str!("menus.rs"),
            include_str!("window.rs"),
            include_str!("window/project.rs"),
            include_str!("window/chapters.rs"),
            include_str!("project_panel.rs"),
            include_str!("setup.rs"),
            include_str!("symbols.rs"),
            include_str!("gallery.rs"),
            include_str!("table_grid.rs"),
            include_str!("find_bar.rs"),
            include_str!("code_panel.rs"),
            include_str!("picker.rs"),
            include_str!("plain_words.rs"),
            include_str!("page_view.rs"),
            include_str!("outline.rs"),
            include_str!("help.rs"),
            include_str!("universe.rs"),
            include_str!("on_disk.rs"),
            include_str!("small_menus.rs"),
            include_str!("file_tree.rs"),
            include_str!("go_to_file.rs"),
            include_str!("window/folder.rs"),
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
        let pages = std::fs::read_dir("docs/manual").expect("the manual");
        let manual: String = pages
            .map(|page| std::fs::read_to_string(page.expect("a page").path()).expect("its text"))
            .collect();
        let manual = manual.to_lowercase();
        for key in keys(LANGUAGES[0].1) {
            if key.starts_with("menu-") {
                let label = format(&bundle(0), key, None).expect("a label");
                let name = label.replace(['_', '…'], "").to_lowercase();
                assert!(manual.contains(&name), "{name} is not in the manual");
            }
        }
    }

    /// In a menu every underlined letter opens one entry only, in every language.
    #[test]
    fn letters_of_the_menus_are_different() {
        use gtk::gio::prelude::*;
        fn collect(menu: &gtk::gio::MenuModel, levels: &mut Vec<Vec<String>>, level: usize) {
            for i in 0..menu.n_items() {
                let label = menu.item_attribute_value(i, "label", None);
                if let Some(label) = label.and_then(|l| l.str().map(str::to_owned)) {
                    levels[level].push(label);
                }
                if let Some(section) = menu.item_link(i, "section") {
                    collect(&section, levels, level);
                }
                if let Some(submenu) = menu.item_link(i, "submenu") {
                    levels.push(Vec::new());
                    let next = levels.len() - 1;
                    collect(&submenu, levels, next);
                }
            }
        }
        let mut levels = vec![Vec::new()];
        let recent = gtk::gio::Menu::new();
        crate::menus::fill_recent(&recent, &["/a.typ".into()]);
        collect(&crate::menus::bar(&recent).upcast(), &mut levels, 0);
        // Of the right button, with all there can be.
        levels.push(Vec::new());
        let level = levels.len() - 1;
        let place = crate::menus::Place {
            link: true,
            table: true,
            figure: true,
        };
        let context = crate::menus::context(Some(&[]), &place);
        collect(&context.upcast(), &mut levels, level);
        let all: Vec<BTreeMap<String, String>> = (0..LANGUAGES.len())
            .map(|language| {
                let bundle = bundle(language);
                let label = |key: &str| format(&bundle, key, None).expect("a label");
                let keys = keys(LANGUAGES[0].1);
                let known = keys.iter().filter(|k| k.starts_with("menu-"));
                known.map(|k| ((*k).to_owned(), label(k))).collect()
            })
            .collect();
        let mut clashes = Vec::new();
        for labels in levels {
            for language in &all {
                let mut seen = BTreeMap::new();
                for shown in &labels {
                    let key = all.iter().flatten().find(|(_, label)| *label == shown);
                    let Some((key, _)) = key else { continue };
                    let label = &language[key];
                    let letter = label.split_once('_').and_then(|(_, l)| l.chars().next());
                    let letter = letter.unwrap_or_else(|| panic!("{label} has no letter"));
                    let old = seen.insert(letter.to_ascii_lowercase(), label);
                    if let Some(old) = old {
                        clashes.push(format!("{old} and {label}"));
                    }
                }
            }
        }
        assert!(clashes.is_empty(), "{clashes:#?}");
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
