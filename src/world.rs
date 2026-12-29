//! The Typst "world": the document being edited, fonts, project files and packages.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_kit::datetime::Time;
use typst_kit::downloader::SystemDownloader;
use typst_kit::files::{FileStore, FsRoot, SystemFiles};
use typst_kit::fonts::{self, FontStore};
use typst_kit::packages::SystemPackages;

/// Loads the embedded fonts and scans the system ones (slow: do it once).
pub fn load_fonts() -> Arc<FontStore> {
    let mut store = FontStore::new();
    store.extend(fonts::system());
    store.extend(fonts::embedded());
    Arc::new(store)
}

/// Compilation environment whose main file lives in memory.
pub struct EditorWorld {
    library: LazyHash<Library>,
    fonts: Arc<FontStore>,
    files: FileStore<SystemFiles>,
    time: Time,
    main: Source,
}

impl EditorWorld {
    /// Creates a world for the document at `path` (or an unsaved one).
    pub fn new(path: Option<&Path>, fonts: Arc<FontStore>) -> Self {
        let root = path
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let name = path
            .and_then(Path::file_name)
            .and_then(|n| VirtualPath::new(n.to_string_lossy().as_ref()).ok())
            .unwrap_or_else(|| VirtualPath::new("senza-titolo.typ").expect("valid path"));
        let id = RootedPath::new(VirtualRoot::Project, name).intern();
        let packages = SystemPackages::new(SystemDownloader::new("editor-typ"));
        Self {
            library: LazyHash::new(Library::default()),
            fonts,
            files: FileStore::new(SystemFiles::new(FsRoot::new(root), packages)),
            time: Time::system(),
            main: Source::new(id, String::new()),
        }
    }

    /// Replaces the main text, reparsing only what changed.
    pub fn set_text(&mut self, text: &str) {
        self.main.replace(text);
        self.files.reset();
        self.time.reset();
    }

    /// The main source, with the spans used by the last compilation.
    pub fn main_source(&self) -> &Source {
        &self.main
    }
}

impl World for EditorWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.fonts.book()
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            self.files.source(id)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.main.id() {
            return Err(FileError::Other(Some(
                "il documento non può leggere se stesso".into(),
            )));
        }
        self.files.file(id)
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.font(index)
    }

    fn today(&self, offset: Option<Duration>) -> Option<Datetime> {
        self.time.today(offset)
    }
}
