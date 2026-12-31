//! What ties a text to its file: where it is, the version read or written last, the shape
//! it is written back with, and the safety copy of what is not saved.
//!
//! A window has one for the file it shows; it knows nothing of windows, so that there can
//! be one for each file of a project.

use std::io;
use std::path::{Path, PathBuf};

use gtk::gio;
use gtk::prelude::*;
use scrptor::files::{self, Shape, Version};
use scrptor::recovery::{Orphan, Slot};

use crate::i18n::tr;

/// Why a text was not written.
#[derive(Debug, PartialEq, Eq)]
pub enum Unwritten {
    /// Another program changed the file after it was read: writing would lose that.
    Changed,
    Failed(String),
}

/// How the file is, compared with what was read or written last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Same,
    /// Another program changed it.
    Changed,
    /// It was deleted, renamed, or its folder is not there.
    Gone,
}

/// The file of a text.
pub struct OnDisk {
    file: Option<gio::File>,
    /// The version read or written last, to notice changes made by other programs.
    version: Option<Version>,
    /// The content read or written last: a file that was only touched is the same.
    content: Option<String>,
    /// The file is not there: the text is only here.
    gone: bool,
    shape: Shape,
    closed: bool,
    /// The folder of the safety copies.
    folder: PathBuf,
    /// Safety copy of what is not saved; none if it cannot be written.
    slot: Option<Slot>,
}

impl OnDisk {
    /// A text without a file yet, with its safety copies in `folder`.
    pub fn new(folder: &Path) -> Self {
        Self {
            file: None,
            version: None,
            content: None,
            gone: false,
            shape: Shape::default(),
            closed: false,
            slot: Slot::new(folder).ok(),
            folder: folder.to_owned(),
        }
    }

    pub fn file(&self) -> Option<&gio::File> {
        self.file.as_ref()
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.file.as_ref()?.path()
    }

    /// The folder of the file.
    pub fn parent(&self) -> Option<PathBuf> {
        self.path()?.parent().map(Path::to_owned)
    }

    /// The name of the file, as it is shown.
    pub fn name(&self) -> Option<String> {
        let name = self.file.as_ref()?.basename()?;
        Some(name.to_string_lossy().into_owned())
    }

    /// Takes another file and gives its text. If it cannot be read nothing changes.
    pub fn open(&mut self, file: &gio::File) -> Result<String, String> {
        let (bytes, version) = read(file)?;
        let content = std::str::from_utf8(&bytes).map_err(|_| tr("not-utf8"))?;
        let (shape, text) = Shape::read(content);
        self.shape = shape;
        self.version = version;
        self.content = Some(content.to_owned());
        self.gone = false;
        self.file = Some(file.clone());
        Ok(text)
    }

    /// Goes back to the file of a text left by a crash, and goes on with its safety copy.
    pub fn recover(&mut self, orphan: Orphan) {
        if let Some(path) = &orphan.path {
            self.go_back(path, &orphan);
        }
        self.slot = Some(orphan.into());
    }

    fn go_back(&mut self, path: &Path, orphan: &Orphan) {
        if let Ok(content) = std::fs::read_to_string(path) {
            self.shape = Shape::read(&content).0;
        }
        self.content = None;
        self.version = match &orphan.version {
            Some(version) => Some(Version::known(version)),
            // Only the times can tell. No file has the version without a name: saving will
            // ask before overwriting newer changes.
            None => match path.metadata().and_then(|data| data.modified()) {
                Ok(time) if time > orphan.time => Some(Version::known("")),
                _ => Version::of(path).ok(),
            },
        };
        self.file = Some(gio::File::for_path(path));
    }

    /// Looks at the file again.
    pub fn look(&mut self) -> State {
        let Some(file) = &self.file else {
            return State::Same;
        };
        let now = version(file);
        self.gone = matches!(now, Err(true));
        if self.gone {
            return State::Gone;
        }
        let now = now.unwrap_or_default();
        if now.is_none() || self.version.is_none() || now == self.version {
            return State::Same;
        }
        let same = self
            .content
            .as_deref()
            .is_some_and(|content| read(file).is_ok_and(|(bytes, _)| bytes == content.as_bytes()));
        if same {
            self.version = now;
            return State::Same;
        }
        State::Changed
    }

    /// The file has another name now.
    pub fn moved(&mut self, file: &gio::File) {
        self.file = Some(file.clone());
    }

    /// Whether the text is only here because its file went away.
    pub fn is_gone(&self) -> bool {
        self.gone
    }

