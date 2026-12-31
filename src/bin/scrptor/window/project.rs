//! The files of a project in one window. The file being written is the document of the
//! editor; the others that were opened wait here, each with its undo and its caret.

use std::hash::{DefaultHasher, Hash, Hasher};

use scrptor::engine::{Layout, Reached};
use scrptor::project::{Project, find_books, from_disk};
use scrptor::search::Query;

use super::*;
use crate::picker::pick;

/// A file of the project that is open but not being written.
struct Waiting {
    document: Document,
    disk: OnDisk,
}

/// Changes made one after the other in a file, before those in another.
#[derive(Debug, Clone)]
struct Run {
    file: PathBuf,
    /// Its text before the first of them.
    start: u64,
    /// Made by one command, with those of other files.
    group: Option<u32>,
    /// The file that got another name with them: the old name and the new one.
    moved: Option<(PathBuf, PathBuf)>,
}

/// In which file things were done, as each one only knows its own.
#[derive(Debug, Default)]
struct History {
    done: Vec<Run>,
    undone: Vec<Run>,
    group: Option<u32>,
    groups: u32,
}

impl History {
    fn changed(&mut self, file: PathBuf, start: u64) {
        self.undone.clear();
        self.add(file, start, self.group);
    }

    fn add(&mut self, file: PathBuf, start: u64, group: Option<u32>) {
        let last = self.done.last();
        if last.is_none_or(|run| run.file != file || run.group != group) {
            self.done.push(Run {
                file,
                start,
                group,
                moved: None,
            });
        }
    }
}

/// What a window knows of the project it shows.
#[derive(Default)]
pub(super) struct Book {
    /// The file that is laid out; none for a text without a file.
    main: RefCell<Option<PathBuf>>,
    waiting: RefCell<Vec<Waiting>>,
    /// As it was when it was last read; see [`Editor::read_project`].
    project: RefCell<Option<Project>>,
    /// The files that the one opened is part of.
    mains: RefCell<Vec<PathBuf>>,
    history: RefCell<History>,
    /// The text of the active file, when it was last looked at.
    text: Cell<u64>,
    /// The file that the banner is about.
    told: RefCell<Option<PathBuf>>,
    /// What a command did, to be read once its pages are there.
    pub(super) said: RefCell<String>,
    /// The file where the search began.
    pub(super) search_file: RefCell<Option<PathBuf>>,
}

