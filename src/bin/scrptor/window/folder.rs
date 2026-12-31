//! The folder of the window: its files are beside the page, and one goes from one to the
//! other without looking for them.

use scrptor::folder::{first_text, is_text, name, naming};
use scrptor::project::{Project, find_books, from_disk};

use super::*;
use crate::file_tree::{FileTree, Marks, Request};
use crate::go_to_file;
use crate::on_disk::words;

/// The folder that is open, if there is one, and what is known of its files.
pub(super) struct Folder {
    path: RefCell<Option<PathBuf>>,
    tree: Rc<FileTree>,
    /// The two parts of the panel, each with the button that folds it.
    files: Fold,
    outline: Fold,
    parts: gtk::Paned,
    /// Where the caret was in the files that were left.
    places: RefCell<HashMap<PathBuf, usize>>,
    /// What was written of it for the next time.
    remembered: RefCell<Option<remembered::Folder>>,
    /// The files that were written in, the last one first.
    last: RefCell<Vec<PathBuf>>,
}

/// A part of the panel that can be folded, so that only its name is seen.
struct Fold {
    root: gtk::Box,
    head: gtk::Box,
    button: gtk::ToggleButton,
}

impl Fold {
    fn new(title: &str, content: &impl IsA<gtk::Widget>) -> Self {
        let arrow = gtk::Image::from_icon_name("pan-down-symbolic");
        let label = gtk::Label::builder().label(tr(title)).xalign(0.0).build();
        label.add_css_class("caption-heading");
        let inside = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        inside.append(&arrow);
        inside.append(&label);
        let button = gtk::ToggleButton::builder()
            .child(&inside)
            .active(true)
            .hexpand(true)
            .css_classes(["flat", "fold"])
            .build();
        let shown = button.bind_property("active", content, "visible");
        shown.sync_create().build();
        button.connect_active_notify(move |button| {
            arrow.set_icon_name(Some(match button.is_active() {
                true => "pan-down-symbolic",
                false => "pan-end-symbolic",
            }));
        });
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        head.append(&button);
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&head);
        root.append(content);
        Self { root, head, button }
    }
}

impl Folder {
    /// Puts the files over what the panel already has.
    pub(super) fn new(panel: &Outline, chapters: &ProjectPanel) -> Self {
        let tree = FileTree::new();
        let files = Fold::new("tree-title", &tree.root);
        for (icon, tip, is_folder) in [
            ("document-new-symbolic", "tree-new-file", false),
            ("folder-new-symbolic", "tree-new-folder", true),
        ] {
            let button = gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(tr(tip))
                .css_classes(["flat"])
                .build();
            let tree = Rc::downgrade(&tree);
            button.connect_clicked(move |_| {
                if let Some(tree) = tree.upgrade() {
                    tree.start_new(is_folder);
                }
            });
            files.head.append(&button);
        }
        let below = gtk::Box::new(gtk::Orientation::Vertical, 0);
        panel.root.remove(&panel.scroller);
        below.append(&panel.scroller);
        below.append(&chapters.root);
        let outline = Fold::new("outline-title", &below);
        files.root.set_visible(false);
        outline.head.set_visible(false);
        let parts = gtk::Paned::builder()
            .orientation(gtk::Orientation::Vertical)
            .start_child(&files.root)
            .end_child(&outline.root)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .vexpand(true)
            .build();
        panel.root.append(&parts);
        Self {
            path: RefCell::default(),
            tree,
            files,
            outline,
            parts,
            places: RefCell::default(),
            remembered: RefCell::default(),
            last: RefCell::default(),
        }
    }

    pub(super) fn path(&self) -> Option<PathBuf> {
        self.path.borrow().clone()
    }

    /// The keyboard goes to the files; false if they are not seen.
    pub(super) fn focus(&self) -> bool {
        self.tree.focus()
    }