    /// Whether this is the file, maybe called with another name.
    pub fn is(&self, file: &gio::File) -> bool {
        let Some(own) = &self.file else { return false };
        let real = |file: &gio::File| file.path()?.canonicalize().ok();
        own.equal(file) || real(own).is_some_and(|path| real(file) == Some(path))
    }

    /// Writes the text in its file, or in another one that becomes its own. With `over`,
    /// also if another program has changed it.
    pub fn write(
        &mut self,
        text: &str,
        other: Option<&gio::File>,
        over: bool,
    ) -> Result<(), Unwritten> {
        let file = other.or(self.file.as_ref());
        let file = file.cloned().ok_or(Unwritten::Failed(String::new()))?;
        match self.look() {
            State::Changed if other.is_none() && !over => return Err(Unwritten::Changed),
            // Its folder may have gone with it.
            State::Gone if other.is_none() => {
                if let Some(folder) = file.path().as_deref().and_then(Path::parent) {
                    // If it cannot be made, writing the file says why.
                    let _ = std::fs::create_dir_all(folder);
                }
            }
            _ => {}
        }
        let content = self.shape.write(text);
        self.version = write(&file, content.as_bytes()).map_err(Unwritten::Failed)?;
        self.content = Some(content);
        self.gone = false;
        self.file = Some(file);
        Ok(())
    }

    /// Makes the safety copy of a text that is not saved; without a text, takes it away.
    pub fn copy(&mut self, unsaved: Option<&str>) -> io::Result<()> {
        let Some(text) = unsaved else {
            if let Some(slot) = &mut self.slot {
                slot.clear();
            }
            return Ok(());
        };
        if self.closed {
            return Ok(());
        }
        let path = self.path();
        let version = self.version.as_ref().map(Version::as_str);
        if let Some(slot) = &mut self.slot
            && slot.write(text, path.as_deref(), version).is_ok()
        {
            return Ok(());
        }
        // It could not be made when the window was opened, or its folder was deleted. The
        // old copy stays until there is another one.
        let mut slot = Slot::new(&self.folder)?;
        slot.write(text, path.as_deref(), version)?;
        self.slot = Some(slot);
        Ok(())
    }

    /// The text is closed: its safety copy is not needed any more, and none is made.
    pub fn close(&mut self) {
        self.slot = None;
        self.closed = true;
    }
}

/// What went wrong, in the words of the system.
pub fn words(error: &io::Error) -> String {
    let text = error.to_string();
    let end = text.find(" (os error").unwrap_or(text.len());
    text[..end].to_owned()
}

/// The version of a file now, or whether the error is that it is not there. Those that are
/// not on this computer say it themselves.
fn version(file: &gio::File) -> Result<Option<Version>, bool> {
    if let Some(path) = file.path() {
        let version = Version::of(&path).map(Some);
        return version.map_err(|error| error.kind() == io::ErrorKind::NotFound);
    }
    let flags = gio::FileQueryInfoFlags::NONE;
    let info = file.query_info("etag::value", flags, gio::Cancellable::NONE);
    match info {
        Ok(info) => Ok(info.etag().map(Version::known)),
        Err(error) => Err(error.matches(gio::IOErrorEnum::NotFound)),
    }
}

fn read(file: &gio::File) -> Result<(Vec<u8>, Option<Version>), String> {
    if let Some(path) = file.path() {
        let (content, version) = files::read(&path).map_err(|error| words(&error))?;
        return Ok((content, Some(version)));
    }
    let loaded = file.load_contents(gio::Cancellable::NONE);
    let (content, etag) = loaded.map_err(|error| error.message().to_owned())?;
    Ok((content.to_vec(), etag.map(Version::known)))
}

