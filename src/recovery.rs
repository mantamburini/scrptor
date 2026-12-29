//! Safety copies of unsaved documents, to recover them after a crash.
//!
//! Every open document has a slot: `<id>.typ` with the text, `<id>.path` with the file
//! it belongs to, and `<id>.lock`, locked as long as the program lives. A copy whose
//! lock is free belongs to a program that ended badly.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The place where one document is copied.
pub struct Slot {
    base: PathBuf,
    /// Held to tell other instances that the document is in use.
    _lock: File,
    written: Option<String>,
}

/// A document left behind by a crash.
pub struct Orphan {
    pub text: String,
    /// The file it was opened from, if any.
    pub path: Option<PathBuf>,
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

fn remove(base: &Path) {
    for extension in ["typ", "path", "new", "lock"] {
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
        Ok(Self {
            base,
            _lock: lock,
            written: None,
        })
    }

    /// Copies the document, if it has changed since the last copy.
    pub fn write(&mut self, text: &str, path: Option<&Path>) -> io::Result<()> {
        if self.written.as_deref() == Some(text) {
            return Ok(());
        }
        if let Some(path) = path {
            let mut file = private(&self.base.with_extension("path"))?;
            file.write_all(path.as_os_str().as_encoded_bytes())?;
        }
        // The previous copy stays until the new one is complete.
        let new = self.base.with_extension("new");
        let mut file = private(&new)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&new, self.base.with_extension("typ"))?;
        self.written = Some(text.to_owned());
        Ok(())
    }

    /// Deletes the copy: the document is saved, or was given up.
    pub fn clear(&mut self) {
        if self.written.take().is_some() {
            for extension in ["typ", "path"] {
                let _ = fs::remove_file(self.base.with_extension(extension));
            }
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        remove(&self.base);
    }
}

impl Orphan {
    /// Deletes the copy, once it has been recovered or refused.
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
            let path = fs::read_to_string(base.with_extension("path")).ok();
            Some(Orphan {
                text,
                path: path.map(PathBuf::from),
                time,
                base,
                _lock: lock,
            })
        })
        .collect();
    found.sort_by_key(|orphan| orphan.time);
    found
}
