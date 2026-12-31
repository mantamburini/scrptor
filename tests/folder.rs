//! What is shown of a folder and how its files are found.

use std::fs;
use std::path::{Path, PathBuf};

use scrptor::folder::{files, first_text, fit, is_name, list, name, naming, whole_name};

fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("scrptor-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    for (file, text) in files {
        let path = folder.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    folder
}

fn names(folder: &Path) -> Vec<String> {
    let entries = list(folder).unwrap().into_iter();
    entries.map(|e| name(&e.path)).collect()
}

#[test]
fn a_folder_as_a_person_reads_it() {
    let folder = folder(
        "tree",
        &[
            ("chapter 10.typ", ""),
            ("chapter 2.typ", ""),
            ("Élan.typ", ""),
            ("fable.typ", ""),
            ("book.typ", ""),
            ("book.pdf", ""),
            ("map.pdf", ""),
            (".hidden", ""),
            (".git/config", ""),
            ("Images/a.png", ""),
            ("data/b.csv", ""),
            ("made/CACHEDIR.TAG", ""),
            ("node_modules/x", ""),
        ],
    );
    let expected = [
        "data",
        "Images",
        "book.typ",
        "chapter 2.typ",
        "chapter 10.typ",
        "Élan.typ",
        "fable.typ",
        "map.pdf",
    ];
    assert_eq!(names(&folder), expected);
    // A link that goes round is shown, and not followed.
    std::os::unix::fs::symlink(&folder, folder.join("data/round")).unwrap();
    assert_eq!(names(&folder.join("data")), ["round", "b.csv"]);
    let all = files(&folder);
    assert_eq!(all.len(), 8, "{all:?}");
    assert!(all.contains(&folder.join("Images/a.png")));
    assert!(list(&folder.join("nowhere")).is_err());
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_few_letters_find_a_file() {
    let best = |wanted: &str| {
        let files = [
            "book.typ",
            "chapters/01-river.typ",
            "chapters/02-mill.typ",
            "images/mill.png",
            "notes/città.typ",
        ];
        let mut found: Vec<_> = files
            .iter()
            .filter_map(|f| Some((fit(wanted, f)?, *f)))
            .collect();
        found.sort();
        found.into_iter().map(|(_, f)| f).collect::<Vec<_>>()
    };
    assert_eq!(best("mill"), ["images/mill.png", "chapters/02-mill.typ"]);
    assert_eq!(best("mill chap"), ["chapters/02-mill.typ"]);
    assert_eq!(best("CITTA"), ["notes/città.typ"]);
    assert_eq!(best("rvr"), ["chapters/01-river.typ"]);
    assert_eq!(best("").len(), 5);
    assert!(best("zebra").is_empty());
}

#[test]
fn names_that_can_be_given() {
    for good in ["a.typ", "Città 2.typ", "a"] {
        assert!(is_name(good), "{good}");
    }
    for bad in ["", ".", "..", "a/b", "../a", ".a", "a\\b", "a\nb"] {
        assert!(!is_name(bad), "{bad:?}");
    }
    assert!(!is_name(&"a".repeat(300)));
    for (typed, whole) in [
        ("river", "river.typ"),
        (" river.typ ", "river.typ"),
        ("notes 1.2", "notes 1.2.typ"),
        ("books.bib", "books.bib"),
        ("river.", "river.typ"),
        ("", ""),
    ] {
        assert_eq!(whole_name(typed, "typ"), whole);
    }
    assert_eq!(whole_name("map", "png"), "map.png");
    assert_eq!(whole_name("Images", ""), "Images");
}

#[test]
fn the_text_to_open_first() {
    let book = folder(
        "first",
        &[
            ("a.typ", "#include \"b.typ\""),
            ("b.typ", "B #image(\"images/map.png\")"),
            ("images/map.png", ""),
        ],
    );
    assert_eq!(first_text(&book), Some(book.join("a.typ")));
    let map = book.join("images/map.png");
    assert_eq!(naming(&book, &map, false), [book.join("b.typ")]);
    assert_eq!(naming(&book, &book.join("images"), true).len(), 1);
    assert!(naming(&book, &book.join("p.png"), false).is_empty());
    // A name with quotes is written in another way.
    fs::write(book.join("d.typ"), r#"#image("the \"old\" map.png")"#).unwrap();
    let quoted = book.join("the \"old\" map.png");
    assert_eq!(naming(&book, &quoted, false), [book.join("d.typ")]);
    fs::write(book.join("c.typ"), "#include \"b.typ\"").unwrap();
    assert_eq!(first_text(&book), None);
    fs::write(book.join("main.typ"), "").unwrap();
    assert_eq!(first_text(&book), Some(book.join("main.typ")));
    fs::remove_dir_all(&book).unwrap();
}