fn write(file: &gio::File, content: &[u8]) -> Result<Option<Version>, String> {
    if let Some(path) = file.path() {
        let version = files::write(&path, content).map_err(|error| words(&error))?;
        return Ok(Some(version));
    }
    let flags = gio::FileCreateFlags::NONE;
    let none = gio::Cancellable::NONE;
    let etag = file.replace_contents(content, None, false, flags, none);
    let etag = etag.map_err(|error| error.message().to_owned())?;
    Ok(etag.map(Version::known))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// A file in a new folder, deleted at the end with the folder.
    struct Trial(PathBuf);

    impl Trial {
        fn new(name: &str, content: &str) -> (Self, OnDisk, gio::File) {
            let folder = std::env::temp_dir();
            let folder = folder.join(format!("scrptor-disk-{name}-{}", std::process::id()));
            fs::create_dir(&folder).unwrap();
            let path = folder.join("a.typ");
            fs::write(&path, content).unwrap();
            let disk = OnDisk::new(&folder.join("recovery"));
            (Self(folder), disk, gio::File::for_path(path))
        }

        fn path(&self) -> PathBuf {
            self.0.join("a.typ")
        }
    }

    impl Drop for Trial {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn changes_of_other_programs_are_seen() {
        let (trial, mut disk, file) = Trial::new("changed", "one\r\n");
        assert_eq!(disk.open(&file).unwrap(), "one\n");
        assert_eq!(disk.look(), State::Same);
        fs::write(trial.path(), "other").unwrap();
        assert_eq!(disk.look(), State::Changed);
        assert_eq!(disk.write("two\n", None, false), Err(Unwritten::Changed));
        assert_eq!(fs::read_to_string(trial.path()).unwrap(), "other");
        disk.write("two\n", None, true).unwrap();
        assert_eq!(fs::read_to_string(trial.path()).unwrap(), "two\r\n");
        // Written again as it was: nothing to say.
        fs::write(trial.path(), "two\r\n").unwrap();
        assert_eq!(disk.look(), State::Same);
        disk.write("three\n", None, false).unwrap();
    }

    #[test]
    fn a_file_that_went_away_is_made_again() {
        let (trial, mut disk, file) = Trial::new("gone", "one");
        disk.open(&file).unwrap();
        fs::rename(trial.path(), trial.0.join("b.typ")).unwrap();
        assert_eq!(disk.look(), State::Gone);
        assert!(disk.is_gone());
        disk.write("two", None, false).unwrap();
        assert!(!disk.is_gone());
        assert_eq!(fs::read_to_string(trial.path()).unwrap(), "two");
        assert_eq!(fs::read_to_string(trial.0.join("b.typ")).unwrap(), "one");
    }

    #[test]
    fn a_failure_changes_nothing() {
        let (trial, mut disk, file) = Trial::new("failure", "one");
        disk.open(&file).unwrap();
        fs::write(trial.0.join("b.typ"), b"\xe8").unwrap();
        let other = gio::File::for_path(trial.0.join("b.typ"));
        assert!(disk.open(&other).is_err());
        let away = gio::File::for_path(trial.0.join("away/b.typ"));
        assert!(matches!(
            disk.write("two", Some(&away), false),
            Err(Unwritten::Failed(_))
        ));
        assert_eq!(disk.path(), Some(trial.path()));
        disk.write("two", None, false).unwrap();
        assert_eq!(fs::read_to_string(trial.path()).unwrap(), "two");
    }

    #[test]
    fn a_file_has_more_names() {
        let (trial, mut disk, file) = Trial::new("names", "one");
        assert!(!disk.is(&file));
        disk.open(&file).unwrap();
        assert!(disk.is(&gio::File::for_path(trial.0.join("./recovery/../a.typ"))));
        assert!(!disk.is(&gio::File::for_path(trial.0.join("b.typ"))));
        #[cfg(unix)]
        {
            let link = trial.0.join("link.typ");
            std::os::unix::fs::symlink("a.typ", &link).unwrap();
            assert!(disk.is(&gio::File::for_path(link)));
        }
    }

    #[test]
    fn after_a_crash_a_newer_file_is_not_overwritten() {
        use scrptor::recovery::orphans;
        let (trial, mut disk, file) = Trial::new("crash", "one");
        disk.open(&file).unwrap();
        disk.copy(Some("mine")).unwrap();
        // The same text left by a program that is not there any more.
        let folder = trial.0.join("left");
        fs::create_dir(&folder).unwrap();
        for entry in fs::read_dir(trial.0.join("recovery")).unwrap() {
            let entry = entry.unwrap();
            fs::copy(entry.path(), folder.join(entry.file_name())).unwrap();
        }
        // Changed before the last copy was made: the times would not tell.
        fs::write(trial.path(), "other").unwrap();
        let old = fs::File::open(trial.path()).unwrap();
        old.set_modified(std::time::UNIX_EPOCH).unwrap();
        let mut after = OnDisk::new(&folder);
        after.recover(orphans(&folder).remove(0));
        assert_eq!(after.path(), Some(trial.path()));
        assert_eq!(after.write("mine", None, false), Err(Unwritten::Changed));
        after.write("mine", None, true).unwrap();
        after.copy(None).unwrap();
        after.close();
        // What was given up does not come back at the next start.
        after.copy(Some("given up")).unwrap();
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    }
}
