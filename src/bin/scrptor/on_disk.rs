//! What ties a text to its file: where it is, the version read or written last, the shape
//! it is written back with, and the safety copy of what is not saved.
//!
//! A window has one for the file it shows; it knows nothing of windows, so that there can
//! be one for each file of a project.

use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use gtk::prelude::*;
use gtk::{gio, glib};
use scrptor::files::Shape;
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
    /// Identifies the version on disk, to notice changes made by other programs.
    etag: Option<glib::GString>,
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
            etag: None,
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
        let loaded = file.load_contents(gio::Cancellable::NONE);
        let (bytes, etag) = loaded.map_err(|error| error.message().to_owned())?;
        let content = std::str::from_utf8(&bytes).map_err(|_| tr("not-utf8"))?;
        let (shape, text) = Shape::read(content);
        self.shape = shape;
        self.etag = etag;
        self.file = Some(file.clone());
        Ok(text)
    }

    /// Leaves the file: the text is a new one.
    pub fn forget(&mut self) {
        self.file = None;
        self.etag = None;
        self.shape = Shape::default();
    }

    /// Goes back to the file of a text left by a crash.
    pub fn recover(&mut self, orphan: &Orphan) {
        self.forget();
        let Some(path) = &orphan.path else { return };
        let file = gio::File::for_path(path);
        let flags = gio::FileQueryInfoFlags::NONE;
        let info = file.query_info("etag::value", flags, gio::Cancellable::NONE);
        let time = path.metadata().and_then(|data| data.modified());
        if let Ok(content) = std::fs::read_to_string(path) {
            self.shape = Shape::read(&content).0;
        }
        // With an impossible tag, saving asks before overwriting newer changes.
        self.etag = match time.unwrap_or(UNIX_EPOCH) > orphan.time {
            true => Some("changed".into()),
            false => info.ok().and_then(|info| info.etag()),
        };
        self.file = Some(file);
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
        let etag = self.etag.as_deref().filter(|_| other.is_none() && !over);
        let result = file.replace_contents(
            self.shape.write(text).as_bytes(),
            etag,
            false,
            gio::FileCreateFlags::NONE,
            gio::Cancellable::NONE,
        );
        self.etag = result.map_err(|error| match error.matches(gio::IOErrorEnum::WrongEtag) {
            true => Unwritten::Changed,
            false => Unwritten::Failed(error.message().to_owned()),
        })?;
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
        let slot = match &mut self.slot {
            Some(slot) => slot,
            // It could not be made when the window was opened.
            None => self.slot.insert(Slot::new(&self.folder)?),
        };
        slot.write(text, path.as_deref())
    }

    /// The text is closed: its safety copy is not needed any more.
    pub fn close(&mut self) {
        self.slot = None;
    }
}
