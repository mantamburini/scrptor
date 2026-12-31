//! The files of the folder that is open, as a tree: folders open and close, and names are
//! written in their place.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::accessible::Property;
use gtk::{gdk, gio, glib, graphene};
use scrptor::folder::{self, is_name, name, whole_name};
use scrptor::images;

use crate::i18n::{tr, tr_with};
use crate::menus;
use crate::on_disk::words;

/// How far the files of a folder are from its own name.
const STEP: i32 = 14;

/// What is asked by who uses the tree.
#[derive(Debug, Clone)]
pub enum Request {
    Open(PathBuf),
    /// A new file or folder with this path.
    Create {
        path: PathBuf,
        folder: bool,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    Trash(PathBuf),
    /// Files came or went by themselves: the one being written may be one of them.
    Look,
    CopyPath(PathBuf),
    Show(PathBuf),
    /// Something could not be done.
    Tell(String),
    /// Nothing more to do here.
    Leave,
}

/// A row of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    path: PathBuf,
    folder: bool,
    level: i32,
    open: bool,
    /// Its name is being written: a new one, or another one for what is there.
    naming: bool,
}

/// The file or folder whose name is being written.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Naming {
    New { parent: PathBuf, folder: bool },
    Old(PathBuf),
}

/// What is known of the files outside of the tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    /// The file being written.
    pub active: Option<PathBuf>,
    /// The main file of the book it is in.
    pub main: Option<PathBuf>,
    /// The files with changes that are not on disk.
    pub unsaved: Vec<PathBuf>,
}

type Asked = Box<dyn Fn(Request)>;

pub struct FileTree {
    pub root: gtk::Box,
    list: gtk::ListView,
    model: gio::ListStore,
    selection: gtk::SingleSelection,
    menu: gtk::PopoverMenu,
    /// The menu was opened with the keys: it gives them back to the list.
    by_keys: Cell<bool>,
    folder: RefCell<Option<PathBuf>>,
    /// The folders whose files are shown.
    open: RefCell<BTreeSet<PathBuf>>,
    monitors: RefCell<HashMap<PathBuf, gio::FileMonitor>>,
    /// The tree will be read again in a moment.
    waiting: Cell<bool>,
    marks: RefCell<Marks>,
    /// The rows that are seen.
    seen: RefCell<HashMap<PathBuf, gtk::Box>>,
    naming: RefCell<Option<Naming>>,
    /// What to select once it is there: it was just made or it got another name.
    awaited: RefCell<Option<PathBuf>>,
    asked: RefCell<Option<Asked>>,
}

fn line_of(item: &glib::Object) -> Option<Line> {
    let item = item.downcast_ref::<glib::BoxedAnyObject>()?;
    Some(item.borrow::<Line>().clone())
}

fn icon_of(line: &Line) -> &'static str {
    match () {
        () if line.folder && line.open => "folder-open-symbolic",
        () if line.folder => "folder-symbolic",
        () if images::is_image(&line.path) => "image-x-generic-symbolic",
        () => "text-x-generic-symbolic",
    }
}