    /// A folded part leaves its place to the other one.
    fn divide(&self) {
        let (files, outline) = (&self.files.button, &self.outline.button);
        match (files.is_active(), outline.is_active()) {
            (false, _) => self.parts.set_position(0),
            (true, false) => self.parts.set_position(i32::MAX),
            (true, true) => {
                let height = self.parts.height();
                self.parts.set_position(match height > 0 {
                    true => height / 2,
                    false => 320,
                });
            }
        }
    }
}

/// Writes the new name of a file in a book that is not open.
fn rename_on_disk(main: &Path, from: &Path, to: &Path) -> Result<(), String> {
    loop {
        let project = Project::read(main, &from_disk);
        let parts = project.parts();
        let index = parts.iter().position(|part| part.path == from);
        let Some(change) = index.and_then(|index| project.renamed(index, to)) else {
            return Ok(());
        };
        // With the ends of line and the encoding that it has.
        let mut disk = OnDisk::new(&recovery_folder());
        let text = disk.open(&gio::File::for_path(&change.file))?;
        let mut document = Document::new(&text);
        document.replace_code(&change.range, &change.text)?;
        match disk.write(document.text(), None, false) {
            Err(Unwritten::Failed(error)) => return Err(error),
            Err(Unwritten::Changed) => return Err(tr("disk-changed")),
            Ok(()) => {}
        }
    }
}

impl Editor {
    pub(super) fn connect_folder(self: &Rc<Self>) {
        let editor = Rc::downgrade(self);
        self.folder.tree.connect_asked(move |request| {
            if let Some(editor) = editor.upgrade() {
                glib::spawn_future_local(async move { editor.answer(request).await });
            }
        });
        for fold in [&self.folder.files, &self.folder.outline] {
            let editor = Rc::downgrade(self);
            fold.button.connect_active_notify(move |_| {
                if let Some(editor) = editor.upgrade() {
                    editor.folder.divide();
                    editor.remember_folder();
                }
            });
        }
        self.outline.root.connect_visible_notify({
            let editor = Rc::downgrade(self);
            move |panel| {
                if let Some(editor) = editor.upgrade()
                    && panel.is_visible()
                {
                    editor.folder.tree.show_active();
                }
            }
        });
        self.allow(&FOLDER_COMMANDS, false);
    }

    pub(super) async fn choose_folder(&self) {
        let near = self.folder.path().unwrap_or_else(|| self.near());
        let dialog = gtk::FileDialog::builder()
            .title(tr("folder-open"))
            .initial_folder(&gio::File::for_path(near))
            .build();
        let chosen = dialog.select_folder_future(Some(&self.window)).await;
        if let Some(path) = chosen.ok().and_then(|folder| folder.path()) {
            self.open_folder(&path).await;
        }
    }

    /// Opens a folder in this window, with the file that was open in it the last time.
    pub(super) async fn open_folder(&self, folder: &Path) {
        if self.folder.path().as_deref() == Some(folder) {
            return;
        }
        let other = open_editors().into_iter().find(|editor| {
            editor.window != self.window && editor.folder.path().as_deref() == Some(folder)
        });
        if let Some(editor) = other {
            return editor.window.present();
        }
        if let Err(error) = std::fs::read_dir(folder) {
            remembered::forget_file(&data_folder(), folder);
            self.show_recent();
            let about = format!("{}\n{}", folder.display(), words(&error));
            return self.alert(&tr("folder-failed"), &about);
        }
        // The document may be of the folder: then it goes on.
        let stays = self.active().is_some_and(|path| path.starts_with(folder));
        if !stays && !self.confirm_discard().await {
            return;
        }
        self.remember_folder();
        let known = remembered::folder(&data_folder(), folder);
        let state = known.unwrap_or_default();
        self.show_folder(folder, &state);
        if !stays {
            let known = state.file.as_deref().filter(|path| path.is_file());
            if let Some(path) = known {
                let mut places = self.folder.places.borrow_mut();
                places.insert(path.to_owned(), state.caret);
            }
            let first = known.map(Path::to_owned).or_else(|| first_text(folder));
            let first = first.map(gio::File::for_path);
            match first.filter(|file| !self.is_elsewhere(file)) {
                Some(file) => self.load(&file),
                None => self.start_empty(),
            }
        }
        self.remember_file(&gio::File::for_path(folder));
        self.show_title();
        self.remember_folder();
        self.view.grab_focus();
    }

