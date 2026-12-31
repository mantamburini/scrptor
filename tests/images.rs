//! Image files next to the document.

use std::fs;
use std::path::PathBuf;

use scrptor::images::{FOLDER, is_image, link, store};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("scrptor-images-{}", std::process::id()));
        fs::create_dir_all(path.join("doc/pictures")).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn images_end_up_next_to_the_document() {
    let folder = Folder::new();
    let document = folder.0.join("doc/a.typ");
    let inside = folder.0.join("doc/pictures/è.png");
    let outside = folder.0.join("x.png");
    fs::write(&inside, "1").unwrap();
    fs::write(&outside, "2").unwrap();
    assert_eq!(link(&document, &inside, FOLDER).unwrap(), "pictures/è.png");
    assert_eq!(link(&document, &outside, FOLDER).unwrap(), "images/x.png");
    // The same image again, then another one with the same name.
    assert_eq!(link(&document, &outside, FOLDER).unwrap(), "images/x.png");
    fs::write(&outside, "3").unwrap();
    assert_eq!(link(&document, &outside, FOLDER).unwrap(), "images/x-2.png");
    assert_eq!(fs::read(folder.0.join("doc/images/x.png")).unwrap(), b"2");
    assert_eq!(
        store(&document, "", "image.png", b"4").unwrap(),
        "image.png"
    );
    assert!(link(&document, &folder.0.join("missing.png"), FOLDER).is_err());
}

#[test]
fn image_names() {
    assert!(is_image("a/B.JPG".as_ref()) && is_image("a.svg".as_ref()));
    assert!(!is_image("a.typ".as_ref()) && !is_image("png".as_ref()));
}

#[test]
fn an_image_of_the_book_is_not_copied_for_a_chapter() {
    let book = std::env::temp_dir().join(format!("scrptor-in-book-{}", std::process::id()));
    std::fs::create_dir_all(book.join("chapters")).unwrap();
    std::fs::create_dir_all(book.join("images")).unwrap();
    let (chapter, map) = (book.join("chapters/a.typ"), book.join("images/map.png"));
    std::fs::write(&map, "").unwrap();
    let path = |document| scrptor::images::in_book(&book, document, &map);
    assert_eq!(path(&chapter).as_deref(), Some("../images/map.png"));
    assert_eq!(
        path(&book.join("book.typ")).as_deref(),
        Some("images/map.png")
    );
    // Typst does not read what is over the folder of the book.
    let chapters = book.join("chapters");
    assert_eq!(scrptor::images::in_book(&chapters, &chapter, &map), None);
    std::fs::remove_dir_all(&book).unwrap();
}