impl FileTree {
    pub fn new() -> Rc<Self> {
        let model = gio::ListStore::new::<glib::BoxedAnyObject>();
        let selection = gtk::SingleSelection::builder()
            .model(&model)
            .autoselect(false)
            .can_unselect(true)
            .build();
        let list = gtk::ListView::builder()
            .model(&selection)
            .css_classes(["navigation-sidebar", "tree"])
            .build();
        list.update_property(&[Property::Label(&tr("tree-title"))]);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&scroller);
        let menu = gtk::PopoverMenu::from_model(Some(&menus::tree(true)));
        menu.set_has_arrow(false);
        menu.set_halign(gtk::Align::Start);
        menu.set_parent(&root);
        let tree = Rc::new(Self {
            root,
            list,
            model,
            selection,
            menu,
            by_keys: Cell::new(false),
            folder: RefCell::default(),
            open: RefCell::default(),
            monitors: RefCell::default(),
            waiting: Cell::new(false),
            marks: RefCell::default(),
            seen: RefCell::default(),
            naming: RefCell::default(),
            awaited: RefCell::default(),
            asked: RefCell::default(),
        });
        tree.connect_rows();
        tree.connect_keys();
        tree.connect_menu(&scroller);
        tree
    }

    pub fn connect_asked(&self, asked: impl Fn(Request) + 'static) {
        self.asked.replace(Some(Box::new(asked)));
    }

    fn ask(&self, request: Request) {
        if let Some(asked) = &*self.asked.borrow() {
            asked(request);
        }
    }

    // ---------------------------------------------------------------- content

    /// Shows a folder, with these ones inside of it open; or nothing.
    pub fn set_folder(self: &Rc<Self>, folder: Option<&Path>, open: Vec<PathBuf>) {
        self.naming.take();
        self.folder.replace(folder.map(Path::to_owned));
        self.open.replace(open.into_iter().collect());
        self.read();
    }

    /// The folders that are open, for the next time.
    pub fn open_folders(&self) -> Vec<PathBuf> {
        self.open.borrow().iter().cloned().collect()
    }

    /// Reads again the folders that are shown.
    pub fn read(self: &Rc<Self>) {
        let mut lines = Vec::new();
        let mut watched = BTreeSet::new();
        if let Some(folder) = self.folder.borrow().clone() {
            self.add(&folder, 0, &mut lines, &mut watched);
        }
        self.watch(&watched);
        let old: Vec<Line> = self
            .model
            .iter::<glib::Object>()
            .flatten()
            .filter_map(|i| line_of(&i))
            .collect();
        if old == lines {
            return self.select_awaited();
        }
        // Only what is different: the rest keeps its place, the keyboard and the selection.
        let same = old.iter().zip(&lines).take_while(|(a, b)| a == b).count();
        let rest = old.len().min(lines.len()) - same;
        let ends = old.iter().rev().zip(lines.iter().rev());
        let same_end = ends.take(rest).take_while(|(a, b)| a == b).count();
        let selected = self.selected();
        let focused = self.has_keys();
        let new: Vec<_> = lines[same..lines.len() - same_end]
            .iter()
            .map(|line| glib::BoxedAnyObject::new(line.clone()))
            .collect();
        let gone = old.len() - same - same_end;
        self.model.splice(same as u32, gone as u32, &new);
        if let Some(selected) = selected.filter(|_| self.selected().is_none()) {
            self.select(&selected.path, focused);
        }
        self.select_awaited();
    }

    fn add(
        &self,
        folder: &Path,
        level: i32,
        lines: &mut Vec<Line>,
        watched: &mut BTreeSet<PathBuf>,
    ) {
        let entries = match folder::list(folder) {
            Ok(entries) => entries,
            Err(error) => {
                // Only when one asks to see what is inside.
                if self.open.borrow_mut().remove(folder) && folder.exists() {
                    let about = format!("{}: {}", name(folder), words(&error));
                    self.ask(Request::Tell(about));
                    if let Some(line) = lines.last_mut() {
                        line.open = false;
                    }
                }
                return;
            }
        };
        watched.insert(folder.to_owned());
        let naming = self.naming.borrow().clone();
        let new = match &naming {
            Some(Naming::New {
                parent,
                folder: kind,
            }) if parent == folder => Some(*kind),
            _ => None,
        };
        let new_line = |is_folder| Line {
            path: folder.join(""),
            folder: is_folder,
            level,
            open: false,
            naming: true,
        };
        if new == Some(true) {
            lines.push(new_line(true));
        }
        let first_file = entries.iter().position(|e| !e.folder);
        let first_file = first_file.unwrap_or(entries.len());
        for (index, entry) in entries.iter().enumerate() {
            if index == first_file && new == Some(false) {
                lines.push(new_line(false));
            }
            let open = entry.folder && self.open.borrow().contains(&entry.path);
            lines.push(Line {
                path: entry.path.clone(),
                folder: entry.folder,
                level,
                open,
                naming: naming == Some(Naming::Old(entry.path.clone())),
            });
            if open {
                self.add(&entry.path, level + 1, lines, watched);
            }
        }
        if first_file == entries.len() && new == Some(false) {
            lines.push(new_line(false));
        }
    }

    /// Follows what other programs do in the folders that are shown.
    fn watch(self: &Rc<Self>, folders: &BTreeSet<PathBuf>) {
        let mut monitors = self.monitors.borrow_mut();
        monitors.retain(|path, _| folders.contains(path));
        for path in folders {
            if monitors.contains_key(path) {
                continue;
            }
            let file = gio::File::for_path(path);
            let flags = gio::FileMonitorFlags::WATCH_MOVES;
            let Ok(monitor) = file.monitor_directory(flags, gio::Cancellable::NONE) else {
                continue;
            };
            let tree = Rc::downgrade(self);
            monitor.connect_changed(move |_, _, _, event| {
                use gio::FileMonitorEvent as Event;
                let content = [
                    Event::Changed,
                    Event::ChangesDoneHint,
                    Event::AttributeChanged,
                ];
                if !content.contains(&event)
                    && let Some(tree) = tree.upgrade()
                {
                    tree.read_soon();
                }
            });
            monitors.insert(path.clone(), monitor);
        }
    }

    /// Many changes at once are read once.
    fn read_soon(self: &Rc<Self>) {
        if self.waiting.replace(true) {
            return;
        }
        let tree = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(200), move || {
            if let Some(tree) = tree.upgrade() {
                tree.waiting.set(false);
                tree.read();
                tree.ask(Request::Look);
            }
        });
    }

    fn line(&self, index: u32) -> Option<Line> {
        self.model.item(index).and_then(|item| line_of(&item))
    }

    fn position(&self, path: &Path) -> Option<u32> {
        (0..self.model.n_items()).find(|i| self.line(*i).is_some_and(|l| l.path == path))
    }

    fn selected(&self) -> Option<Line> {
        self.selection
            .selected_item()
            .and_then(|item| line_of(&item))
    }

    fn select(&self, path: &Path, focus: bool) -> bool {
        let Some(index) = self.position(path) else {
            return false;
        };
        let mut flags = gtk::ListScrollFlags::SELECT;
        if focus {
            flags |= gtk::ListScrollFlags::FOCUS;
        }
        self.list.scroll_to(index, flags, None);
        true
    }

    fn select_awaited(&self) {
        let awaited = self.awaited.borrow().clone();
        if awaited.is_some_and(|path| self.select(&path, true)) {
            self.awaited.take();
        }
    }

    /// Goes to a file as soon as it is in the tree, with the keyboard.
    pub fn wait_for(self: &Rc<Self>, path: &Path) {
        self.awaited.replace(Some(path.to_owned()));
        self.read();
    }

    /// A folder got another name: what was open in it stays open.
    pub fn moved(&self, from: &Path, to: &Path) {
        let old = self.open.take().into_iter();
        let new = old.map(|path| match path.strip_prefix(from) {
            Ok(inside) if inside.as_os_str().is_empty() => to.to_owned(),
            Ok(inside) => to.join(inside),
            Err(_) => path,
        });
        self.open.replace(new.collect());
    }

    /// Reads again after a file went away: the one that takes its place is selected.
    pub fn read_after(self: &Rc<Self>, gone: &Path) {
        let index = self.position(gone);
        self.read();
        let last = self.model.n_items().saturating_sub(1);
        if let Some(line) = index.and_then(|index| self.line(index.min(last))) {
            self.select(&line.path, true);
        }
    }

    /// Opens a folder, or closes it.
    fn turn(self: &Rc<Self>, path: &Path) {
        {
            let mut open = self.open.borrow_mut();
            if !open.remove(path) {
                open.insert(path.to_owned());
            }
        }
        self.read();
        self.select(path, self.has_keys());
    }

    // ------------------------------------------------------------------ marks

    /// Marks the files that something is known of; another one being written comes in sight,
    /// also from a folder that was closed.
    pub fn set_marks(self: &Rc<Self>, marks: Marks) {
        if *self.marks.borrow() == marks {
            return;
        }
        let old = self.marks.replace(marks.clone());
        for (path, row) in &*self.seen.borrow() {
            self.mark(row, path);
        }
        if old.active != marks.active {
            self.show_active();
        }
    }

    /// Brings in sight the file being written.
    pub fn show_active(self: &Rc<Self>) {
        let (Some(path), Some(folder)) = (
            self.marks.borrow().active.clone(),
            self.folder.borrow().clone(),
        ) else {
            return;
        };
        let above = path.ancestors().skip(1).take_while(|p| *p != folder);
        let above: Vec<_> = above.map(Path::to_owned).collect();
        if !path.starts_with(&folder) || self.has_keys() {
            return;
        }
        if above.iter().any(|p| !self.open.borrow().contains(p)) {
            self.open.borrow_mut().extend(above);
            self.read();
        }
        if !self.select(&path, false) {
            self.selection.set_selected(gtk::INVALID_LIST_POSITION);
        }
    }

    fn mark(&self, row: &gtk::Box, path: &Path) {
        let marks = self.marks.borrow();
        let unsaved = marks.unsaved.iter().any(|p| p == path);
        let set = |class: &str, on: bool| match on {
            true => row.add_css_class(class),
            false => row.remove_css_class(class),
        };
        set("active-file", marks.active.as_deref() == Some(path));
        let main = marks.main.as_deref() == Some(path);
        set("main-file", main);
        let children = std::iter::successors(row.first_child(), |c| c.next_sibling());
        for child in children {
            if child.has_css_class("unsaved") {
                child.set_visible(unsaved);
            } else if child.has_css_class("of-book") {
                child.set_visible(main);
            }
        }
    }

    // ------------------------------------------------------------------- rows

    fn connect_rows(self: &Rc<Self>) {
        let factory = gtk::SignalListItemFactory::new();
        let tree = Rc::downgrade(self);
        factory.connect_setup(move |_, item| {
            let (Some(tree), Some(item)) = (tree.upgrade(), item.downcast_ref()) else {
                return;
            };
            tree.set_up_row(item);
        });
        let tree = Rc::downgrade(self);
        factory.connect_bind(move |_, item| {
            let Some((tree, item)) = tree.upgrade().zip(item.downcast_ref::<gtk::ListItem>())
            else {
                return;
            };
            let line = item.item().and_then(|item| line_of(&item));
            let row = item.child().and_downcast::<gtk::Box>();
            if let Some((line, row)) = line.zip(row) {
                item.set_accessible_label(&tree.spoken(&line));
                tree.fill(&row, &line);
            }
        });
        let tree = Rc::downgrade(self);
        factory.connect_unbind(move |_, item| {
            if let Some(tree) = tree.upgrade()
                && let Some(item) = item.downcast_ref::<gtk::ListItem>()
                && let Some(line) = item.item().and_then(|item| line_of(&item))
            {
                let mut seen = tree.seen.borrow_mut();
                let own = item.child().and_downcast::<gtk::Box>();
                if seen.get(&line.path) == own.as_ref() {
                    seen.remove(&line.path);
                }
            }
        });
        self.list.set_factory(Some(&factory));
    }

    /// What a screen reader says of a row.
    fn spoken(&self, line: &Line) -> String {
        let name = name(&line.path);
        match (line.folder, line.open) {
            (true, true) => tr_with("tree-open-folder", "name", &name),
            (true, false) => tr_with("tree-closed-folder", "name", &name),
            _ => name,
        }
    }

    fn set_up_row(self: &Rc<Self>, item: &gtk::ListItem) {
        let row = gtk::Box::builder().spacing(6).build();
        item.set_child(Some(&row));
        let line = {
            let item = item.downgrade();
            move || {
                let item = item.upgrade()?.item()?;
                line_of(&item).filter(|line| !line.naming)
            }
        };
        let click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_PRIMARY)
            .build();
        let (tree, own) = (Rc::downgrade(self), line.clone());
        click.connect_released(move |_, clicks, _, _| {
            let Some((tree, line)) = tree.upgrade().zip(own()).filter(|_| clicks == 1) else {
                return;
            };
            tree.select(&line.path, false);
            tree.choose(&line);
        });
        row.add_controller(click);
        // An image can be carried to the page.
        let drag = gtk::DragSource::new();
        drag.set_actions(gdk::DragAction::COPY);
        drag.connect_prepare(move |_, _, _| {
            let line = line().filter(|line| images::is_image(&line.path))?;
            let files = gdk::FileList::from_array(&[gio::File::for_path(&line.path)]);
            Some(gdk::ContentProvider::for_value(&files.to_value()))
        });
        row.add_controller(drag);
    }

    /// Opens a file; opens or closes a folder.
    fn choose(self: &Rc<Self>, line: &Line) {
        match line.folder {
            true => self.turn(&line.path),
            false => self.ask(Request::Open(line.path.clone())),
        }
    }

    fn fill(self: &Rc<Self>, row: &gtk::Box, line: &Line) {
        while let Some(child) = row.first_child() {
            row.remove(&child);
        }
        let space = gtk::Box::builder().width_request(STEP * line.level).build();
        row.append(&space);
        let arrow = gtk::Image::from_icon_name(match line.open {
            true => "pan-down-symbolic",
            false => "pan-end-symbolic",
        });
        arrow.set_opacity(if line.folder { 1.0 } else { 0.0 });
        row.append(&arrow);
        row.append(&gtk::Image::from_icon_name(icon_of(line)));
        if line.naming {
            row.append(&self.entry(line));
            return;
        }
        let label = gtk::Label::builder()
            .label(name(&line.path))
            .tooltip_text(line.path.display().to_string())
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .xalign(0.0)
            .hexpand(true)
            .build();
        row.append(&label);
        for (icon, tip, class) in [
            ("starred-symbolic", "tree-main", "of-book"),
            ("media-record-symbolic", "tree-unsaved", "unsaved"),
        ] {
            let sign = gtk::Image::from_icon_name(icon);
            sign.set_tooltip_text(Some(&tr(tip)));
            sign.set_pixel_size(12);
            sign.add_css_class(class);
            row.append(&sign);
        }
        self.mark(row, &line.path);
        self.seen
            .borrow_mut()
            .insert(line.path.clone(), row.clone());
    }

    // ------------------------------------------------------------------ names

    /// The field where a name is written, in place of it.
    fn entry(self: &Rc<Self>, line: &Line) -> gtk::Entry {
        let old = match &*self.naming.borrow() {
            Some(Naming::Old(path)) => name(path),
            _ => String::new(),
        };
        let entry = gtk::Entry::builder().text(&old).hexpand(true).build();
        entry.update_property(&[Property::Label(&tr("tree-name"))]);
        let tree = Rc::downgrade(self);
        entry.connect_changed(move |entry| {
            if let Some(tree) = tree.upgrade() {
                let wrong = tree.named(&entry.text()).is_err();
                match wrong && !entry.text().is_empty() {
                    true => entry.add_css_class("error"),
                    false => entry.remove_css_class("error"),
                }
            }
        });
        let tree = Rc::downgrade(self);
        entry.connect_activate(move |entry| {
            if let Some(tree) = tree.upgrade() {
                tree.give_name(&entry.text(), true);
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let tree = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| match tree.upgrade() {
            Some(tree) if key == gdk::Key::Escape => {
                tree.stop_naming(true);
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        entry.add_controller(keys);
        // A click elsewhere takes the name as it is, if it can be.
        let focus = gtk::EventControllerFocus::new();
        let (tree, field) = (Rc::downgrade(self), entry.downgrade());
        focus.connect_leave(move |_| {
            let (tree, field) = (tree.clone(), field.clone());
            // Also when the window is left: then nothing is decided.
            glib::idle_add_local_once(move || {
                let Some((tree, field)) = tree.upgrade().zip(field.upgrade()) else {
                    return;
                };
                let window = field.root().and_downcast::<gtk::Window>();
                let elsewhere = window.is_some_and(|window| {
                    let now = GtkWindowExt::focus(&window);
                    window.is_active() && now.is_none_or(|now| !now.is_ancestor(&field))
                });
                if elsewhere {
                    tree.give_name(&field.text(), false);
                }
            });
        });
        entry.add_controller(focus);
        let stem = match line.folder {
            true => old.chars().count(),
            false => old
                .rfind('.')
                .map_or(old.len(), |i| old[..i].chars().count()),
        };
        entry.connect_map(move |entry| {
            let entry = entry.clone();
            glib::idle_add_local_once(move || {
                entry.grab_focus();
                entry.select_region(0, stem as i32);
            });
        });
        entry
    }

    /// The path with the name that was written, or why it cannot be.
    fn named(&self, typed: &str) -> Result<PathBuf, String> {
        let naming = self.naming.borrow();
        let (parent, old, is_folder) = match &*naming {
            Some(Naming::New { parent, folder }) => (parent.as_path(), None, *folder),
            Some(Naming::Old(path)) => {
                let parent = path.parent().unwrap_or(path);
                (parent, Some(path), path.is_dir())
            }
            None => return Err(String::new()),
        };
        let extension = match old {
            _ if is_folder => String::new(),
            None => "typ".to_owned(),
            Some(old) => {
                let extension = old.extension().unwrap_or_default();
                extension.to_string_lossy().into_owned()
            }
        };
        let typed = whole_name(typed, &extension);
        if !is_name(&typed) {
            return Err(tr("tree-name-wrong"));
        }
        let path = parent.join(&typed);
        if old != Some(&path) && path.symlink_metadata().is_ok() {
            return Err(tr_with("chapter-exists", "file", &typed));
        }
        Ok(path)
    }

    /// Takes the name that was written. If it cannot be, one goes on writing it, or it is
    /// left as it was.
    fn give_name(self: &Rc<Self>, typed: &str, insist: bool) {
        let to = match self.named(typed) {
            Ok(to) => to,
            Err(why) => {
                if insist && !typed.trim().is_empty() {
                    return self.ask(Request::Tell(why));
                }
                return self.stop_naming(insist);
            }
        };
        let naming = self.naming.borrow().clone();
        self.stop_naming(insist);
        match naming {
            Some(Naming::New { folder, .. }) => {
                self.ask(Request::Create { path: to, folder });
            }
            Some(Naming::Old(from)) if from != to => self.ask(Request::Rename { from, to }),
            _ => {}
        }
    }

    fn stop_naming(self: &Rc<Self>, back: bool) {
        let naming = self.naming.take();
        // The field goes away: the list keeps the keyboard.
        if back {
            self.list.grab_focus();
        }
        self.read();
        if let Some(Naming::Old(path)) = naming {
            self.select(&path, back);
        }
    }

    fn start_naming(self: &Rc<Self>, naming: Naming) {
        if let Naming::New { parent, .. } = &naming
            && Some(parent) != self.folder.borrow().as_ref()
        {
            self.open.borrow_mut().insert(parent.clone());
        }
        self.naming.replace(Some(naming));
        self.read();
        let index = (0..self.model.n_items()).find(|i| self.line(*i).is_some_and(|l| l.naming));
        if let Some(index) = index {
            self.list.scroll_to(index, gtk::ListScrollFlags::NONE, None);
        }
    }

    /// Starts a new file or folder, in the folder that is selected or beside the file.
    pub fn start_new(self: &Rc<Self>, is_folder: bool) {
        let Some(folder) = self.folder.borrow().clone() else {
            return;
        };
        let parent = match self.selected() {
            Some(line) if line.folder => line.path,
            Some(line) => line.path.parent().map_or(folder, Path::to_owned),
            None => folder,
        };
        self.start_naming(Naming::New {
            parent,
            folder: is_folder,
        });
    }

    // --------------------------------------------------------------- keyboard

    /// Whether the keyboard is in the tree.
    pub fn has_keys(&self) -> bool {
        self.list.is_mapped() && self.list.focus_child().is_some()
    }

    /// Gives the keyboard to the tree; false if it is not seen or empty.
    pub fn focus(&self) -> bool {
        if !self.list.is_mapped() || self.model.n_items() == 0 {
            return false;
        }
        let index = match self.selection.selected() {
            gtk::INVALID_LIST_POSITION => 0,
            index => index,
        };
        let flags = gtk::ListScrollFlags::FOCUS | gtk::ListScrollFlags::SELECT;
        self.list.scroll_to(index, flags, None);
        self.list.grab_focus()
    }

    fn connect_keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let tree = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, held| match tree.upgrade() {
            Some(tree) if tree.naming.borrow().is_none() => tree.key(key, held),
            _ => glib::Propagation::Proceed,
        });
        self.list.add_controller(keys);
    }

    fn key(self: &Rc<Self>, key: gdk::Key, held: gdk::ModifierType) -> glib::Propagation {
        let held = held & gtk::accelerator_get_default_mod_mask();
        let line = self.selected();
        let shift = held == gdk::ModifierType::SHIFT_MASK;
        if key == gdk::Key::Menu || (key == gdk::Key::F10 && shift) {
            let row = line.and_then(|line| self.seen.borrow().get(&line.path).cloned());
            let place = row.and_then(|row| {
                let middle = graphene::Point::new(40.0, row.height() as f32 / 2.0);
                row.compute_point(&self.root, &middle)
            });
            let place = place.map_or((40.0, 20.0), |p| (p.x(), p.y()));
            self.open_menu(place, true);
            return glib::Propagation::Stop;
        }
        let Some(line) = line.filter(|_| held.is_empty()) else {
            return glib::Propagation::Proceed;
        };
        match key {
            gdk::Key::Return | gdk::Key::KP_Enter => self.choose(&line),
            gdk::Key::F2 => self.start_naming(Naming::Old(line.path)),
            gdk::Key::Delete | gdk::Key::KP_Delete => self.ask(Request::Trash(line.path)),
            gdk::Key::Right if line.folder && !line.open => self.turn(&line.path),
            gdk::Key::Right if line.folder => {
                let next = self.selection.selected() + 1;
                if let Some(inside) = self.line(next).filter(|l| l.level > line.level) {
                    self.select(&inside.path, true);
                }
            }
            gdk::Key::Left if line.folder && line.open => self.turn(&line.path),
            gdk::Key::Left => {
                if let Some(above) = line.path.parent() {
                    self.select(above, true);
                }
            }
            gdk::Key::Escape => self.ask(Request::Leave),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    // ------------------------------------------------------------------- menu

    fn connect_menu(self: &Rc<Self>, scroller: &gtk::ScrolledWindow) {
        let commands = gio::SimpleActionGroup::new();
        for name in [
            "new-file",
            "new-folder",
            "rename",
            "trash",
            "copy-path",
            "show",
        ] {
            let action = gio::SimpleAction::new(name, None);
            let tree = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(tree) = tree.upgrade() {
                    tree.command(name);
                }
            });
            commands.add_action(&action);
        }
        self.root.insert_action_group("tree", Some(&commands));
        let click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .build();
        let (tree, area) = (Rc::downgrade(self), scroller.downgrade());
        click.connect_pressed(move |_, _, x, y| {
            let Some((tree, area)) = tree.upgrade().zip(area.upgrade()) else {
                return;
            };
            let point = graphene::Point::new(x as f32, y as f32);
            let under = tree.seen.borrow().iter().find_map(|(path, row)| {
                let bounds = row.parent()?.compute_bounds(&area)?;
                bounds.contains_point(&point).then(|| path.clone())
            });
            match under {
                Some(path) => {
                    tree.select(&path, false);
                }
                // In the empty space the commands are about the folder itself.
                None => tree.selection.set_selected(gtk::INVALID_LIST_POSITION),
            }
            let place = area.compute_point(&tree.root, &point);
            let place = place.map_or((x as f32, y as f32), |p| (p.x(), p.y()));
            tree.open_menu(place, false);
        });
        scroller.add_controller(click);
        let tree = Rc::downgrade(self);
        self.menu.connect_closed(move |_| {
            let tree = tree.clone();
            // The command comes after the menu is closed.
            glib::idle_add_local_once(move || {
                if let Some(tree) = tree.upgrade()
                    && tree.by_keys.take()
                    && tree.naming.borrow().is_none()
                {
                    tree.focus();
                }
            });
        });
    }

    fn open_menu(&self, (x, y): (f32, f32), by_keys: bool) {
        self.by_keys.set(by_keys);
        let on_row = self.selected().is_some();
        self.menu.set_menu_model(Some(&menus::tree(on_row)));
        self.menu
            .set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        self.menu.popup();
    }

    fn command(self: &Rc<Self>, name: &str) {
        let path = self.selected().map(|line| line.path);
        let path = path.or_else(|| self.folder.borrow().clone());
        let Some(path) = path else { return };
        match name {
            "new-file" => self.start_new(false),
            "new-folder" => self.start_new(true),
            "rename" => self.start_naming(Naming::Old(path)),
            "trash" => self.ask(Request::Trash(path)),
            "copy-path" => self.ask(Request::CopyPath(path)),
            _ => self.ask(Request::Show(path)),
        }
    }
}