    fn show_folder(&self, folder: &Path, state: &remembered::Folder) {
        let own = &self.folder;
        own.path.replace(Some(folder.to_owned()));
        own.remembered.take();
        own.places.take();
        own.last.take();
        own.files.root.set_visible(true);
        own.outline.head.set_visible(true);
        self.outline.title.set_label(&name(folder));
        self.outline
            .title
            .set_tooltip_text(Some(&folder.display().to_string()));
        own.tree.set_folder(Some(folder), state.open.clone());
        own.files.button.set_active(state.files);
        own.outline.button.set_active(state.outline);
        own.divide();
        self.outline.root.set_visible(state.panel);
        self.allow(&FOLDER_COMMANDS, true);
    }

    /// The window goes on with the document alone.
    pub(super) fn close_folder(&self) {
        self.remember_folder();
        let own = &self.folder;
        own.path.take();
        own.tree.set_folder(None, Vec::new());
        own.files.root.set_visible(false);
        own.outline.head.set_visible(false);
        own.outline.button.set_active(true);
        self.outline.title.set_label(&tr("outline-title"));
        self.outline.title.set_tooltip_text(None);
        self.allow(&FOLDER_COMMANDS, false);
        self.show_recent();
        self.show_outline();
        self.view.grab_focus();
    }

    /// A new document in place of this one.
    fn start_empty(&self) {
        self.close_files();
        self.disk.replace(OnDisk::new(&recovery_folder()));
        self.forget_book();
        self.replace_document(&new_document(&document_language()));
        self.look_at_file();
    }

    /// Writes how the folder is now, for the next time it is opened.
    pub(super) fn remember_folder(&self) {
        let Some(folder) = self.folder.path() else {
            return;
        };
        let file = self.active().filter(|path| path.starts_with(&folder));
        let state = remembered::Folder {
            caret: self.document.borrow().caret(),
            file,
            panel: self.outline.root.is_visible(),
            files: self.folder.files.button.is_active(),
            outline: self.folder.outline.button.is_active(),
            open: self.folder.tree.open_folders(),
        };
        if self.folder.remembered.borrow().as_ref() != Some(&state) {
            remembered::set_folder(&data_folder(), &folder, &state);
            self.folder.remembered.replace(Some(state));
        }
    }

    // ------------------------------------------------------------------ files

    /// Another document is about to take the place of this one.
    pub(super) fn leave_file(&self) {
        if self.folder.path().is_some()
            && let Some(path) = self.active()
        {
            let caret = self.document.borrow().caret();
            self.folder.places.borrow_mut().insert(path, caret);
        }
    }

    /// The caret goes back where it was in this file.
    pub(super) fn enter_file(&self) {
        let Some(path) = self.active().filter(|_| self.folder.path().is_some()) else {
            return;
        };
        let place = self.folder.places.borrow().get(&path).copied();
        if let Some(place) = place {
            self.navigate(|d| d.set_caret(place.min(d.text().len()), false));
        }
    }

    /// Marks in the tree the file being written and those not saved.
    pub(super) fn show_files(&self) {
        if self.folder.path().is_some() {
            let active = self.active();
            let mut last = self.folder.last.borrow_mut();
            if let Some(path) = active.clone().filter(|path| last.first() != Some(path)) {
                last.retain(|other| *other != path);
                last.insert(0, path);
            }
            drop(last);
            self.folder.tree.set_marks(Marks {
                active,
                main: self.main().filter(|_| self.is_book()),
                unsaved: self.unsaved().into_iter().flatten().collect(),
            });
        }
    }

    /// Asks for a file by a few letters. The one before this is the first: Enter goes back
    /// to it.
    pub(super) async fn go_to_file(&self) {
        let Some(folder) = self.folder.path() else {
            return;
        };
        let mut last = self.folder.last.borrow().clone();
        // The one that is shown already comes after the others that were open.
        if last.first() == self.active().as_ref() && !last.is_empty() {
            last.rotate_left(1);
        }
        match go_to_file::ask(&self.window, folder, last).await {
            Some(path) => self.open_from_folder(&path).await,
            None => {
                self.view.grab_focus();
            }
        }
    }

