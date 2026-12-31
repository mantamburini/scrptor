//! The window of Typst Universe: search, read, choose.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use scrptor::universe::{self, Package, Piece};

use crate::i18n::{tr, tr_with};
use crate::plain_words::plain;

/// The categories of the packages, with their labels.
const CATEGORIES: [(&str, &str); 19] = [
    ("book", "category-book"),
    ("components", "category-components"),
    ("cv", "category-cv"),
    ("flyer", "category-flyer"),
    ("fun", "category-fun"),
    ("integration", "category-integration"),
    ("languages", "category-languages"),
    ("layout", "category-layout"),
    ("model", "category-model"),
    ("office", "category-office"),
    ("paper", "category-paper"),
    ("poster", "category-poster"),
    ("presentation", "category-presentation"),
    ("report", "category-report"),
    ("scripting", "category-scripting"),
    ("text", "category-text"),
    ("thesis", "category-thesis"),
    ("utility", "category-utility"),
    ("visualization", "category-visualization"),
];

/// What was chosen.
pub enum Choice {
    /// A new document from a template, in a new folder of this one.
    Template(Package, PathBuf),
    /// A package, the lines that import it and an example of its use, that can be empty.
    Package(Package, Vec<String>, String),
}

struct Universe {
    dialog: adw::Dialog,
    templates: bool,
    packages: RefCell<Vec<Package>>,
    /// The positions in `packages` of the rows.
    shown: gtk::StringList,
    selection: gtk::SingleSelection,
    search: gtk::SearchEntry,
    category: gtk::DropDown,
    /// The categories in the list, after the one for all.
    categories: RefCell<Vec<&'static str>>,
    /// The list, the wait or the error.
    pages: gtk::Stack,
    problem: adw::StatusPage,
    details: gtk::Box,
    picture: gtk::Picture,
    instructions: gtk::Box,
    accept: gtk::Button,
    folder: RefCell<PathBuf>,
    /// The text that was looked for last.
    query: RefCell<String>,
    /// How the chosen package is imported.
    import: RefCell<String>,
    /// Counts the selections: what arrives late from the web is for another one.
    turn: Cell<u32>,
    chosen: async_channel::Sender<Choice>,
}

fn cache() -> PathBuf {
    glib::user_cache_dir().join("scrptor").join("universe.json")
}

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .can_focus(false)
        .css_classes(classes.to_vec())
        .build()
}

/// Opens the window with the templates or with the other packages; none if it is closed
/// without choosing. A new template is made in a new folder of `folder`.
pub async fn choose(
    window: &adw::ApplicationWindow,
    templates: bool,
    folder: PathBuf,
) -> Option<Choice> {
    let (sender, chosen) = async_channel::bounded(1);
    let universe = Universe::new(templates, folder, sender);
    universe.dialog.present(Some(window));
    universe.search.grab_focus();
    universe.load();
    let (closed_sender, closed) = async_channel::bounded::<()>(1);
    universe.dialog.connect_closed(move |_| {
        let _ = closed_sender.try_send(());
    });
    let _ = closed.recv().await;
    chosen.try_recv().ok()
}

