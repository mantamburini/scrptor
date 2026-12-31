//! The Typst "world": the files being edited, fonts, project files and packages.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_kit::datetime::Time;
use typst_kit::downloader::SystemDownloader;
use typst_kit::files::{FileLoader, FileStore, FsRoot, SystemFiles};
use typst_kit::fonts::{self, FontStore};
use typst_kit::packages::SystemPackages;

use crate::files::Shape;

/// Loads the embedded fonts and scans the system ones (slow: do it once).
pub fn load_fonts() -> Arc<FontStore> {
    let mut store = FontStore::new();
    store.extend(fonts::system());
    store.extend(fonts::embedded());
    Arc::new(store)
}

/// Files on disk; the ends of line are the plain ones, as in an open document: what is
/// found on the page has the same place in both.
struct Disk(SystemFiles);

impl FileLoader for Disk {
    fn load(&self, id: FileId) -> FileResult<Bytes> {
        let bytes = self.0.load(id)?;
        if is_text(id)
            && bytes.contains(&b'\r')
            && let Ok(text) = std::str::from_utf8(&bytes)
        {
            return Ok(Bytes::from_string(Shape::read(text).1));
        }
        Ok(bytes)
    }
}

/// Whether it is a Typst file of the project.
fn is_text(id: FileId) -> bool {
    *id.get().root() == VirtualRoot::Project && id.get().vpath().extension() == Some("typ")
}

/// Where the files of a project are: the names Typst gives them, and their paths.
#[derive(Debug, Clone)]
pub(crate) struct Root {
    folder: PathBuf,
    main: FileId,
    /// As it was given: its name can be one that Typst does not accept.
    main_path: Option<PathBuf>,
}

impl Root {
    fn new(main: Option<&Path>) -> Self {
        let folder = main
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let name = main
            .and_then(Path::file_name)
            .and_then(|n| VirtualPath::new(n.to_string_lossy().as_ref()).ok())
            .unwrap_or_else(|| VirtualPath::new("untitled.typ").expect("valid path"));
        Self {
            folder,
            main: RootedPath::new(VirtualRoot::Project, name).intern(),
            main_path: main.map(Path::to_path_buf),
        }
    }

    pub(crate) fn main(&self) -> FileId {
        self.main
    }

    /// The name of a file, if it is in the folder of the main one.
    pub(crate) fn id(&self, path: &Path) -> Option<FileId> {
        if self.main_path.as_deref() == Some(path) {
            return Some(self.main);
        }
        let inside = VirtualPath::virtualize(&self.folder, path).ok();
        let inside = inside.or_else(|| {
            let relative = path.is_relative().then(|| path.to_str()).flatten();
            VirtualPath::new(relative?).ok()
        })?;
        Some(RootedPath::new(VirtualRoot::Project, inside).intern())
    }

    pub(crate) fn path(&self, id: FileId) -> PathBuf {
        if id == self.main
            && let Some(path) = &self.main_path
        {
            return path.clone();
        }
        let path = id.get().vpath();
        path.realize(&self.folder)
            .unwrap_or_else(|_| self.folder.join(path.get_without_slash()))
    }
}

/// Compilation environment of a project. The files open in the editor live in memory, the
/// others are read from disk; one is the active one, where it is being written.
pub struct EditorWorld {
    library: LazyHash<Library>,
    fonts: Arc<FontStore>,
    files: FileStore<Disk>,
    time: Time,
    root: Root,
    active: FileId,
    open: HashMap<FileId, Source>,
    /// Files with signs in place of code that does not work, until the next change.
    patched: HashMap<FileId, Source>,
    /// The files of the project read by the last compilation, as they were.
    used: Mutex<HashMap<FileId, Source>>,
}

impl EditorWorld {
    /// Creates a world for the document at `path` (or an unsaved one), which is also the
    /// active file.
    pub fn new(path: Option<&Path>, fonts: Arc<FontStore>) -> Self {
        let root = Root::new(path);
        let packages = SystemPackages::new(SystemDownloader::new("scrptor"));
        let files = SystemFiles::new(FsRoot::new(root.folder.clone()), packages);
        Self {
            library: LazyHash::new(Library::default()),
            fonts,
            files: FileStore::new(Disk(files)),
            time: Time::system(),
            active: root.main,
            root,
            open: HashMap::new(),
            patched: HashMap::new(),
            used: Mutex::default(),
        }
    }

    pub(crate) fn root(&self) -> &Root {
        &self.root
    }

    pub(crate) fn active(&self) -> FileId {
        self.active
    }

    pub(crate) fn set_active(&mut self, file: FileId) {
        self.active = file;
    }

    /// Replaces the text of the active file, reparsing only what changed. The files on
    /// disk are read again.
    pub fn set_text(&mut self, text: &str) {
        self.set_file(self.active, Some(text));
        self.renew();
    }

    /// The text of an open file; without one, it is on disk.
    pub(crate) fn set_file(&mut self, id: FileId, text: Option<&str>) {
        match (self.open.get_mut(&id), text) {
            (Some(source), Some(text)) => {
                source.replace(text);
            }
            (None, Some(text)) => {
                self.open.insert(id, Source::new(id, text.to_owned()));
            }
            (_, None) => {
                self.open.remove(&id);
            }
        }
    }

    /// Puts the files as they are, in memory and on disk, in place of those of before.
    pub(crate) fn renew(&mut self) {
        self.patched.clear();
        self.forget_used();
        self.files.reset();
        self.time.reset();
    }

    /// Changes a file only for the next compilation.
    pub(crate) fn patch(&mut self, id: FileId, source: Source) {
        self.patched.insert(id, source);
        self.forget_used();
    }

    fn forget_used(&mut self) {
        let used = self.used.get_mut();
        used.unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// The files of the project read by the last compilation, with the spans it used.
    pub(crate) fn used(&self) -> HashMap<FileId, Source> {
        let used = self.used.lock();
        used.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The same for the same files with the same text.
    pub(crate) fn used_hash(&self) -> u128 {
        let used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        let each = used.iter().map(|file| typst::utils::hash128(&file));
        each.fold(0, u128::wrapping_add)
    }

    /// The active file, with the spans used by the last compilation.
    pub fn active_source(&self) -> FileResult<Source> {
        self.source(self.active)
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
        self.root.main
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        let known = self.patched.get(&id).or_else(|| self.open.get(&id));
        let source = match known {
            Some(source) => source.clone(),
            None => self.files.source(id)?,
        };
        if *id.get().root() == VirtualRoot::Project {
            let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
            used.entry(id).or_insert_with(|| source.clone());
        }
        Ok(source)
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.root.main {
            return Err(FileError::Other(Some(
                "the document cannot read itself".into(),
            )));
        }
        if let Some(source) = self.open.get(&id) {
            return Ok(Bytes::from_string(source.clone()));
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