    async fn answer(&self, request: Request) {
        match request {
            Request::Open(path) => self.open_from_folder(&path).await,
            Request::Tell(why) => self.warn(&why),
            Request::Look => self.look_at_file(),
            Request::Leave => {
                self.view.grab_focus();
            }
            Request::CopyPath(path) => {
                self.window.clipboard().set_text(&path.to_string_lossy());
            }
            Request::Show(path) => {
                let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
                let shown = launcher.open_containing_folder_future(Some(&self.window));
                if let Err(error) = shown.await {
                    self.alert(&tr("folder-failed"), error.message());
                }
            }
            Request::Create { path, folder } => self.create(&path, folder).await,
            Request::Rename { from, to } => self.rename(&from, &to).await,
            Request::Trash(path) => self.throw_away(&path).await,
        }
    }

    /// Makes an empty file, and opens it, or a folder. What is there already stays.
    async fn create(&self, path: &Path, is_folder: bool) {
        let made = match is_folder {
            true => std::fs::create_dir(path),
            false => std::fs::File::create_new(path).map(|_| ()),
        };
        if let Err(error) = made {
            return self.alert(&tr("tree-create-failed"), &words(&error));
        }
        self.folder.tree.wait_for(path);
        if !is_folder && is_text(path) {
            self.open_from_folder(path).await;
        }
    }

    /// Whether files that are open, here or in another window, are inside of a folder.
    fn holds_open_files(&self, folder: &Path) -> bool {
        open_editors().iter().any(|editor| {
            let book = editor.read_project(|project| {
                let mut files = project.files().into_iter();
                files.any(|file| file.starts_with(folder))
            });
            book == Some(true) || editor.active().is_some_and(|path| path.starts_with(folder))
        })
    }

    /// Gives another name to a file, also where a book brings it in, or to a folder.
    async fn rename(&self, from: &Path, to: &Path) {
        let is_folder = from.is_dir();
        if is_folder && self.holds_open_files(from) {
            return self.warn(&tr_with("tree-folder-open", "name", &name(from)));
        }
        let editor = showing(&gio::File::for_path(from));
        let books = match is_text(from) {
            true => find_books(from, &from_disk),
            false => Vec::new(),
        };
        if let Some(editor) = editor.as_ref().filter(|e| e.part_inside(from).is_some()) {
            editor.rename_part(from, to).await;
        } else {
            let renamed = match (&editor, to.symlink_metadata()) {
                (Some(editor), _) => editor.move_main(from, to),
                (_, Ok(_)) => Err(tr_with("chapter-exists", "file", &name(to))),
                _ => std::fs::rename(from, to).map_err(|error| words(&error)),
            };
            if let Err(error) = renamed {
                return self.alert(&tr("tree-rename-failed"), &error);
            }
            for main in &books {
                if let Err(error) = rename_on_disk(main, from, to) {
                    self.alert(&tr("save-failed"), &error);
                }
            }
        }
        if to.symlink_metadata().is_err() {
            return self.folder.tree.read();
        }
        // Also the files inside of a folder: the caret goes back to its place in them, and
        // they stay among the last ones.
        let new = |path: PathBuf| match path.strip_prefix(from) {
            Ok(inside) if inside.as_os_str().is_empty() => to.to_owned(),
            Ok(inside) => to.join(inside),
            Err(_) => path,
        };
        let places = self.folder.places.take().into_iter();
        let places = places.map(|(path, caret)| (new(path), caret)).collect();
        self.folder.places.replace(places);
        let last = self.folder.last.take().into_iter().map(new).collect();
        self.folder.last.replace(last);
        self.folder.tree.moved(from, to);
        self.folder.tree.wait_for(to);
        self.tell_who_names(from, is_folder).await;
    }

