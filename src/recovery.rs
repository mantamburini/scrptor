//! Safety copies of unsaved documents, to recover them after a crash.
//!
//! Every open document has a slot: `<id>.typ` with the text, `<id>.path` with the file
//! it belongs to, `<id>.version` with the version of that file it comes from, and
//! `<id>.lock`, locked as long as the program lives. A copy whose lock is free belongs to
//! a program that ended badly.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The files of a slot, in the order they are written: a text is never next to the version
/// of a file it does not come from.
const PARTS: [&str; 3] = ["path", "version", "typ"];

/// The place where one document is copied.
pub struct Slot {
    base: PathBuf,
    /// Held to tell other instances that the document is in use.
    _lock: File,
    /// What is in each of the files.
    written: [Option<Vec<u8>>; 3],
}

/// A document left behind by a crash.
pub struct Orphan {
    pub text: String,
    /// The file it was opened from, if any.
    pub path: Option<PathBuf>,
    /// The version of that file it comes from; copies made by version 0.1 lack it.
    pub version: Option<String>,
    pub time: SystemTime,
    base: PathBuf,
    /// Two instances must not recover the same document.
    _lock: File,
}

/// A file only the user can read, as the document may be private.
fn private(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// A path as it was written, also if its name is not in UTF-8.
fn path_from(bytes: Vec<u8>) -> Option<PathBuf> {
    #[cfg(unix)]
    let path: OsString = std::os::unix::ffi::OsStringExt::from_vec(bytes);
    #[cfg(not(unix))]
    let path: OsString = String::from_utf8(bytes).ok()?.into();
    // Version 0.1 could leave it empty with a full disk.
    (!path.is_empty()).then(|| path.into())
}

fn remove(base: &Path) {
    for extension in PARTS.into_iter().chain(["new", "lock"]) {
        let _ = fs::remove_file(base.with_extension(extension));
    }
}

impl Slot {
    /// Reserves a slot in `folder`.
    pub fn new(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let stamp = now.map_or(0, |d| d.as_nanos());
        let base = folder.join(format!("{stamp}-{}", std::process::id()));
        let lock = private(&base.with_extension("lock"))?;
        lock.try_lock()?;
        // Another program at its start may have just taken it for one left by a crash.
        fs::metadata(base.with_extension("lock"))?;
        Ok(Self {
            base,
            _lock: lock,
            written: Default::default(),
        })
    }

    /// Copies the document, if it has changed since the last copy. `version` is that of
    /// the file at `path` the text comes from.
    pub fn write(
        &mut self,
        text: &str,
        path: Option<&Path>,
        version: Option<&str>,
    ) -> io::Result<()> {
        let path = path.map(|path| path.as_os_str().as_encoded_bytes());
        let version = version.map(str::as_bytes);
        let parts = [path, version, Some(text.as_bytes())];
        for (index, part) in parts.into_iter().enumerate() {
            if self.written[index].as_deref() != part {
                self.replace(PARTS[index], part)?;
                self.written[index] = part.map(<[u8]>::to_owned);
            }
        }
        Ok(())
    }

    /// Writes one of the files. The previous one stays until the new one is complete.
    fn replace(&self, extension: &str, content: Option<&[u8]>) -> io::Result<()> {
        let place = self.base.with_extension(extension);
        let Some(content) = content else {
            let _ = fs::remove_file(place);
            return Ok(());
        };
        let new = self.base.with_extension("new");
        let done = private(&new).and_then(|mut file| {
            file.write_all(content)?;
            file.sync_all()
        });
        done.and_then(|()| fs::rename(&new, place))
            .inspect_err(|_| {
                let _ = fs::remove_file(&new);
            })
    }

    /// Deletes the copy: the document is saved, or was given up.
    pub fn clear(&mut self) {
        if self.written.iter().any(Option::is_some) {
            // The text first: alone, the others are nothing to recover.
            for extension in PARTS.into_iter().rev() {
                let _ = fs::remove_file(self.base.with_extension(extension));
            }
            self.written = Default::default();
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        remove(&self.base);
    }
}

impl From<Orphan> for Slot {
    /// Goes on with the copy left by a crash, which stays where it is until a newer one
    /// takes its place: nothing is lost if the disk is full, or at another crash.
    fn from(orphan: Orphan) -> Self {
        let path = orphan.path.map(|p| p.into_os_string().into_encoded_bytes());
        let version = orphan.version.map(String::into_bytes);
        Self {
            base: orphan.base,
            _lock: orphan._lock,
            written: [path, version, Some(orphan.text.into_bytes())],
        }
    }
}

impl Orphan {
    /// Deletes the copy, if it is refused.
    pub fn discard(self) {
        remove(&self.base);
    }
}

/// The documents left in `folder` by programs that are not running any more.
pub fn orphans(folder: &Path) -> Vec<Orphan> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "lock"))
        .filter_map(|path| {
            let lock = File::open(&path).ok()?;
            lock.try_lock().ok()?;
            let base = path.with_extension("");
            let copy = base.with_extension("typ");
            let Ok(text) = fs::read_to_string(&copy) else {
                if !copy.exists() {
                    // It ended badly, but with nothing to recover.
                    remove(&base);
                }
                return None;
            };
            let time = fs::metadata(&copy).and_then(|m| m.modified()).ok()?;
            let part = |name| fs::read(base.with_extension(name)).ok();
            Some(Orphan {
                text,
                path: part("path").and_then(path_from),
                version: part("version").and_then(|v| String::from_utf8(v).ok()),
                time,
                base,
                _lock: lock,
            })
        })
        .collect();
    found.sort_by_key(|orphan| orphan.time);
    found
}