fn sign(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl Editor {
    /// The file being written.
    pub(super) fn active(&self) -> Option<PathBuf> {
        self.disk.borrow().path()
    }

    pub(super) fn main(&self) -> Option<PathBuf> {
        self.book.main.borrow().clone()
    }

    /// The active file, if it is not the main one: what the engine wants to know.
    pub(super) fn part(&self) -> Option<PathBuf> {
        self.active().filter(|_| self.active() != self.main())
    }

    /// Whether the project has other files.
    pub(super) fn is_book(&self) -> bool {
        let project = self.book.project.borrow();
        project.as_ref().is_some_and(|p| p.files().len() > 1)
    }

    /// The language of the text: in a project, that of the main file.
    pub(super) fn language(&self, document: &Document) -> String {
        let main = self.main().filter(|_| self.part().is_some());
        let settings = match main.and_then(|main| self.text_of(&main)) {
            Some(text) => Document::new(&text).settings(),
            None => document.settings(),
        };
        settings.language.unwrap_or_default()
    }

    /// The name of a file from the folder of the main one.
    pub(super) fn short(&self, path: &Path) -> String {
        let main = self.main();
        let folder = main.as_deref().and_then(Path::parent);
        let inside = folder.and_then(|folder| path.strip_prefix(folder).ok());
        inside.unwrap_or(path).display().to_string()
    }

    /// Takes the text of an open file, or that on disk.
    fn text_of(&self, path: &Path) -> Option<String> {
        if self.active().as_deref() == Some(path) {
            return Some(self.document.borrow().text().to_owned());
        }
        let waiting = self.book.waiting.borrow();
        let open = waiting
            .iter()
            .find(|w| w.disk.path().as_deref() == Some(path));
        match open {
            Some(open) => Some(open.document.text().to_owned()),
            None => from_disk(path),
        }
    }

    /// Reads the project again, with the texts as they are here, and hands it over.
    pub(super) fn read_project<T>(&self, take: impl FnOnce(&Project) -> T) -> Option<T> {
        let main = self.main()?;
        let read = |path: &Path| self.text_of(path);
        let mut project = self.book.project.borrow_mut();
        match &mut *project {
            Some(project) if project.main() == main => project.read_again(&read),
            _ => *project = Some(Project::read(&main, &read)),
        }
        project.as_ref().map(take)
    }

    /// Gives a document and its file to `act`, whether it is the active one or not.
    fn with<T>(
        &self,
        path: Option<&Path>,
        act: impl FnOnce(&mut Document, &mut OnDisk) -> T,
    ) -> Option<T> {
        if self.active().as_deref() == path {
            let mut document = self.document.borrow_mut();
            return Some(act(&mut document, &mut self.disk.borrow_mut()));
        }
        let mut waiting = self.book.waiting.borrow_mut();
        let mut all = waiting.iter_mut();
        let one = all.find(|w| w.disk.path().as_deref() == path)?;
        Some(act(&mut one.document, &mut one.disk))
    }

    /// The files that are open, the active one first.
    fn open_files(&self) -> Vec<Option<PathBuf>> {
        let waiting = self.book.waiting.borrow();
        let others = waiting.iter().map(|w| w.disk.path());
        std::iter::once(self.active()).chain(others).collect()
    }

    /// Opens a file of the project, without going there; false, with a message, if it
    /// cannot be read or if another window has it.
    fn bring(&self, path: &Path) -> bool {
        if self.open_files().iter().any(|p| p.as_deref() == Some(path)) {
            return true;
        }
        let file = gio::File::for_path(path);
        let other = open_editors().into_iter().find(|editor| {
            editor.window != self.window && editor.open_files().contains(&Some(path.to_owned()))
        });
        if let Some(editor) = other {
            editor.window.present();
            return false;
        }
        let mut disk = OnDisk::new(&recovery_folder());
        match disk.open(&file) {
            Ok(text) => {
                let document = Document::new(&text);
                self.book
                    .waiting
                    .borrow_mut()
                    .push(Waiting { document, disk });
                true
            }
            Err(error) => {
                self.warn(&format!("{}: {error}", self.short(path)));
                false
            }
        }
    }

    /// Goes on writing in another file of the project. The pages stay as they are.
    pub(super) fn activate(&self, path: &Path) -> bool {
        if self.active().as_deref() == Some(path) {
            return true;
        }
        self.apply_code();
        if self.code.is_refused() {
            self.warn(&tr("status-code-first"));
            return false;
        }
        let layout = self.view.layout();
        let map = layout.as_ref().and_then(|layout| layout.for_file(path));
        if layout.is_some() && map.is_none() {
            // Not in the pages as they are: it may be there in those to come.
            let there = self.read_project(|p| p.files().contains(&path));
            if there != Some(true) {
                self.warn(&tr_with("status-not-in-book", "file", &self.short(path)));
                return false;
            }
        }
        if !self.bring(path) {
            return false;
        }
        {
            let mut waiting = self.book.waiting.borrow_mut();
            let place = waiting
                .iter()
                .position(|w| w.disk.path().as_deref() == Some(path));
            let Some(place) = place else { return false };
            let mut document = self.document.borrow_mut();
            // What is typed after coming back is another step.
            let group = document.start_group();
            document.end_group(group);
            std::mem::swap(&mut *document, &mut waiting[place].document);
            std::mem::swap(&mut *self.disk.borrow_mut(), &mut waiting[place].disk);
            self.book.text.set(sign(document.text()));
            self.code_length.set(document.text().len());
            if self.code.is_open() {
                let text = document.text();
                self.code.load(text, 0..text.len(), document.caret());
            }
        }
        self.clicked_code.take();
        self.misspelled.take();
        self.view.set_misspelled(Vec::new());
        self.view.set_caret(None, Vec::new());
        self.column.set(None);
        let wanted = self.document.borrow().layout_text();
        let plain = wanted.1.is_empty() && self.requested.borrow().1.is_empty();
        let same = map.as_ref().and_then(|map| map.text_of(path)).as_ref() == Some(&wanted.0);
        if let Some(map) = map {
            self.view.set_layout(Some(Arc::new(map)));
        }
        if plain && same && self.is_current() {
            self.requested.replace(wanted);
            self.update_state();
            self.check_spelling();
        } else {
            self.refresh();
        }
        true
    }

    /// Puts the caret in a file of the project, near `spot` if the place is there twice.
    pub(super) fn go_to(&self, file: &Path, offset: usize, spot: Option<Spot>) {
        if self.activate(file) {
            if spot.is_some() {
                self.view.set_caret(spot, Vec::new());
            }
            self.navigate(|d| d.set_caret(offset, false));
        }
    }

    /// The pages just laid out, with the map of the file that is active now.
    pub(super) fn seen_from_here(&self, layout: Arc<Layout>) -> Arc<Layout> {
        let Some(path) = self.active().filter(|_| layout.files().len() > 1) else {
            return layout;
        };
        if path == layout.active() {
            return layout;
        }
        match layout.for_file(&path) {
            Some(map) => Arc::new(map),
            None => layout,
        }
    }

    /// Goes to the main file if the active one is not in the project any more.
    pub(super) fn leave_what_is_gone(&self) {
        let Some(layout) = self.view.layout() else {
            return;
        };
        if self.part().is_some_and(|part| part != layout.active())
            && let Some(main) = self.main()
        {
            self.activate(&main);
        }
    }

    /// As many lines up or down as are `enough`, through the files if it does not have to
    /// `stay` in this one.
    pub(super) fn travel(
        layout: &Arc<Layout>,
        text: &str,
        (from, x): (Spot, f32),
        (down, stay): (bool, bool),
        enough: impl Fn(&Spot) -> bool,
    ) -> Option<Reached> {
        let mut reached = layout.steps(text, from, x, down, &enough);
        if stay {
            return reached.filter(|r| matches!(r, Reached::Here(..)));
        }
        while let Some(Reached::Elsewhere(file, _, spot)) = &reached
            && !enough(spot)
            && let Some(layout) = layout.for_file(file)
            && let Some(text) = layout.text_of(file)
        {
            match layout.steps(&text, *spot, x, down, &enough) {
                Some(Reached::Here(offset, at)) => {
                    return Some(Reached::Elsewhere(file.clone(), offset, at));
                }
                Some(next) => reached = Some(next),
                None => break,
            }
        }
        reached
    }

    /// Moves by letters, words or paragraphs, and to the next file from the end of one.
    pub(super) fn go_beside(
        &self,
        forward: bool,
        extend: bool,
        movement: fn(&mut Document, bool, bool),
    ) {
        let before = self.document.borrow().caret();
        let from = self.view.caret();
        self.navigate(|d| movement(d, forward, extend));
        let (Some(layout), Some(from)) = (self.view.layout(), from) else {
            return;
        };
        if extend || !self.is_current() || !self.is_book() {
            return;
        }
        let beside = {
            let doc = self.document.borrow();
            let (first, last) = (before.min(doc.caret()), before.max(doc.caret()));
            let over = doc.text().get(first..last).unwrap_or_default();
            if first != last && !over.contains("include") {
                return;
            }
            // Far off the page: the start of the next line, or the end of the one before.
            let x = if forward { -1.0e5 } else { 1.0e5 };
            layout.step(doc.text(), from, x, forward)
        };
        if let Some(Reached::Elsewhere(file, offset, spot)) = beside {
            self.go_to(&file, offset, Some(spot));
        }
    }

    /// Goes to the start or to the end of what is written, in whatever file.
    pub(super) fn go_to_edge(&self, end: bool, extend: bool) {
        let layout = self.view.layout().filter(|_| !extend && self.is_book());
        let edge = layout.and_then(|layout| {
            let (file, offset, spot) = layout.edge(end)?;
            let text = layout.text_of(&file);
            Some((file, offset, spot, text))
        });
        match edge {
            Some((file, offset, spot, _)) if self.is_current() => {
                self.go_to(&file, offset, Some(spot));
            }
            // The pages are of before the last words typed: they still tell which file it
            // is, and the place if that one is the same.
            Some((file, offset, _, text)) if self.activate(&file) => self.navigate(|d| {
                if text.as_deref() == Some(d.text()) {
                    d.set_caret(offset, false);
                } else {
                    d.move_to_edge(end, false);
                }
            }),
            _ => self.navigate(|d| d.move_to_edge(end, extend)),
        }
    }

    // ------------------------------------------------------------- history

    /// Takes note of a change of the active file, for Undo to follow the order in which
    /// things were done.
    pub(super) fn note_change(&self) {
        let now = sign(self.document.borrow().text());
        let before = self.book.text.replace(now);
        if now != before {
            let file = self.active().unwrap_or_default();
            self.book.history.borrow_mut().changed(file, before);
        }
    }

    /// Changes a file of the project, also if it is not the active one.
    pub(super) fn change<T>(
        &self,
        path: &Path,
        change: impl FnOnce(&mut Document) -> T,
    ) -> Option<T> {
        if self.active().as_deref() == Some(path) {
            let done = change(&mut self.document.borrow_mut());
            self.refresh();
            return Some(done);
        }
        if !self.bring(path) {
            return None;
        }
        let (done, before, text) = self.with(Some(path), |document, _| {
            let before = sign(document.text());
            (change(document), before, document.text().to_owned())
        })?;
        if sign(&text) != before {
            let mut history = self.book.history.borrow_mut();
            history.changed(path.to_owned(), before);
            drop(history);
            let (path, text) = (path.to_owned(), Some(text));
            self.jobs.send(Job::File { path, text });
            self.refresh();
        }
        Some(done)
    }

    /// Makes the changes of more files one thing to undo.
    pub(super) fn together(&self, act: impl FnOnce()) {
        {
            let mut history = self.book.history.borrow_mut();
            history.groups += 1;
            history.group = Some(history.groups);
        }
        act();
        self.book.history.borrow_mut().group = None;
    }

    /// Remembers that the last change came with another name of a file.
    pub(super) fn note_move(&self, old: &Path, new: &Path) {
        let mut history = self.book.history.borrow_mut();
        let group = history.done.last().and_then(|run| run.group);
        // The first of them: it is undone last.
        let first = history.done.iter().position(|run| run.group == group);
        if let Some(index) = first.filter(|_| group.is_some()) {
            history.done[index].moved = Some((old.to_owned(), new.to_owned()));
        }
    }

    /// Gives another name to a file on disk, open or not. Never over another one.
    pub(super) fn move_file(&self, from: &Path, to: &Path) -> Result<(), String> {
        if to.symlink_metadata().is_ok() {
            return Err(tr_with("chapter-exists", "file", &self.short(to)));
        }
        std::fs::rename(from, to).map_err(|error| words(&error))?;
        let file = gio::File::for_path(to);
        let text = self.with(Some(from), |document, disk| {
            disk.moved(&file);
            document.text().to_owned()
        });
        let mut history = self.book.history.borrow_mut();
        let History { done, undone, .. } = &mut *history;
        for run in done.iter_mut().chain(undone) {
            if run.file == from {
                run.file = to.to_owned();
            }
        }
        drop(history);
        self.jobs.send(Job::File {
            path: from.to_owned(),
            text: None,
        });
        if let Some(text) = text {
            self.jobs.send(Job::File {
                path: to.to_owned(),
                text: Some(text),
            });
        }
        Ok(())
    }

    /// The same for a file that no other one brings in: it may be the main one here.
    pub(super) fn move_main(&self, from: &Path, to: &Path) -> Result<(), String> {
        self.move_file(from, to)?;
        if self.main().as_deref() == Some(from) {
            self.book.main.replace(Some(to.to_owned()));
            self.jobs.send(Job::Open {
                main: self.main(),
                active: self.part(),
            });
            self.send_waiting();
            self.read_project(|_| ());
            self.refresh();
        }
        remembered::forget_file(&data_folder(), from);
        self.remember_file(&gio::File::for_path(to));
        self.update_state();
        Ok(())
    }

    /// A file that is not there any more is not one of those to save or to go back to.
    pub(super) fn drop_file(&self, path: &Path) {
        let gone = |file: Option<PathBuf>| file.as_deref() == Some(path);
        let mut waiting = self.book.waiting.borrow_mut();
        for one in waiting.iter_mut().filter(|w| gone(w.disk.path())) {
            one.disk.close();
        }
        waiting.retain(|w| !gone(w.disk.path()));
        drop(waiting);
        let mut history = self.book.history.borrow_mut();
        history.done.retain(|run| run.file != path);
        history.undone.retain(|run| run.file != path);
    }

    /// The same for Undo and Redo, that then write the file `parent` where it is included.
    fn move_back(&self, from: &Path, to: &Path, parent: &Path) -> bool {
        if let Err(error) = self.move_file(from, to) {
            self.warn(&error);
            return false;
        }
        let (editor, parent) = (self.this.clone(), parent.to_owned());
        glib::spawn_future_local(async move {
            if let Some(editor) = editor.upgrade() {
                editor.write(Some(&parent)).await;
                editor.update_state();
                editor.count_now();
            }
        });
        true
    }

    /// Undoes or redoes a step in a file, and goes there; false if there was none.
    fn step_in(&self, file: &Path, back: bool) -> bool {
        let own = self.active().unwrap_or_default() == file;
        if !own && !self.activate(file) {
            return false;
        }
        let mut done = false;
        self.edit(|d| {
            done = if back { d.undo() } else { d.redo() };
            self.book.text.set(sign(d.text()));
            if done { Ok(()) } else { Err(Refusal::Nothing) }
        });
        done
    }

    pub(super) fn undo(&self) {
        let mut group = None;
        loop {
            let last = self.book.history.borrow().done.last().cloned();
            let Some(run) = last else {
                // Only if the order was not known: the file itself may still know.
                let file = self.active().unwrap_or_default();
                if group.is_none() && self.step_in(&file, true) {
                    self.book.history.borrow_mut().undone.push(Run {
                        file,
                        start: 0,
                        group: None,
                        moved: None,
                    });
                }
                return;
            };
            if group.is_some() && run.group != group {
                return;
            }
            if let Some((old, new)) = &run.moved
                && !self.move_back(new, old, &run.file)
            {
                return;
            }
            let done = self.step_in(&run.file, true);
            let mut history = self.book.history.borrow_mut();
            if done {
                history.undone.push(run.clone());
            }
            if !done || self.book.text.get() == run.start {
                history.done.pop();
            }
            if done {
                group = run.group;
                if group.is_none() {
                    return;
                }
            }
        }
    }

    pub(super) fn redo(&self) {
        let mut group = None;
        loop {
            let last = self.book.history.borrow().undone.last().cloned();
            let Some(Run {
                file,
                group: its,
                moved,
                ..
            }) = last
            else {
                return;
            };
            if group.is_some() && its != group {
                return;
            }
            if let Some((old, new)) = &moved
                && !self.move_back(old, new, &file)
            {
                return;
            }
            let active = self.active().unwrap_or_default() == file || self.activate(&file);
            let before = self.book.text.get();
            let done = active && self.step_in(&file, false);
            let mut history = self.book.history.borrow_mut();
            history.undone.pop();
            if done {
                history.add(file, before, its);
                if let Some(run) = history.done.last_mut().filter(|_| moved.is_some()) {
                    run.moved = moved;
                }
                group = its;
            }
            if !done || group.is_none() {
                return;
            }
        }
    }

    // -------------------------------------------------------------- search

    /// Whether to search in all the files.
    fn searches_all(&self) -> bool {
        self.is_book() && !self.find_bar.here.is_active()
    }

    /// Selects the next match in the order of the pages, in whatever file, or the previous
    /// one. Returns its position and how many there are; none if only this file is to be
    /// searched.
    pub(super) fn find_in_all(&self, query: &Query, back: bool) -> Option<Option<(usize, usize)>> {
        if !self.searches_all() {
            return None;
        }
        let (files, found) = self.read_project(|project| {
            let files = project.files().into_iter().map(Path::to_owned);
            (files.collect::<Vec<_>>(), project.find(query))
        })?;
        let count = found.len();
        let place = |file: &Path| files.iter().position(|f| f == file);
        let active = self.active()?;
        let index = {
            let doc = self.document.borrow();
            let from = doc.selection().map_or(doc.caret(), |s| s.start);
            let first = found.iter().position(|(file, _)| *file == active);
            let own = found.iter().filter(|(file, _)| *file == active);
            let own: Vec<_> = own.map(|(_, range)| range.clone()).collect();
            let current = doc
                .current_match(&own)
                .zip(first)
                .map(|(i, first)| first + i);
            let here = (place(&active), from);
            let next = found.partition_point(|(file, range)| (place(file), range.start) < here);
            match (back, current) {
                (false, Some(i)) => i + 1,
                (false, None) => next,
                (true, i) => i.unwrap_or(next).checked_sub(1).unwrap_or(count.max(1) - 1),
            }
        };
        let index = if index < count { index } else { 0 };
        let Some((file, range)) = found.get(index) else {
            return Some(None);
        };
        if self.activate(file) {
            self.navigate(|d| d.select(range));
        }
        Some(Some((index, count)))
    }

    /// Replaces in all the files, as one thing to undo; how many were replaced, and in how
    /// many files.
    pub(super) fn replace_in_all(&self, query: &Query, new: &str) -> Option<(usize, usize)> {
        if !self.searches_all() {
            return None;
        }
        let found = self.read_project(|project| project.find(query))?;
        let mut files: Vec<_> = found.into_iter().map(|(file, _)| file).collect();
        files.dedup();
        let mut done = (0, 0);
        self.together(|| {
            for file in &files {
                let replaced = self.change(file, |d| d.replace_all(query, new));
                if let Some(Ok(count)) = replaced
                    && count > 0
                {
                    done = (done.0 + count, done.1 + 1);
                }
            }
        });
        Some(done)
    }

    // --------------------------------------------------------------- files

    /// The name in the project of a file, if it is one of its files.
    pub(super) fn own_name(&self, file: &gio::File) -> Option<PathBuf> {
        let Some(path) = file.path() else {
            return self.disk.borrow().is(file).then(PathBuf::new);
        };
        let mut known: Vec<_> = self.open_files().into_iter().flatten().collect();
        if let Some(project) = &*self.book.project.borrow() {
            known.extend(project.files().into_iter().map(Path::to_owned));
        }
        if known.contains(&path) {
            return Some(path);
        }
        let real = path.canonicalize().ok()?;
        let same = |known: &PathBuf| known.canonicalize().is_ok_and(|k| k == real);
        known.into_iter().find(same)
    }

    /// Opens a file in the project it is part of. If it can be part of more than one, it
    /// asks once.
    pub(super) fn load(&self, file: &gio::File) {
        let Some(path) = file.path() else {
            self.book.mains.take();
            return self.load_in(file, None);
        };
        let mains = find_books(&path, &from_disk);
        let known = remembered::book(&data_folder(), &path);
        let known = known.filter(|main| *main == path || mains.contains(main));
        self.book.mains.replace(mains.clone());
        match known {
            None if mains.len() > 1 => {
                let (editor, file) = (self.this.clone(), file.clone());
                glib::spawn_future_local(async move {
                    if let Some(editor) = editor.upgrade() {
                        let main = editor.ask_main(&path, &mains).await;
                        editor.load_in(&file, Some(main));
                        editor.view.grab_focus();
                    }
                });
            }
            known => {
                let main = known.or_else(|| mains.first().cloned());
                self.load_in(file, Some(main.unwrap_or(path)));
            }
        }
    }

    async fn ask_main(&self, path: &Path, mains: &[PathBuf]) -> PathBuf {
        let name = |path: &Path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let folder = path.parent().unwrap_or(path).display().to_string();
            (name.into_owned(), folder)
        };
        let mut items: Vec<_> = mains.iter().map(|main| name(main)).collect();
        items.push((tr("book-alone"), name(path).0));
        let title = tr_with("book-which", "file", &name(path).0);
        let chosen = pick(&self.window, &title, &items, &tr("answer-open")).await;
        let main = chosen.map(|index| mains.get(index).map_or(path, PathBuf::as_path));
        if let Some(main) = main {
            remembered::set_book(&data_folder(), path, main);
        }
        main.unwrap_or(path).to_owned()
    }

    fn load_in(&self, file: &gio::File, main: Option<PathBuf>) {
        self.leave_file();
        let opened = self.disk.borrow_mut().open(file);
        match opened {
            Ok(text) => {
                let recent = main.as_ref().map(gio::File::for_path);
                self.book.main.replace(main);
                self.replace_document(&text);
                self.remember_file(recent.as_ref().unwrap_or(file));
                self.look_at_file();
                self.enter_file();
            }
            Err(error) => {
                if let Some(path) = file.path() {
                    remembered::forget_file(&data_folder(), &path);
                    self.show_recent();
                }
                if self.version.get() == 0 {
                    self.replace_document(&new_document(&document_language()));
                }
                // Of the many in the list of the last ones, which one it was.
                let name = file.parse_name();
                self.alert(&tr("open-failed"), &format!("{name}\n{error}"));
            }
        }
    }

    /// No book, for a document that is not in a file.
    pub(super) fn forget_book(&self) {
        self.book.main.take();
        self.book.mains.take();
    }

    /// What is only of the project shown until now goes away.
    pub(super) fn forget_project(&self) {
        self.book.waiting.borrow_mut().clear();
        self.book.history.take();
        self.book.project.take();
        self.book.told.take();
        self.book.search_file.take();
        self.book.text.set(sign(self.document.borrow().text()));
        self.read_project(|_| ());
    }

    /// Whether the file is shown without the book it is part of, if there is one.
    pub(super) fn is_alone(&self) -> Option<bool> {
        if self.part().is_some() {
            return Some(false);
        }
        (!self.book.mains.borrow().is_empty()).then_some(true)
    }

    /// From the book to only the active file, or back.
    pub(super) async fn toggle_alone(&self) {
        let (Some(path), Some(alone)) = (self.active(), self.is_alone()) else {
            return;
        };
        if !self.confirm_discard().await {
            return;
        }
        let main = if alone {
            let mains = self.book.mains.borrow().clone();
            match &mains[..] {
                [main] => main.clone(),
                _ => self.ask_main(&path, &mains).await,
            }
        } else {
            self.book.mains.replace(find_books(&path, &from_disk));
            path.clone()
        };
        remembered::set_book(&data_folder(), &path, &main);
        let caret = self.document.borrow().caret();
        self.load_in(&gio::File::for_path(&path), Some(main));
        self.navigate(|d| d.set_caret(caret, false));
        self.view.grab_focus();
    }

    /// The files with changes that are not on disk.
    pub(super) fn unsaved(&self) -> Vec<Option<PathBuf>> {
        let mut unsaved = Vec::new();
        if self.document.borrow().is_modified() || self.disk.borrow().is_gone() {
            unsaved.push(self.active());
        }
        let waiting = self.book.waiting.borrow();
        let others = waiting
            .iter()
            .filter(|w| w.document.is_modified() || w.disk.is_gone());
        unsaved.extend(others.map(|w| w.disk.path()));
        unsaved
    }

    /// The names of the files with changes that are not on disk.
    pub(super) fn unsaved_names(&self) -> Vec<String> {
        let names = self.unsaved().into_iter();
        names
            .map(|path| path.map_or_else(|| tr("untitled"), |path| self.short(&path)))
            .collect()
    }

    /// Writes every file that changed; without any, the active one again. True if all is
    /// on disk.
    pub(super) async fn save_all(&self) -> bool {
        let mut files = self.unsaved();
        if files.is_empty() {
            files.push(self.active());
        }
        let mut written = 0;
        for file in &files {
            written += usize::from(self.write(file.as_deref()).await);
        }
        self.copy_for_safety();
        self.look_at_file();
        self.update_state();
        let done = written == files.len();
        if self.code.is_refused() && done {
            self.warn(&tr("status-saved-rest"));
        } else if self.is_book() && written > 0 {
            let count = written.to_string();
            self.status
                .set_text(&tr_with("status-saved-files", "count", &count));
        } else if done {
            self.status.set_text(&tr("status-saved"));
        }
        done && self.unsaved().is_empty()
    }

    /// Writes a file, asking first if another program has changed it.
    pub(super) async fn write(&self, path: Option<&Path>) -> bool {
        let text = self.with(path, |document, _| document.text().to_owned());
        let Some(text) = text else { return false };
        let write = |over| self.with(path, |_, disk| disk.write(&text, None, over));
        let mut result = write(false);
        if result == Some(Err(Unwritten::Changed)) {
            let name = path.filter(|_| self.is_book()).map(|path| self.short(path));
            if !self.ask_to_overwrite(name.as_deref()).await {
                return false;
            }
            result = write(true);
        }
        match result {
            Some(Ok(())) => {
                self.with(path, |document, _| {
                    // Something may have been typed while the question was there.
                    if document.text() == text {
                        document.mark_saved();
                    }
                });
                true
            }
            Some(Err(Unwritten::Failed(error))) => {
                let name = path.map_or_else(String::new, |path| self.short(path));
                self.alert(&tr("save-failed"), &format!("{name}\n{error}"));
                false
            }
            _ => false,
        }
    }

    /// Writes the active file with another name. Of the main file that is the one that
    /// goes on; of the others it is a copy, because the book has the one with the old name.
    /// Also of the main file, in another folder: the chapters are not there.
    pub(super) async fn save_with_name(&self) -> bool {
        let dialog = self.dialog(&tr("dialog-save"));
        dialog.set_initial_name(Some(&tr("default-file-name")));
        let Ok(file) = dialog.save_future(Some(&self.window)).await else {
            return false;
        };
        let text = self.document.borrow().text().to_owned();
        let folder = |path: Option<PathBuf>| path.and_then(|p| Some(p.parent()?.to_owned()));
        let away = self.is_book() && folder(file.path()) != folder(self.main());
        let copy = away || self.part().is_some();
        let written = match self.disk.borrow().file() {
            Some(own) if copy => {
                let mut copy = OnDisk::new(&recovery_folder());
                // With the shape of the one it comes from.
                let _ = copy.open(own);
                copy.write(&text, Some(&file), true)
            }
            _ => Ok(()),
        };
        let written = match copy {
            true => written,
            false => self.disk.borrow_mut().write(&text, Some(&file), true),
        };
        if let Err(problem) = written {
            if let Unwritten::Failed(error) = problem {
                self.alert(&tr("save-failed"), &error);
            }
            return false;
        }
        if copy {
            let name = file.basename().unwrap_or_default();
            let name = name.to_string_lossy();
            let said = match self.part() {
                Some(_) => "status-copy-saved",
                None => "status-copy-elsewhere",
            };
            self.warn(&tr_with(said, "name", &name));
            return true;
        }
        // Something may have been typed while a dialog was open.
        if self.document.borrow().text() == text {
            self.document.borrow_mut().mark_saved();
        }
        let old = self.book.main.replace(file.path()).unwrap_or_default();
        for run in &mut self.book.history.borrow_mut().done {
            if run.file == old {
                run.file = file.path().unwrap_or_default();
            }
        }
        self.book.history.borrow_mut().undone.clear();
        self.book.mains.take();
        self.jobs.send(Job::Open {
            main: file.path(),
            active: None,
        });
        self.send_waiting();
        self.read_project(|_| ());
        self.remember_file(&file);
        self.refresh();
        self.save_all().await
    }

    /// Gives the engine the texts of the open files that are not on disk as they are here.
    fn send_waiting(&self) {
        for one in &*self.book.waiting.borrow() {
            if let Some(path) = one.disk.path() {
                let text = Some(one.document.text().to_owned());
                self.jobs.send(Job::File { path, text });
            }
        }
    }

    pub(super) fn copy_for_safety(&self) {
        // The place in the folder is also lost if the session ends.
        self.remember_folder();
        let mut problem = None;
        for path in self.open_files() {
            let copied = self.with(path.as_deref(), |document, disk| {
                let unsaved = document.is_modified() || disk.is_gone();
                disk.copy(unsaved.then(|| document.text()))
            });
            if let Some(Err(error)) = copied {
                problem = Some(error);
            }
        }
        if let Some(error) = problem {
            glib::g_warning!("scrptor", "no safety copy: {error}");
            // Who writes must know that only what is saved is safe.
            let error = words(&error);
            self.status
                .set_text(&tr_with("status-no-copy", "error", &error));
        }
    }

    /// The window is closed: no safety copy is needed any more.
    pub(super) fn close_files(&self) {
        self.disk.borrow_mut().close();
        self.book.waiting.borrow_mut().clear();
    }

    /// Says if a file was changed or taken away by another program. Nothing is read again
    /// without being asked.
    pub(super) fn look_at_file(&self) {
        let mut told = None;
        let mut moved = false;
        for path in self.open_files() {
            let looked = self.with(path.as_deref(), |document, disk| {
                let gone = disk.is_gone();
                let state = disk.look();
                moved |= gone != disk.is_gone();
                (state, document.is_modified() || disk.is_gone())
            });
            if let Some((state, unsaved)) = looked
                && state != State::Same
                && told.is_none()
            {
                let refused = path == self.active() && self.code.is_refused();
                told = Some((path, state, unsaved || refused));
            }
        }
        self.banner.set_revealed(told.is_some());
        if let Some((path, state, unsaved)) = told {
            let reload = state == State::Changed && !unsaved;
            let text = tr(match state {
                State::Gone => "disk-gone",
                _ if reload => "disk-changed",
                _ => "disk-changed-unsaved",
            });
            let name = path.as_deref().filter(|_| self.is_book());
            let name = name.map(|path| format!("{}: ", self.short(path)));
            self.banner
                .set_title(&format!("{}{text}", name.unwrap_or_default()));
            let label = reload.then(|| tr("disk-reload"));
            self.banner.set_button_label(label.as_deref());
            self.book.told.replace(path);
        }
        if moved {
            self.update_state();
        }
    }

    /// Reads a file again after another program changed it.
    pub(super) fn reload(&self) {
        self.apply_code();
        let path = self.book.told.borrow().clone();
        if let Some(path) = &path
            && !self.activate(path)
        {
            return;
        }
        let file = self.disk.borrow().file().cloned();
        let Some(file) = file.filter(|_| !self.is_modified() && !self.code.is_refused()) else {
            // Something was written while the offer was there.
            return self.look_at_file();
        };
        let opened = self.disk.borrow_mut().open(&file);
        match opened {
            Ok(text) => {
                let caret = self.document.borrow().caret();
                self.put_text(&text);
                self.navigate(|d| d.set_caret(caret, false));
            }
            Err(error) => self.alert(&tr("open-failed"), &error),
        }
        self.look_at_file();
        self.view.grab_focus();
    }

    /// Another text for the active file, that did not come from here: it has no undo.
    fn put_text(&self, text: &str) {
        self.document.replace(Document::new(text));
        self.book.text.set(sign(text));
        let own = self.active().unwrap_or_default();
        let mut history = self.book.history.borrow_mut();
        history.done.retain(|run| run.file != own);
        history.undone.retain(|run| run.file != own);
        drop(history);
        self.refresh();
    }

    /// Puts back what was left by a crash, in the window that has the project already or
    /// in this one, that is new.
    pub(super) fn recover(&self, orphan: Orphan) {
        let text = orphan.text.clone();
        let own = orphan.path.as_ref().map(gio::File::for_path);
        let own = own.and_then(|file| self.own_name(&file));
        if own.is_some_and(|path| self.activate(&path)) {
            self.disk.borrow_mut().recover(orphan);
            self.put_text(&text);
        } else {
            if let Some(path) = &orphan.path {
                let mains = find_books(path, &from_disk);
                let known = remembered::book(&data_folder(), path);
                let known = known.filter(|main| main == path || mains.contains(main));
                let main = known.or_else(|| mains.first().cloned());
                self.book.main.replace(Some(main.unwrap_or(path.clone())));
                self.book.mains.replace(mains);
            }
            self.disk.borrow_mut().recover(orphan);
            self.replace_document(&text);
        }
        self.document.borrow_mut().mark_unsaved();
        self.update_state();
        self.copy_for_safety();
        self.look_at_file();
    }

    /// Whether a file of the project has changes that are not on disk.
    pub(super) fn is_changed(&self, path: &Path) -> bool {
        self.unsaved().iter().any(|p| p.as_deref() == Some(path))
    }

    /// The title of the window and, under it, where the file is.
    pub(super) fn show_title(&self) {
        let home = |folder: &Path| match folder.strip_prefix(glib::home_dir()) {
            Ok(inside) => Path::new("~").join(inside).display().to_string(),
            Err(_) => folder.display().to_string(),
        };
        let main = self
            .main()
            .filter(|_| self.is_book() || self.part().is_some());
        let (name, under) = match &main {
            Some(main) => {
                let name = main.file_name().unwrap_or_default().to_string_lossy();
                let folder = main.parent().map(home).unwrap_or_default();
                let part = self.part().map(|part| format!(" · {}", self.short(&part)));
                let under = format!("{folder}{}", part.unwrap_or_default());
                (name.into_owned(), under)
            }
            None => {
                let disk = self.disk.borrow();
                let folder = disk.parent().as_deref().map(home);
                let name = disk.name().unwrap_or_else(|| tr("untitled"));
                (name, folder.unwrap_or_default())
            }
        };
        let mark = if self.is_unsaved() { "• " } else { "" };
        self.title.set_title(&format!("{mark}{name}"));
        self.title.set_subtitle(&under);
        self.window.set_title(Some(&name));
        if let Some(action) = self
            .window
            .lookup_action("alone")
            .and_downcast::<gio::SimpleAction>()
        {
            let alone = self.is_alone();
            action.set_enabled(alone.is_some());
            action.set_state(&alone.unwrap_or_default().to_variant());
        }
        self.allow(&["export-part"], self.is_book());
        // Also with a chapter whose file is missing: it can be taken away.
        let parts = self
            .book
            .project
            .borrow()
            .as_ref()
            .map_or(0, |p| p.parts().len());
        self.allow(&CHAPTER_COMMANDS, parts > 1);
        self.find_bar.here.set_visible(self.is_book());
        self.show_files();
    }
}
