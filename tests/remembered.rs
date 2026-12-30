//! The list of the last files and the size of the window.

use std::path::{Path, PathBuf};

use scrptor::remembered::{Size, add_file, files, forget_file, forget_files, set_size, size};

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
