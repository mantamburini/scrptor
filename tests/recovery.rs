//! Safety copies of unsaved documents.

use std::path::{Path, PathBuf};

use scrptor::recovery::{Slot, orphans};

/// A new empty folder, deleted at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("scrptor-{name}-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn files(folder: &Path) -> usize {
    std::fs::read_dir(folder).unwrap().count()
}

/// What a crash does: the lock is freed and nothing is deleted.
fn crash(slot: Slot, folder: &Path) {
    let saved: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| (p.clone(), std::fs::read(p).unwrap()))
        .collect();
    drop(slot);
    for (path, content) in saved {
        std::fs::write(path, content).unwrap();
    }
}

#[test]
fn a_copy_in_use_is_not_an_orphan() {
    let folder = Folder::new("used");
    let mut slot = Slot::new(&folder.0).unwrap();
    slot.write("text", None, None).unwrap();
    assert!(orphans(&folder.0).is_empty());
    drop(slot);
    assert_eq!(files(&folder.0), 0);
}

#[test]
fn after_a_crash() {
    let folder = Folder::new("crash");
    let mut slot = Slot::new(&folder.0).unwrap();
    slot.write("one", Some(Path::new("/a/b.typ")), None)
        .unwrap();
    slot.write("due è", Some(Path::new("/a/b.typ")), None)
        .unwrap();
    crash(slot, &folder.0);
    let mut found = orphans(&folder.0);
    assert_eq!(found.len(), 1);
    // Another instance leaves it alone.
    assert!(orphans(&folder.0).is_empty());
    let orphan = found.remove(0);
    assert_eq!(orphan.text, "due è");
    assert_eq!(orphan.path.as_deref(), Some(Path::new("/a/b.typ")));
    orphan.discard();
    assert_eq!(files(&folder.0), 0);
}

#[test]
fn nothing_is_left_for_a_saved_document() {
    let folder = Folder::new("saved");
    let mut slot = Slot::new(&folder.0).unwrap();
    slot.write("text", None, None).unwrap();
    slot.clear();
    crash(slot, &folder.0);
    assert!(orphans(&folder.0).is_empty());
    assert_eq!(files(&folder.0), 0);
    assert!(orphans(Path::new("/nonexistent")).is_empty());
}

#[cfg(unix)]
#[test]
fn copies_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("private");
    let mut slot = Slot::new(&folder.0).unwrap();
    slot.write("text", None, None).unwrap();
    for entry in std::fs::read_dir(&folder.0).unwrap() {
        let mode = entry.unwrap().metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }
}

#[test]
fn the_version_of_the_file_is_kept() {
    let folder = Folder::new("versions");
    let path = Some(Path::new("/a/b.typ"));
    let mut slot = Slot::new(&folder.0).unwrap();
    slot.write("one", path, Some("1 3")).unwrap();
    // The same text, after the file was written.
    slot.write("one", path, Some("2 3")).unwrap();
    crash(slot, &folder.0);
    let found = orphans(&folder.0);
    assert_eq!(found[0].version.as_deref(), Some("2 3"));
    drop(found);
    // A copy of version 0.1 does not have it.
    for entry in std::fs::read_dir(&folder.0).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "version") {
            std::fs::remove_file(path).unwrap();
        }
    }
    let found = orphans(&folder.0);
    assert_eq!((found[0].text.as_str(), &found[0].version), ("one", &None));
    assert_eq!(found[0].path.as_deref(), path);
}

#[cfg(unix)]
#[test]
fn a_recovered_copy_stays_until_there_is_another() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("adopted");
    let mode = |mode| {
        std::fs::set_permissions(&folder.0, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let path = Some(Path::new("/a/b.typ"));
    let mut slot = Slot::new(&folder.0).unwrap();
    slot.write("one", path, Some("1 3")).unwrap();
    crash(slot, &folder.0);
    let mut slot = Slot::from(orphans(&folder.0).remove(0));
    // It is in use again.
    assert!(orphans(&folder.0).is_empty());
    // Nothing can be written: what was recovered is still there after another crash.
    mode(0o500);
    let refused = slot.write("two", path, Some("1 3")).is_err();
    mode(0o700);
    crash(slot, &folder.0);
    let orphan = orphans(&folder.0).remove(0);
    assert!(!refused || orphan.text == "one");
    assert_eq!(orphan.path.as_deref(), path);
    // When it can, the new one takes its place.
    let mut slot = Slot::from(orphan);
    slot.write("three", path, Some("1 3")).unwrap();
    crash(slot, &folder.0);
    let mut found = orphans(&folder.0);
    assert_eq!((found.len(), found[0].text.as_str()), (1, "three"));
    drop(Slot::from(found.remove(0)));
    assert_eq!(files(&folder.0), 0);
}

#[cfg(unix)]
#[test]
fn a_name_that_is_not_utf8_is_kept() {
    use std::os::unix::ffi::OsStrExt;
    let folder = Folder::new("names");
    let path = Path::new(std::ffi::OsStr::from_bytes(b"/a/caff\xe8.typ"));
    let mut slot = Slot::new(&folder.0).unwrap();
    slot.write("one", Some(path), None).unwrap();
    crash(slot, &folder.0);
    assert_eq!(orphans(&folder.0)[0].path.as_deref(), Some(path));
}
