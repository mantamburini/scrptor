//! The list of the last files and the size of the window.

use std::path::{Path, PathBuf};

use scrptor::remembered::{
    Folder, Size, add_file, book, files, forget_file, forget_files, set_book, set_folder, set_size,
    size,
};

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("scrptor-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

#[test]
fn the_last_file_comes_first() {
    let folder = folder("recent");
    assert!(files(&folder).is_empty());
    for i in 0..15 {
        add_file(&folder, Path::new(&format!("/docs/{i}.typ")));
    }
    add_file(&folder, Path::new("/docs/9.typ"));
    add_file(&folder, Path::new("relative.typ"));
    add_file(&folder, Path::new("/docs/two\nlines.typ"));
    let all = files(&folder);
    assert_eq!(all.len(), 10);
    assert_eq!(all[0], Path::new("/docs/9.typ"));
    assert_eq!(all[1], Path::new("/docs/14.typ"));
    assert_eq!(all.iter().filter(|f| f.ends_with("9.typ")).count(), 1);
    forget_file(&folder, Path::new("/docs/9.typ"));
    assert_eq!(files(&folder)[0], Path::new("/docs/14.typ"));
    forget_files(&folder);
    assert!(files(&folder).is_empty());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_size_of_the_window() {
    let folder = folder("size");
    assert_eq!(size(&folder), None);
    for maximized in [true, false] {
        let new = Size {
            width: 1200,
            height: 800,
            maximized,
        };
        set_size(&folder, new);
        assert_eq!(size(&folder), Some(new));
    }
    for wrong in ["", "1200", "a b", "-5 800", "10 10", "99999999999 800"] {
        std::fs::write(folder.join("window.txt"), wrong).unwrap();
        assert_eq!(size(&folder), None, "{wrong}");
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_book_a_file_is_opened_in() {
    let folder = folder("book");
    let (chapter, main) = (Path::new("/docs/one.typ"), Path::new("/docs/book.typ"));
    assert_eq!(book(&folder, chapter), None);
    set_book(&folder, chapter, main);
    set_book(&folder, Path::new("/docs/two.typ"), main);
    assert_eq!(book(&folder, chapter).as_deref(), Some(main));
    // The last choice is the one that counts, and a file can be alone.
    set_book(&folder, chapter, chapter);
    assert_eq!(book(&folder, chapter).as_deref(), Some(chapter));
    // A name that would break the list is not kept.
    set_book(&folder, Path::new("/docs/a\nb.typ"), main);
    assert_eq!(book(&folder, Path::new("/docs/a\nb.typ")), None);
    for i in 0..300 {
        set_book(&folder, Path::new(&format!("/docs/{i}.typ")), main);
    }
    assert_eq!(book(&folder, chapter), None);
    assert!(book(&folder, Path::new("/docs/299.typ")).is_some());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_folder_comes_back_as_it_was() {
    use scrptor::remembered::folder as known;
    let data = folder("folders");
    let (book, other) = (Path::new("/docs/book"), Path::new("/docs/book two"));
    assert_eq!(known(&data, book), None);
    let state = Folder {
        file: Some("/docs/book/a b.typ".into()),
        caret: 42,
        outline: false,
        open: vec!["/docs/book/images".into(), "/docs/book/notes".into()],
        ..Folder::default()
    };
    set_folder(&data, book, &state);
    set_folder(&data, other, &Folder::default());
    assert_eq!(known(&data, book), Some(state.clone()));
    assert_eq!(known(&data, other), Some(Folder::default()));
    let closed = Folder {
        panel: false,
        ..state
    };
    set_folder(&data, book, &closed);
    assert_eq!(known(&data, book), Some(closed));
    std::fs::remove_dir_all(&data).unwrap();
}
