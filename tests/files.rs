//! Files are written whole or not at all.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use scrptor::files::{Version, read, write};

/// A new empty folder, deleted at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("scrptor-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, content: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn count(folder: &Path) -> usize {
    fs::read_dir(folder).unwrap().count()
}

#[test]
fn a_version_is_recognised() {
    let folder = Folder::new("version");
    let path = folder.file("a.typ", "one");
    let (content, version) = read(&path).unwrap();
    assert_eq!(content, b"one");
    assert_eq!(Version::of(&path).unwrap(), version);
    assert_eq!(Version::known(version.as_str()), version);
    // The same time, but another length.
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, "one more").unwrap();
    fs::File::open(&path).unwrap().set_modified(time).unwrap();
    assert_ne!(Version::of(&path).unwrap(), version);
    let version = write(&path, b"three").unwrap();
    assert_eq!(Version::of(&path).unwrap(), version);
    assert_eq!(count(&folder.0), 1);
}

#[test]
fn links_and_permissions_stay() {
    let folder = Folder::new("links");
    let path = folder.file("a.typ", "one");
    mode(&path, 0o640);
    let link = folder.0.join("link.typ");
    symlink("a.typ", &link).unwrap();
    write(&link, b"two").unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read(&path).unwrap(), b"two");
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o640);
    // A second name of the same file.
    let other = folder.0.join("other.typ");
    fs::hard_link(&path, &other).unwrap();
    write(&path, b"3").unwrap();
    assert_eq!(fs::read(&other).unwrap(), b"3");
    // A link to a file that is not there makes it.
    fs::remove_file(&path).unwrap();
    write(&link, b"four").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"four");
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
}

#[test]
fn what_cannot_be_written_stays() {
    let folder = Folder::new("refused");
    let path = folder.file("a.typ", "one");
    mode(&path, 0o440);
    if fs::OpenOptions::new().write(true).open(&path).is_ok() {
        return; // The administrator can write everything.
    }
    assert!(write(&path, b"two").is_err());
    assert_eq!(fs::read(&path).unwrap(), b"one");
    // Only the folder cannot be written.
    mode(&path, 0o640);
    mode(&folder.0, 0o500);
    write(&path, b"2").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"2");
    assert!(write(&folder.0.join("b.typ"), b"new").is_err());
    assert!(write(&folder.0.join("away/b.typ"), b"new").is_err());
    assert_eq!(count(&folder.0), 1);
}

/// The work of the next test, in a process where files cannot be longer than one block.
#[test]
#[ignore = "started by the next test"]
fn without_room() {
    let folder = PathBuf::from(std::env::var_os("SCRPTOR_FOLDER").unwrap());
    for name in ["a.typ", "link.typ", "b.typ", "new.typ"] {
        assert!(write(&folder.join(name), &[b'x'; 5000]).is_err(), "{name}");
    }
}

#[test]
fn a_full_disk_loses_nothing() {
    let folder = Folder::new("full");
    let path = folder.file("a.typ", "one");
    symlink("a.typ", folder.0.join("link.typ")).unwrap();
    let twice = folder.file("b.typ", "two");
    fs::hard_link(&twice, folder.0.join("c.typ")).unwrap();
    let done = Command::new("bash")
        .args(["-c", "ulimit -f 1; trap '' XFSZ; exec \"$@\"", "bash"])
        .arg(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "without_room"])
        .env("SCRPTOR_FOLDER", &folder.0)
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
    assert_eq!(fs::read(&path).unwrap(), b"one");
    assert_eq!(fs::read(&twice).unwrap(), b"two");
    assert_eq!(count(&folder.0), 4);
    if Path::new("/dev/full").exists() {
        assert!(write(Path::new("/dev/full"), b"x").is_err());
    }
}
