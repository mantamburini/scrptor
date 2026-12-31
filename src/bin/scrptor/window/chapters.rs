//! The commands of the panel of a project: adding, renaming, moving and taking away files.

use std::io::Write;

use scrptor::project::{Change, Part, Project};
use scrptor::references::Place;

use super::*;
use crate::project_panel::trouble_text;

impl Editor {
    /// Shows the files of a project in the panel, or the headings of a document alone.
    pub(super) fn show_outline(&self) {
        if !self.outline.root.is_visible() {
            return;
        }
        let book = self.is_book();
        self.chapters.root.set_visible(book);
        self.outline.scroller.set_visible(!book);
        let doc = self.document.borrow();
        if !book {
            self.outline.update(doc.places(), doc.caret());
            return;
        }
        let caret = doc.caret();
        drop(doc);
        let active = self.active().unwrap_or_default();
        self.read_project(|project| self.chapters.update(project, &active, caret));
    }

    pub(super) fn connect_chapters(self: &Rc<Self>) {
        self.chapters.connect_commands();
        let editor = Rc::downgrade(self);
        self.chapters.list.connect_row_activated(move |_, row| {
            let Some(editor) = editor.upgrade() else {
                return;
            };
            let Some(line) = editor.chapters.line(row) else {
                return;
            };
            if let Some(trouble) = editor.trouble(line.part) {
                editor.warn(&trouble);
                return;
            }
            editor.go_to(&line.path, line.heading.unwrap_or(0), None);
            editor.view.grab_focus();
        });
        // The arrows and the right button lead there without leaving the panel.
        let editor = Rc::downgrade(self);
        self.chapters.connect_moved(move |line| {
            if let Some(editor) = editor.upgrade()
                && editor.trouble(line.part).is_none()
            {
                editor.go_to(&line.path, line.heading.unwrap_or(0), None);
            }
        });
    }

    /// A reference to a place in another file, that gets a label if it has none.
    pub(super) fn refer_to(&self, file: &Path, place: &Place) {
        let Some(active) = self.active() else { return };
        let made = self.read_project(|project| project.reference(&active, file, place));
        let Some(made) = made else { return };
        let mut there = place.clone();
        if let Some(label) = &made.label {
            let name = label.text.trim().strip_prefix('<');
            there.label = name.and_then(|n| n.strip_suffix('>')).map(str::to_owned);
        }
        // Whether headings have numbers is known from the whole book, not from this file:
        // with numbers it is written as a reference to a figure, without as a link.
        if !made.code.starts_with("#link") {
            there.kind = PlaceKind::Figure;
        }
        self.together(|| {
            let done = self.document.borrow_mut().insert_reference(&there);
            match done {
                Ok(()) => self.refresh(),
                Err(refusal) => return self.refuse(refusal),
            }
            if let Some(label) = made.label {
                self.apply(Some(label));
            }
        });
    }

    /// A citation from the bibliographies of the book, whatever file they are asked in;
    /// without any, one is added to the main file.
    pub(super) async fn cite_in_book(&self) {
        let known = self.read_project(Project::bibliographies);
        let mut paths: Vec<_> = known.into_iter().flatten().map(|b| b.path).collect();
        let Some(main) = self.main() else { return };
        let mut new = None;
        if paths.is_empty() {
            let Some(name) = self.choose_bibliography(&main).await else {
                return;
            };
            let folder = main.parent().unwrap_or(Path::new("."));
            paths.push(folder.join(name.trim_start_matches('/')));
            new = Some(name);
        }
        paths.sort();
        paths.dedup();
        let mut entries = Vec::new();
        for path in &paths {
            match read_bibliography(path) {
                Ok(more) => entries.extend(more),
                Err(error) => {
                    let error = format!("{}\n{}", self.short(path), plain(&error));
                    return self.alert(&tr("citation-failed"), &error);
                }
            }
        }
        let items: Vec<_> = entries
            .iter()
            .map(|e| (e.title.clone(), format!("{} [{}]", e.about, e.key)))
            .collect();
        let title = tr("citation-title");
        let chosen = pick(&self.window, &title, &items, &tr("pick-insert")).await;
        if let Some(index) = chosen {
            self.together(|| {
                if let Some(name) = &new {
                    self.change(&main, |d| d.add_bibliography(name));
                }
                self.edit(|d| d.insert_citation(&entries[index].key));
            });
        }
        self.view.grab_focus();
    }

