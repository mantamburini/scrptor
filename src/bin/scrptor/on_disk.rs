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

/// The file of a text.
pub struct OnDisk {
    file: Option<gio::File>,
    /// The version read or written last, to notice changes made by other programs.
    version: Option<Version>,
    shape: Shape,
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
            shape: Shape::default(),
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

    /// Whether another program has changed the file.
    fn is_changed(&self) -> bool {
        let now = self.file.as_ref().and_then(version);
        now.is_some() && self.version.is_some() && now != self.version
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
        if other.is_none() && !over && self.is_changed() {
            return Err(Unwritten::Changed);
        }
        let content = self.shape.write(text);
        self.version = write(&file, content.as_bytes()).map_err(Unwritten::Failed)?;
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

    /// The text is closed: its safety copy is not needed any more.
    pub fn close(&mut self) {
        self.slot = None;
    }
}

/// What went wrong, in the words of the system.
fn words(error: &io::Error) -> String {
    let text = error.to_string();
    let end = text.find(" (os error").unwrap_or(text.len());
    text[..end].to_owned()
}

/// The version of a file now. Those that are not on this computer say it themselves.
fn version(file: &gio::File) -> Option<Version> {
    if let Some(path) = file.path() {
        return Version::of(&path).ok();
    }
    let flags = gio::FileQueryInfoFlags::NONE;
    let info = file.query_info("etag::value", flags, gio::Cancellable::NONE);
    info.ok()?.etag().map(Version::known)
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