impl Universe {
    fn new(templates: bool, folder: PathBuf, chosen: async_channel::Sender<Choice>) -> Rc<Self> {
        let search = gtk::SearchEntry::builder()
            .placeholder_text(tr("universe-search"))
            .search_delay(80)
            .build();
        let category = gtk::DropDown::from_strings(&[&tr("category-all")]);
        category.set_tooltip_text(Some(&tr("universe-category")));
        let shown = gtk::StringList::new(&[]);
        let selection = gtk::SingleSelection::new(Some(shown.clone()));
        let rows = gtk::SignalListItemFactory::new();
        let list = gtk::ListView::builder()
            .model(&selection)
            .css_classes(["navigation-sidebar"])
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let nothing = adw::StatusPage::builder()
            .icon_name("edit-find-symbolic")
            .title(tr("universe-nothing"))
            .css_classes(["compact"])
            .build();
        let found = gtk::Stack::builder().vexpand(true).build();
        found.add_named(&scroller, Some("list"));
        found.add_named(&nothing, Some("nothing"));
        let left = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(6)
            .margin_start(6)
            .margin_end(6)
            .width_request(300)
            .build();
        left.append(&search);
        left.append(&category);
        left.append(&found);

        let details = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let right = gtk::ScrolledWindow::builder()
            .child(&details)
            .hexpand(true)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let accept = gtk::Button::builder()
            .label(tr(if templates {
                "universe-create"
            } else {
                "universe-add"
            }))
            .css_classes(["suggested-action"])
            .sensitive(false)
            .build();
        let actions = gtk::Box::builder()
            .spacing(12)
            .margin_top(9)
            .margin_bottom(9)
            .margin_start(18)
            .margin_end(18)
            .build();

        let both = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        both.append(&left);
        both.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        let side = gtk::Box::new(gtk::Orientation::Vertical, 0);
        side.append(&right);
        side.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        side.append(&actions);
        both.append(&side);

        let wait = adw::StatusPage::builder()
            .title(tr("universe-loading"))
            .child(
                &gtk::Spinner::builder()
                    .spinning(true)
                    .height_request(32)
                    .build(),
            )
            .build();
        let problem = adw::StatusPage::builder()
            .icon_name("network-error-symbolic")
            .title(tr("universe-offline"))
            .build();
        let again = gtk::Button::builder()
            .label(tr("universe-again"))
            .halign(gtk::Align::Center)
            .css_classes(["pill"])
            .build();
        problem.set_child(Some(&again));
        let pages = gtk::Stack::new();
        pages.add_named(&wait, Some("wait"));
        pages.add_named(&problem, Some("problem"));
        pages.add_named(&both, Some("list"));

        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&pages));
        let title = if templates {
            "universe-templates"
        } else {
            "universe-packages"
        };
        let dialog = adw::Dialog::builder()
            .title(tr(title))
            .content_width(940)
            .content_height(720)
            .child(&view)
            .build();

        let this = Rc::new(Self {
            dialog,
            templates,
            packages: RefCell::default(),
            shown,
            selection,
            search,
            category,
            categories: RefCell::default(),
            pages,
            problem,
            details,
            picture: gtk::Picture::builder()
                .can_shrink(true)
                .halign(gtk::Align::Start)
                .css_classes(["card"])
                .build(),
            instructions: gtk::Box::new(gtk::Orientation::Vertical, 9),
            accept,
            folder: RefCell::new(folder),
            query: RefCell::default(),
            import: RefCell::default(),
            turn: Cell::new(0),
            chosen,
        });
        this.fill_actions(&actions);
        this.connect(&rows, &list, &found, &again);
        list.set_factory(Some(&rows));
        this
    }

    /// The bottom of the window: where a template goes, and the button to go on.
    fn fill_actions(self: &Rc<Self>, actions: &gtk::Box) {
        if self.templates {
            let place = gtk::Label::builder()
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .build();
            let show = {
                let (place, this) = (place.clone(), Rc::downgrade(self));
                move || {
                    if let Some(this) = this.upgrade() {
                        let folder = this.folder.borrow();
                        let folder = match folder.strip_prefix(glib::home_dir()) {
                            Ok(inside) => PathBuf::from("~").join(inside),
                            Err(_) => folder.clone(),
                        };
                        let folder = folder.display().to_string();
                        place.set_label(&tr_with("universe-in", "folder", &folder));
                    }
                }
            };
            show();
            let change = gtk::Button::with_label(&tr("universe-folder"));
            let this = Rc::downgrade(self);
            change.connect_clicked(move |_| {
                let (this, show) = (this.clone(), show.clone());
                glib::spawn_future_local(async move {
                    let Some(this) = this.upgrade() else { return };
                    let dialog = gtk::FileDialog::builder()
                        .title(tr("universe-folder-title"))
                        .initial_folder(&gio::File::for_path(&*this.folder.borrow()))
                        .build();
                    let window = this.dialog.root().and_downcast::<gtk::Window>();
                    let folder = dialog.select_folder_future(window.as_ref()).await;
                    if let Some(path) = folder.ok().and_then(|folder| folder.path()) {
                        this.folder.replace(path);
                        show();
                    }
                });
            });
            actions.append(&place);
            actions.append(&change);
        } else {
            actions.append(&gtk::Box::builder().hexpand(true).build());
        }
        actions.append(&self.accept);
        self.dialog.set_default_widget(Some(&self.accept));
    }

    fn connect(
        self: &Rc<Self>,
        rows: &gtk::SignalListItemFactory,
        list: &gtk::ListView,
        found: &gtk::Stack,
        again: &gtk::Button,
    ) {
        let this = Rc::downgrade(self);
        rows.connect_bind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("a row");
            let Some(this) = this.upgrade() else { return };
            let packages = this.packages.borrow();
            let Some(package) = this.at(item.position()).and_then(|i| packages.get(i)) else {
                return;
            };
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .margin_top(6)
                .margin_bottom(6)
                .build();
            let line = |text: &str, classes: &[&str]| {
                gtk::Label::builder()
                    .label(text)
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .css_classes(classes.to_vec())
                    .build()
            };
            row.append(&line(&package.name, &["heading"]));
            row.append(&line(&package.description, &["caption", "dim-label"]));
            item.set_child(Some(&row));
        });
        let this = Rc::downgrade(self);
        let found = found.clone();
        let filter = Rc::new(move || {
            if let Some(this) = this.upgrade() {
                let any = this.filter();
                found.set_visible_child_name(if any { "list" } else { "nothing" });
            }
        });
        let filter_again = filter.clone();
        self.search.connect_search_changed(move |_| filter_again());
        let filter_now = filter.clone();
        self.category.connect_selected_notify(move |_| filter());
        let this = Rc::downgrade(self);
        self.selection.connect_selected_notify(move |_| {
            if let Some(this) = this.upgrade() {
                this.show();
            }
        });
        // From the search the arrows move in the list, as in other lists to choose from.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (selection, view) = (self.selection.clone(), list.clone());
        keys.connect_key_pressed(move |_, key, _, _| {
            let now = selection.selected();
            let next = match key {
                gdk::Key::Down => now.saturating_add(1),
                gdk::Key::Up => now.saturating_sub(1),
                _ => return glib::Propagation::Proceed,
            };
            if next < selection.n_items() {
                view.scroll_to(next, gtk::ListScrollFlags::SELECT, None);
            }
            glib::Propagation::Stop
        });
        self.search.add_controller(keys);
        let close = self.dialog.downgrade();
        self.search.connect_stop_search(move |_| {
            if let Some(dialog) = close.upgrade() {
                dialog.close();
            }
        });
        for signal in [Signal::Click, Signal::Enter, Signal::Row] {
            let this = Rc::downgrade(self);
            let accept = move || {
                if let Some(this) = this.upgrade()
                    && this.accept.is_sensitive()
                {
                    this.finish(None);
                }
            };
            match signal {
                Signal::Click => _ = self.accept.connect_clicked(move |_| accept()),
                Signal::Enter => {
                    let (this, filter) = (Rc::downgrade(self), filter_now.clone());
                    self.search.connect_activate(move |search| {
                        // The last letters may have been typed right now.
                        let seen = this.upgrade().map(|this| this.query.borrow().clone());
                        if seen.is_some_and(|seen| seen != search.text()) {
                            filter();
                        }
                        accept();
                    });
                }
                Signal::Row => _ = list.connect_activate(move |_, _| accept()),
            }
        }
        let this = Rc::downgrade(self);
        again.connect_clicked(move |_| {
            if let Some(this) = this.upgrade() {
                this.load();
            }
        });
    }

    /// The position in the list of all packages of the row at `position`.
    fn at(&self, position: u32) -> Option<usize> {
        self.shown.string(position)?.parse().ok()
    }

    fn package(&self) -> Option<Package> {
        let index = self.at(self.selection.selected())?;
        self.packages.borrow().get(index).cloned()
    }

    /// Shows the list; downloads it the first time, and again after a day.
    fn load(self: &Rc<Self>) {
        self.pages.set_visible_child_name("wait");
        let this = self.clone();
        glib::spawn_future_local(async move {
            let list = gio::spawn_blocking(|| universe::list(&cache())).await;
            match list.unwrap_or_else(|_| Err(String::new())) {
                Ok(packages) => {
                    this.fill(packages);
                    this.pages.set_visible_child_name("list");
                    this.search.grab_focus();
                }
                Err(error) => {
                    this.problem
                        .set_description(Some(&glib::markup_escape_text(&plain(&error))));
                    this.pages.set_visible_child_name("problem");
                    return;
                }
            }
            if !universe::is_old(&cache()) {
                return;
            }
            // The old list can be used while the new one arrives.
            let list = gio::spawn_blocking(|| universe::download(&cache())).await;
            if let Ok(Ok(packages)) = list {
                let known = this.package().map(|package| package.name);
                this.fill(packages);
                this.select(known.as_deref());
            }
        });
    }

    fn fill(&self, packages: Vec<Package>) {
        let used: Vec<_> = CATEGORIES
            .iter()
            .filter(|(name, _)| {
                let mut own = packages.iter().filter(|p| p.is_template == self.templates);
                own.any(|package| package.categories.iter().any(|c| c == name))
            })
            .collect();
        self.packages.replace(packages);
        if self.categories.borrow().len() != used.len() {
            let mut labels: Vec<_> = used.iter().map(|(name, key)| (tr(key), *name)).collect();
            labels.sort();
            let mut names = vec![tr("category-all")];
            names.extend(labels.iter().map(|(label, _)| label.clone()));
            let names: Vec<_> = names.iter().map(String::as_str).collect();
            self.categories
                .replace(labels.iter().map(|(_, name)| *name).collect());
            self.category.set_model(Some(&gtk::StringList::new(&names)));
        }
        self.filter();
    }

    /// Shows what fits the search; whether there is anything.
    fn filter(&self) -> bool {
        let categories = self.categories.borrow();
        let category = (self.category.selected() as usize)
            .checked_sub(1)
            .and_then(|index| categories.get(index))
            .copied();
        let query = self.search.text();
        self.query.replace(query.to_string());
        let found = universe::search(&self.packages.borrow(), self.templates, category, &query);
        let found: Vec<_> = found.iter().map(usize::to_string).collect();
        let found: Vec<_> = found.iter().map(String::as_str).collect();
        self.shown.splice(0, self.shown.n_items(), &found);
        self.selection.set_selected(0);
        self.selection.notify("selected");
        !found.is_empty()
    }

    fn select(&self, name: Option<&str>) {
        let position = (0..self.shown.n_items()).find(|&position| {
            let index = self.at(position);
            let packages = self.packages.borrow();
            index.is_some_and(|i| Some(packages[i].name.as_str()) == name)
        });
        if let Some(position) = position {
            self.selection.set_selected(position);
        }
    }

    /// Describes the selected package.
    fn show(self: &Rc<Self>) {
        let turn = self.turn.get() + 1;
        self.turn.set(turn);
        while let Some(child) = self.details.first_child() {
            self.details.remove(&child);
        }
        while let Some(child) = self.instructions.first_child() {
            self.instructions.remove(&child);
        }
        self.picture.set_paintable(gdk::Paintable::NONE);
        self.picture.set_visible(false);
        let package = self.package();
        self.accept.set_sensitive(package.is_some());
        let Some(package) = package else { return };
        self.import.replace(package.import());
        self.details.append(&label(&package.name, &["title-1"]));
        self.details.append(&label(&package.description, &[]));
        let version = tr_with("universe-version", "version", &package.version.to_string());
        let about = [version, package.authors.join(", "), package.license.clone()];
        let about: Vec<_> = about.into_iter().filter(|part| !part.is_empty()).collect();
        self.details
            .append(&label(&about.join(" · "), &["caption", "dim-label"]));
        self.details.append(&self.picture);
        self.details.append(&self.instructions);
        let link = gtk::LinkButton::with_label(&package.page(), &tr("universe-page"));
        link.set_halign(gtk::Align::Start);
        self.details.append(&link);

        // Not for every row that is passed over with the arrows.
        let this = self.clone();
        glib::spawn_future_local(async move {
            glib::timeout_future(Duration::from_millis(250)).await;
            if this.turn.get() != turn {
                return;
            }
            let wanted = package.clone();
            let instructions = gio::spawn_blocking(move || universe::instructions(&wanted));
            let picture = package.is_template.then(|| {
                let wanted = package.clone();
                gio::spawn_blocking(move || universe::picture(&wanted).ok().and_then(decode))
            });
            if let Some(picture) = picture
                && let Ok(Some((width, height, format, data))) = picture.await
                && this.turn.get() == turn
            {
                let stride = data.len() / height as usize;
                let data = glib::Bytes::from_owned(data);
                let (w, h) = (width as i32, height as i32);
                let texture = gdk::MemoryTexture::new(w, h, format, &data, stride);
                this.picture.set_paintable(Some(&texture));
                this.picture.set_size_request(-1, h.min(340));
                this.picture.set_visible(true);
            }
            if let Ok(Ok(pieces)) = instructions.await
                && this.turn.get() == turn
            {
                this.show_instructions(&package, &pieces);
            }
        });
    }

    fn show_instructions(self: &Rc<Self>, package: &Package, pieces: &[Piece]) {
        self.import.replace(universe::import(package, pieces));
        let title = pieces.first() == Some(&Piece::Title(package.name.clone()));
        for piece in pieces.iter().skip(usize::from(title)) {
            match piece {
                Piece::Title(text) => self.instructions.append(&label(text, &["title-4"])),
                Piece::Text(text) => self.instructions.append(&label(text, &[])),
                Piece::Code(code, typst) => {
                    let text = label(code, &["monospace", "caption"]);
                    text.set_margin_top(9);
                    text.set_margin_bottom(9);
                    text.set_margin_start(9);
                    text.set_margin_end(9);
                    let block = gtk::Box::builder()
                        .orientation(gtk::Orientation::Vertical)
                        .css_classes(["card"])
                        .build();
                    block.append(&text);
                    let (imports, example) = universe::example(package, code);
                    if *typst && !self.templates && !example.is_empty() {
                        let insert = gtk::Button::builder()
                            .label(tr("universe-example"))
                            .halign(gtk::Align::End)
                            .margin_bottom(6)
                            .margin_end(6)
                            .css_classes(["flat", "caption"])
                            .build();
                        let this = Rc::downgrade(self);
                        insert.connect_clicked(move |_| {
                            if let Some(this) = this.upgrade() {
                                this.finish(Some((imports.clone(), example.clone())));
                            }
                        });
                        block.append(&insert);
                    }
                    self.instructions.append(&block);
                }
            }
        }
    }

    /// Closes the window with the selected package, or with an example of its use.
    fn finish(&self, example: Option<(Vec<String>, String)>) {
        let Some(package) = self.package() else {
            return;
        };
        let import = || vec![self.import.borrow().clone()];
        let choice = match example {
            _ if self.templates => Choice::Template(package, self.folder.borrow().clone()),
            Some((imports, code)) if imports.is_empty() => Choice::Package(package, import(), code),
            Some((imports, code)) => Choice::Package(package, imports, code),
            None => Choice::Package(package, import(), String::new()),
        };
        let _ = self.chosen.try_send(choice);
        self.dialog.close();
    }
}

enum Signal {
    Click,
    Enter,
    Row,
}

/// The size, the format and the pixels of a WebP picture.
fn decode(data: Vec<u8>) -> Option<(u32, u32, gdk::MemoryFormat, Vec<u8>)> {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(data)).ok()?;
    let (width, height) = decoder.dimensions();
    let format = if decoder.has_alpha() {
        gdk::MemoryFormat::R8g8b8a8
    } else {
        gdk::MemoryFormat::R8g8b8
    };
    let mut pixels = vec![0; decoder.output_buffer_size()?];
    decoder.read_image(&mut pixels).ok()?;
    Some((width, height, format, pixels))
}