    fn trouble(&self, part: usize) -> Option<String> {
        self.read_project(|project| {
            let part = project.parts().get(part)?;
            let name = part.path.file_name()?.to_string_lossy();
            Some(trouble_text(part.trouble?, &name))
        })?
    }

    /// The part that a command is about: the one chosen in the panel, or else the active
    /// file.
    fn chapter(&self) -> Option<(usize, Part)> {
        let chosen = self.chapters.part();
        let active = self.active()?;
        self.read_project(|project| {
            let parts = project.parts();
            let own = || parts.iter().position(|part| part.path == active);
            let index = chosen.or_else(own)?;
            Some((index, parts.get(index)?.clone()))
        })?
    }

    /// A file in its place in the book, if it is one of those that another one brings in.
    pub(super) fn part_inside(&self, path: &Path) -> Option<(usize, Part)> {
        self.read_project(|project| {
            let mut parts = project.parts().iter().enumerate();
            let (index, part) = parts.find(|(_, p)| p.path == path && p.parent.is_some())?;
            Some((index, part.clone()))
        })?
    }

    /// The same, but not the main file, which is what the others are in.
    fn chapter_inside(&self) -> Option<(usize, Part)> {
        let chapter = self.chapter().filter(|(_, part)| part.parent.is_some());
        if chapter.is_none() {
            self.warn(&tr("chapter-main"));
        }
        chapter
    }

    /// Changes the code of the file that includes another one.
    fn apply(&self, change: Option<Change>) -> bool {
        let Some(Change { file, range, text }) = change else {
            return false;
        };
        match self.change(&file, |d| d.replace_code(&range, &text)) {
            Some(Ok(_)) => {
                self.count_now();
                true
            }
            Some(Err(message)) => {
                self.warn(&tr_with("status-error", "message", &plain(&message)));
                false
            }
            None => false,
        }
    }

    fn structure(&self, find: impl FnOnce(&Project) -> Option<Change>) -> bool {
        let change = self.read_project(find).flatten();
        self.apply(change)
    }