    /// Says which texts still have the old name of a file: they are not changed.
    async fn tell_who_names(&self, old: &Path, is_folder: bool) {
        let Some(folder) = self.folder.path() else {
            return;
        };
        let (inside, old) = (folder.clone(), old.to_owned());
        let texts = gio::spawn_blocking(move || naming(&inside, &old, is_folder)).await;
        let texts: Vec<_> = texts
            .unwrap_or_default()
            .iter()
            .map(|path| path.strip_prefix(&folder).unwrap_or(path))
            .map(|path| path.display().to_string())
            .collect();
        if !texts.is_empty() {
            self.warn(&tr_with("tree-old-name", "files", &texts.join(", ")));
        }
    }

    /// Moves a file or a folder to the trash, after a question. Nothing is ever deleted.
    async fn throw_away(&self, path: &Path) {
        let is_folder = path.is_dir() && !path.is_symlink();
        if is_folder && self.holds_open_files(path) {
            return self.warn(&tr_with("tree-folder-open", "name", &name(path)));
        }
        let file = gio::File::for_path(path);
        let editor = showing(&file);
        if editor.as_ref().is_some_and(|e| e.window != self.window) {
            return self.warn(&tr_with("tree-elsewhere", "name", &name(path)));
        }
        let part = editor.as_ref().and_then(|_| self.part_inside(path));
        let shown = editor.is_some() && part.is_none();
        let body = match () {
            () if part.is_some() => "tree-trash-chapter",
            () if shown && self.is_changed(path) => "tree-trash-unsaved",
            () if is_folder => "tree-trash-folder",
            () => "tree-trash-body",
        };
        let title = tr_with("tree-trash-title", "name", &name(path));
        let dialog = adw::AlertDialog::new(Some(&title), Some(&tr(body)));
        dialog.add_responses(&[
            ("cancel", &tr("answer-cancel")),
            ("trash", &tr("answer-trash")),
        ]);
        dialog.set_response_appearance("trash", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("trash"));
        dialog.set_close_response("cancel");
        if dialog.choose_future(Some(&self.window)).await != "trash" {
            return;
        }
        // The changes in the other files of the book are not of this file.
        let others = self.unsaved().iter().any(|p| p.as_deref() != Some(path));
        if shown && others && !self.confirm_discard().await {
            return;
        }
        if let Err(error) = file.trash_future(glib::Priority::DEFAULT).await {
            // Without the path, that is long: the name was in the question.
            let path = format!("{}: ", path.display());
            let why = error.message().rsplit(&path).next();
            return self.alert(&tr("tree-trash-failed"), why.unwrap_or_default());
        }
        while let Some((index, part)) = self.part_inside(path) {
            if !self.take_part_away(index, &part) {
                break;
            }
        }
        if part.is_some() {
            // Not that the file is still in its folder.
            let said = tr_with("tree-trashed-chapter", "name", &name(path));
            self.book.said.replace(said);
        }
        if self.active().as_deref() != Some(path) {
            self.drop_file(path);
            self.look_at_file();
            self.update_state();
        }
        if shown {
            remembered::forget_file(&data_folder(), path);
            self.start_empty();
            self.show_recent();
        }
        self.folder.tree.read_after(path);
    }

    /// Opens a file of the folder: a text here, in its book if it has one; the others with
    /// their own program.
    async fn open_from_folder(&self, path: &Path) {
        let file = gio::File::for_path(path);
        if !is_text(path) {
            let launcher = gtk::FileLauncher::new(Some(&file));
            if let Err(error) = launcher.launch_future(Some(&self.window)).await
                && !error.matches(gtk::DialogError::Dismissed)
            {
                self.alert(&tr("open-failed"), error.message());
            }
            return;
        }
        if self.active().as_deref() != Some(path) && !self.is_elsewhere(&file) {
            if self.confirm_discard().await {
                self.load(&file);
            } else {
                // The one that stays is again the one that is marked.
                self.view.grab_focus();
                self.folder.tree.show_active();
            }
        }
        self.view.grab_focus();
    }
}