    /// Asks for a line of text.
    async fn ask_line(&self, title: &str, label: &str, about: &str, text: &str) -> Option<String> {
        let row = adw::EntryRow::builder()
            .title(tr(label))
            .text(text)
            .activates_default(true)
            .build();
        let rows = adw::PreferencesGroup::new();
        rows.add(&row);
        let dialog = adw::AlertDialog::new(Some(&tr(title)), Some(&tr(about)));
        dialog.set_extra_child(Some(&rows));
        dialog.add_responses(&[
            ("cancel", &tr("answer-cancel")),
            ("apply", &tr("chapter-apply")),
        ]);
        dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("apply"));
        dialog.set_close_response("cancel");
        dialog.set_focus(Some(&row));
        let answer = dialog.choose_future(Some(&self.window)).await;
        let text = row.text().trim().to_owned();
        (answer == "apply" && !text.is_empty()).then_some(text)
    }

    /// Asks for a title and puts a new file after the chosen one, or at the end.
    pub(super) async fn add_chapter(&self) {
        if self.need_file("chapter-save-body").await.is_none() {
            return;
        }
        let Some((index, _)) = self.chapter() else {
            return;
        };
        let title = self
            .ask_line("chapter-new", "chapter-title", "chapter-new-body", "")
            .await;
        let Some(title) = title else {
            self.view.grab_focus();
            return;
        };
        let new = self.read_project(|project| {
            let file = project.new_file(index, &title, &|path| path.exists())?;
            Some((file, project.new_text(index, &title)))
        });
        let Some((file, text)) = new.flatten() else {
            return;
        };
        let made = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        let made = made.and_then(|()| std::fs::File::create_new(&file));
        if let Err(error) = made.and_then(|mut new| new.write_all(text.as_bytes())) {
            return self.alert(&tr("save-failed"), &words(&error));
        }
        if self.structure(|project| project.add_after(index, &file)) {
            self.go_to(&file, text.len(), None);
            self.count_now();
        } else {
            // It was made here a moment ago, and nothing leads to it.
            let _ = std::fs::remove_file(&file);
        }
        self.view.grab_focus();
    }

    /// Exchanges a file with the one before or after it in the same file.
    pub(super) fn move_chapter(&self, up: bool) {
        let Some((index, part)) = self.chapter_inside() else {
            return;
        };
        self.structure(|project| {
            let parts = project.parts().iter().enumerate();
            let beside: Vec<_> = parts
                .filter(|(_, p)| p.parent == part.parent)
                .map(|(i, _)| i)
                .collect();
            let place = beside.iter().position(|i| *i == index)?;
            if up {
                project.move_before(index, Some(*beside.get(place.checked_sub(1)?)?))
            } else {
                project.move_before(*beside.get(place + 1)?, Some(index))
            }
        });
    }

    /// Takes a file out of the book; it stays in its folder.
    pub(super) fn take_chapter_away(&self) {
        if let Some((index, part)) = self.chapter_inside() {
            self.take_part_away(index, &part);
        }
    }

    /// The same for any file of the book; false if it is still there.
    pub(super) fn take_part_away(&self, index: usize, part: &Part) -> bool {
        let parent = self.read_project(|project| {
            let parent = project.parts().get(part.parent?)?;
            Some(parent.path.clone())
        });
        if self.active().as_ref() == Some(&part.path)
            && let Some(parent) = parent.flatten()
            && !self.activate(&parent)
        {
            return false;
        }
        let taken = self.structure(|project| project.take_away(index));
        if taken {
            let name = self.short(&part.path);
            let said = tr_with("chapter-taken", "file", &name);
            self.book.said.replace(said);
        }
        taken
    }

    /// Gives another name to a file, on disk and where it is included. Both are written at
    /// once: the book would be broken with only one of them.
    pub(super) async fn rename_chapter(&self) {
        let Some((_, part)) = self.chapter_inside() else {
            return;
        };
        let old = part.path.file_stem().unwrap_or_default().to_string_lossy();
        let name = self
            .ask_line(
                "chapter-rename",
                "chapter-name",
                "chapter-rename-body",
                &old,
            )
            .await;
        self.view.grab_focus();
        let Some(name) = name else { return };
        let name = name.strip_suffix(".typ").unwrap_or(&name);
        if name == old {
            return;
        }
        if name.contains(['/', '\\']) || name.starts_with('.') {
            return self.alert(&tr("chapter-name-wrong"), name);
        }
        let new = part.path.with_file_name(format!("{name}.typ"));
        self.rename_part(&part.path, &new).await;
    }

    /// The same, with the new name known already.
    pub(super) async fn rename_part(&self, old: &Path, new: &Path) {
        self.apply_code();
        if let Err(error) = self.move_file(old, new) {
            return self.alert(&tr("save-failed"), &error);
        }
        let mut parents = Vec::new();
        self.together(|| {
            // One at a time: each change moves the next ones.
            while let Some(change) = self
                .read_project(|project| {
                    let parts = project.parts();
                    let index = parts.iter().position(|p| p.path == old)?;
                    project.renamed(index, new)
                })
                .flatten()
            {
                let parent = change.file.clone();
                if !self.apply(Some(change)) {
                    break;
                }
                if !parents.contains(&parent) {
                    parents.push(parent);
                }
            }
        });
        if parents.is_empty() {
            let _ = self.move_file(new, old);
            return self.refresh();
        }
        self.note_move(old, new);
        let mut done = true;
        for parent in &parents {
            done &= self.write(Some(parent)).await;
        }
        if !done {
            self.undo();
        }
        self.look_at_file();
        self.update_state();
        self.count_now();
    }
}
