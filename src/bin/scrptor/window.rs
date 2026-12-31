//! The main window: commands, keyboard, mouse and files.

mod chapters;
mod folder;
mod keyboard;
mod mouse;
mod project;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use scrptor::engine::{Misspelled, Reached};
use scrptor::images;
use scrptor::map::{Hit, Spot};
use scrptor::model::{
    ACROSS, Alignment, Copied, Document, Format, ListKind, Position, Refusal, new_document,
};
use scrptor::recovery::{Orphan, orphans};
use scrptor::references::{PlaceKind, read_bibliography};
use scrptor::remembered;
use scrptor::spelling::{Speller, dictionary, folders, follow};
use scrptor::syntax::Style;
use scrptor::tables::{Lines, TableChange};
use scrptor::templates::{from_universe, make};
use scrptor::universe::obtain;

use crate::code_panel::CodePanel;
use crate::find_bar::FindBar;
use crate::gallery;
use crate::i18n::{document_language, number, tr, tr_in, tr_with};
use crate::menus;
use crate::on_disk::{OnDisk, State, Unwritten, words};
use crate::outline::Outline;
use crate::page_view::PageView;
use crate::picker::pick;
use crate::plain_words::plain;
use crate::project_panel::ProjectPanel;
use crate::setup;
use crate::small_menus::Menus;
use crate::symbols;
use crate::table_grid;
use crate::universe;
use crate::voice::say;
use crate::worker::{self, Answer, Job, Jobs};

/// What needs an up to date layout; it waits if there is none yet.
#[derive(Debug, Clone, Copy)]
enum Move {
    Point {
        x: f64,
        y: f64,
        extend: bool,
        clicks: i32,
    },
    /// In the margin: the line beside, more of them, or its paragraph.
    Beside {
        x: f64,
        y: f64,
        extend: bool,
        clicks: i32,
    },
    Vertical {
        down: bool,
        /// Only one line, or as many as are seen at once.
        screen: bool,
        extend: bool,
    },
    Edge {
        end: bool,
        extend: bool,
    },
}

/// How often what is not saved is copied.
const SAFETY_COPY_SECONDS: u32 = 5;

/// The formatted text of the clipboard.
const HTML: &str = "text/html";

/// The names of the places on the page in the menu.
const POSITIONS: [(&str, Position); 3] = [
    ("top", Position::Top),
    ("middle", Position::Middle),
    ("bottom", Position::Bottom),
];

fn set_columns(doc: &mut Document, count: &str) -> Result<(), Refusal> {
    doc.set_columns(count.parse().unwrap_or(1))
}

fn set_position(doc: &mut Document, name: &str) -> Result<(), Refusal> {
    let found = POSITIONS.iter().find(|(known, _)| *known == name);
    doc.set_position(found.map_or(Position::Top, |(_, position)| *position))
}

/// The lines of a table, as the menu calls them.
const LINES: [(&str, Lines); 3] = [
    ("all", Lines::All),
    ("rows", Lines::Rows),
    ("none", Lines::None),
];

/// The commands for who is in a table.
const TABLE_COMMANDS: [&str; 14] = [
    "row-above",
    "row-below",
    "column-before",
    "column-after",
    "merge",
    "split",
    "delete-row",
    "delete-column",
    "delete-table",
    "column-width",
    "align-column",
    "header-row",
    "table-lines",
    "cell-color",
];

/// The commands for who has a book in more files. Adding a chapter starts one.
const CHAPTER_COMMANDS: [&str; 4] = [
    "chapter-up",
    "chapter-down",
    "chapter-rename",
    "chapter-away",
];

/// The commands that need a folder.
const FOLDER_COMMANDS: [&str; 2] = ["close-folder", "go-to-file"];

thread_local! {
    /// The last thing copied from the editor: if the clipboard still holds its text,
    /// it is pasted with the formatting. Shared by all windows.
    static COPIED: RefCell<Option<Copied>> = const { RefCell::new(None) };
    /// The format to give to other words.
    static FORMAT: RefCell<Option<Format>> = const { RefCell::new(None) };
    /// The open windows.
    static OPEN: RefCell<Vec<Weak<Editor>>> = const { RefCell::new(Vec::new()) };
}

/// The windows that are open.
fn open_editors() -> Vec<Rc<Editor>> {
    OPEN.with_borrow_mut(|open| {
        open.retain(|editor| editor.upgrade().is_some_and(|e| e.window.is_visible()));
        open.iter().filter_map(Weak::upgrade).collect()
    })
}

/// The window that has the file, alone or in a project, if there is one: two would
/// overwrite each other.
fn showing(file: &gio::File) -> Option<Rc<Editor>> {
    let mut editors = open_editors().into_iter();
    editors.find(|editor| editor.own_name(file).is_some())
}

struct Editor {
    this: Weak<Self>,
    window: adw::ApplicationWindow,
    title: adw::WindowTitle,
    view: PageView,
    /// The bars above and below, which go away with the whole screen.
    bars: adw::ToolbarView,
    menus: Menus,
    /// In full screen the menus were opened with the keys: the pointer does not hide them.
    in_menus: Cell<bool>,
    /// The line of the caret stays in the middle of the window.
    typewriter: Cell<bool>,
    scroller: gtk::ScrolledWindow,
    /// Says that the file on disk is not the one that was opened.
    banner: adw::Banner,
    status: gtk::Label,
    /// Page and words, at the bottom right.
    counts: gtk::Label,
    /// How large the page is shown, between the buttons that change it.
    zoom_label: gtk::MenuButton,
    counting: Cell<bool>,
    outline: Rc<Outline>,
    /// In its place, the files of a project.
    chapters: Rc<ProjectPanel>,
    /// Over them, the folder that is open.
    folder: folder::Folder,
    spelling: Cell<bool>,
    /// The dictionary in use with its language; without one, none was found.
    speller: RefCell<(String, Option<Rc<Speller>>)>,
    /// The wrong words and the text they were found in.
    misspelled: RefCell<(Vec<Range<usize>>, String)>,
    /// The same for the other files of the book that were on the pages.
    misspelled_elsewhere: RefCell<HashMap<PathBuf, Misspelled>>,
    /// The wrong word the context menu is about.
    clicked_word: RefCell<Option<Range<usize>>>,
    find_bar: FindBar,
    /// The section of the File menu with the last files, and the files in it.
    recent: gio::Menu,
    recent_files: RefCell<Vec<std::path::PathBuf>>,
    code: Rc<CodePanel>,
    /// The code clicked last, until something else is.
    /// Length of the text when the panel last followed it.
    code_length: Cell<usize>,
    clicked_code: RefCell<Option<std::ops::Range<usize>>>,
    /// Where the caret was when the search began.
    search_from: Cell<usize>,
    formats: Vec<(Style, gtk::ToggleButton)>,
    alignments: Vec<(Alignment, gtk::ToggleButton)>,
    bulleted: gtk::ToggleButton,
    numbered: gtk::ToggleButton,
    styles: gtk::DropDown,
    size: gtk::Entry,
    /// The style list is being updated by the program, not by the user.
    updating: Cell<bool>,
    context_menu: gtk::PopoverMenu,
    im: gtk::IMMulticontext,
    document: RefCell<Document>,
    /// The file of the document and its safety copy.
    disk: RefCell<OnDisk>,
    /// The other files of the project.
    book: project::Book,
    jobs: Jobs,
    /// The version and the page of the last preview shown.
    previewed: Cell<(u64, usize)>,
    version: Cell<u64>,
    shown: Cell<u64>,
    failed: Cell<bool>,
    /// Text and placeholder of the last layout request.
    requested: RefCell<(String, Vec<usize>)>,
    pending: RefCell<Vec<Move>>,
    hand: mouse::Hand,
    /// The selection is about to go to the middle button of the mouse.
    offering: Cell<bool>,
    /// Column kept while moving up and down.
    column: Cell<Option<f32>>,
    last_view: RefCell<Option<(std::ops::Range<usize>, f64)>>,
}

/// Opens a window on a file, or on a new document. The window that already has the file
/// comes forward.
pub fn open(app: &adw::Application, file: Option<gio::File>) {
    if let Some(file) = &file
        && let Some(editor) = showing(file)
    {
        editor.come_forward(file);
        return;
    }
    let text = new_document(&document_language());
    open_window(app, file, &text);
}

/// Opens a window with a file or, without one, with a new document.
fn open_window(app: &adw::Application, file: Option<gio::File>, text: &str) {
    let editor = Editor::build(app);
    editor.window.present();
    #[cfg(debug_assertions)]
    editor.connect_snapshot();
    editor.view.grab_focus();
    if let Some(surface) = editor.window.surface() {
        // The window goes to a screen with another density.
        let editor = Rc::downgrade(&editor);
        surface.connect_scale_notify(move |_| {
            if let Some(editor) = editor.upgrade() {
                editor.update_view();
            }
        });
    }
    match file {
        Some(file) if file.path().is_some_and(|path| path.is_dir()) => {
            editor.replace_document(text);
            let folder = file.path().unwrap_or_default();
            glib::spawn_future_local(async move { editor.open_folder(&folder).await });
        }
        Some(file) => editor.load(&file),
        None => editor.replace_document(text),
    }
}

/// What the program keeps for itself.
fn data_folder() -> std::path::PathBuf {
    glib::user_data_dir().join("scrptor")
}

fn recovery_folder() -> std::path::PathBuf {
    data_folder().join("recovery")
}

/// If the program ended badly, offers what was not saved.
pub fn offer_recovery(app: &adw::Application) {
    let found = orphans(&recovery_folder());
    let Some(window) = app.active_window().filter(|_| !found.is_empty()) else {
        return;
    };
    let names: Vec<_> = found
        .iter()
        .map(|orphan| {
            let name = orphan.path.as_ref().and_then(|p| p.file_name());
            name.map_or(tr("untitled"), |n| n.to_string_lossy().into_owned())
        })
        .collect();
    let body = tr_with("recover-body", "names", &names.join(", "));
    let dialog = adw::AlertDialog::new(Some(&tr("recover-title")), Some(&body));
    dialog.add_responses(&[
        ("later", &tr("answer-later")),
        ("delete", &tr("answer-delete")),
        ("recover", &tr("answer-recover")),
    ]);
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    dialog.set_response_appearance("recover", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("recover"));
    dialog.set_close_response("later");
    let app = app.clone();
    glib::spawn_future_local(async move {
        match dialog.choose_future(Some(&window)).await.as_str() {
            "recover" => found.into_iter().for_each(|orphan| recover(&app, orphan)),
            "delete" => found.into_iter().for_each(Orphan::discard),
            _ => {}
        }
    });
}

fn recover(app: &adw::Application, orphan: Orphan) {
    // The file may have been opened again, and nothing done in it yet.
    let file = orphan.path.as_ref().map(gio::File::for_path);
    let open = file.as_ref().and_then(showing);
    let free = |editor: &Rc<Editor>| {
        let own = file.as_ref().and_then(|file| editor.own_name(file));
        own.is_none_or(|path| !editor.is_changed(&path))
    };
    let editor = open.filter(free).unwrap_or_else(|| {
        let editor = Editor::build(app);
        editor.window.present();
        #[cfg(debug_assertions)]
        editor.connect_snapshot();
        editor
    });
    editor.view.grab_focus();
    editor.recover(orphan);
}

fn button(icon: &str, tooltip: &str, action: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .action_name(action)
        .focus_on_click(false)
        .build()
}

/// The names of the paragraph styles in the list, each a little like its style.
fn style_names() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let name = item.item().and_downcast::<gtk::StringObject>();
        let class = match item.position() {
            1 => "title-1",
            2 => "title-2",
            3 => "title-3",
            _ => "body",
        };
        let label = gtk::Label::builder()
            .label(name.map_or_else(String::new, |n| n.string().into()))
            .xalign(0.0)
            .css_classes([class])
            .build();
        item.set_child(Some(&label));
    });
    factory
}

fn style_button(icon: &str, tooltip: &str) -> gtk::ToggleButton {
    gtk::ToggleButton::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .focus_on_click(false)
        .build()
}

impl Editor {
    fn build(app: &adw::Application) -> Rc<Self> {
        let view = PageView::new();
        let scroller = gtk::ScrolledWindow::builder()
            .child(&view)
            .vexpand(true)
            .build();
        if let Some(viewport) = scroller.child().and_downcast::<gtk::Viewport>() {
            viewport.set_scroll_to_focus(false);
        }
        let status = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .margin_start(12)
            .margin_end(12)
            .margin_top(4)
            .margin_bottom(4)
            .css_classes(["caption"])
            .hexpand(true)
            .halign(gtk::Align::Start)
            .build();
        let counts = gtk::Label::builder()
            .margin_end(12)
            .css_classes(["caption", "numeric"])
            .build();
        // What comes after a warning is not one. A screen reader says it aloud.
        let beside = counts.clone();
        status.connect_label_notify(move |status| {
            status.remove_css_class("notice");
            let text = status.text();
            say(status, &text);
            // Where it is cut, all of it is under the pointer; in a narrow window it takes
            // the place of the counts, or there would be nothing of it to read.
            status.set_tooltip_text(Some(&*text).filter(|text| !text.is_empty()));
            let width = status.root().map_or(0, |window| window.width());
            let short = text.chars().count() < 20;
            beside.set_visible(short || width == 0 || width >= 720);
        });
        let bottom = gtk::Box::builder().css_classes(["status"]).build();
        bottom.append(&status);
        bottom.append(&counts);
        let zoom_label = gtk::MenuButton::builder()
            .label("100%")
            .tooltip_text(tr("tip-zoom"))
            .menu_model(&menus::zoom())
            .direction(gtk::ArrowType::Up)
            .focus_on_click(false)
            .width_request(56)
            .css_classes(["flat", "caption", "numeric"])
            .build();
        let zoom = gtk::Box::builder()
            .margin_end(6)
            .css_classes(["zoom"])
            .build();
        let smaller = button("list-remove-symbolic", &tr("tip-zoom-out"), "win.zoom-out");
        let larger = button("list-add-symbolic", &tr("tip-zoom-in"), "win.zoom-in");
        smaller.add_css_class("flat");
        larger.add_css_class("flat");
        zoom.append(&smaller);
        zoom.append(&zoom_label);
        zoom.append(&larger);
        bottom.append(&zoom);
        let formats: Vec<_> = [
            (Style::Bold, "scrptor-bold-symbolic", "tip-bold"),
            (Style::Italic, "scrptor-italic-symbolic", "tip-italic"),
            (
                Style::Underline,
                "scrptor-underline-symbolic",
                "tip-underline",
            ),
            (Style::Strike, "scrptor-strike-symbolic", "tip-strike"),
        ]
        .map(|(style, icon, tip)| (style, style_button(icon, &tr(tip))))
        .into();
        let alignments: Vec<_> = [
            (Alignment::Left, "format-justify-left-symbolic", "tip-left"),
            (
                Alignment::Center,
                "format-justify-center-symbolic",
                "tip-center",
            ),
            (
                Alignment::Right,
                "format-justify-right-symbolic",
                "tip-right",
            ),
            (
                Alignment::Justified,
                "format-justify-fill-symbolic",
                "tip-justified",
            ),
        ]
        .map(|(alignment, icon, tip)| (alignment, style_button(icon, &tr(tip))))
        .into();
        let bulleted = style_button("view-list-bullet-symbolic", &tr("tip-bulleted"));
        let numbered = style_button("view-list-ordered-symbolic", &tr("tip-numbered"));
        let title = adw::WindowTitle::new(&tr("untitled"), "");

        let styles = {
            let names = menus::STYLES.map(tr);
            gtk::DropDown::from_strings(&names.each_ref().map(String::as_str))
        };
        styles.set_tooltip_text(Some(&tr("tip-style")));
        styles.set_list_factory(Some(&style_names()));
        let size = gtk::Entry::builder()
            .width_chars(4)
            .max_width_chars(4)
            .max_length(5)
            .input_purpose(gtk::InputPurpose::Number)
            .tooltip_text(tr("tip-size"))
            .build();
        let sizes = gtk::MenuButton::builder()
            .icon_name("pan-down-symbolic")
            .menu_model(&menus::sizes())
            .tooltip_text(tr("tip-size"))
            .focus_on_click(false)
            .build();
        let size_box = gtk::Box::builder()
            .css_classes(["linked"])
            .valign(gtk::Align::Center)
            .build();
        size_box.append(&size);
        size_box.append(&sizes);
        // Closed without a choice, they leave the keyboard to the page.
        let page = view.downgrade();
        // The focus goes back to the button when all is closed: it is moved after that.
        let give_back = move || {
            let page = page.clone();
            glib::timeout_add_local_once(Duration::from_millis(50), move || {
                if let Some(page) = page.upgrade() {
                    page.grab_focus();
                }
            });
        };
        let mut children = std::iter::successors(styles.first_child(), |c| c.next_sibling());
        if let Some(list) = children.find_map(|c| c.downcast::<gtk::Popover>().ok()) {
            let give_back = give_back.clone();
            list.connect_closed(move |_| give_back());
        }
        let context_menu =
            gtk::PopoverMenu::from_model(Some(&menus::context(None, &menus::Place::default())));
        context_menu.set_has_arrow(false);
        context_menu.set_halign(gtk::Align::Start);
        context_menu.set_parent(&view);

        let header = adw::HeaderBar::builder().title_widget(&title).build();
        let recent = gio::Menu::new();
        let model = menus::bar(&recent);
        let bar = gtk::PopoverMenuBar::from_model(Some(&model));
        menus::give_back_focus(&bar);
        let all_menus = Menus::new(&bar, &model, give_back.clone());
        header.pack_start(&bar);
        header.pack_start(all_menus.button());
        let tools = gtk::Box::builder()
            .css_classes(["toolbar", "tools"])
            .build();
        // In a very narrow window the buttons scroll instead of holding it wide.
        let toolbar = gtk::ScrolledWindow::builder()
            .child(&tools)
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let separator = || gtk::Separator::new(gtk::Orientation::Vertical);
        tools.append(&button("document-new-symbolic", &tr("tip-new"), "win.new"));
        tools.append(&button(
            "document-open-symbolic",
            &tr("tip-open"),
            "win.open",
        ));
        tools.append(&button(
            "document-save-symbolic",
            &tr("tip-save"),
            "win.save",
        ));
        tools.append(&separator());
        tools.append(&button("edit-undo-symbolic", &tr("tip-undo"), "win.undo"));
        tools.append(&button("edit-redo-symbolic", &tr("tip-redo"), "win.redo"));
        tools.append(&separator());
        tools.append(&styles);
        tools.append(&size_box);
        tools.append(&separator());
        for (_, button) in &formats {
            tools.append(button);
        }
        // In a narrow window these go under the others.
        let more = gtk::Box::builder().css_classes(["tools", "more"]).build();
        let fold = separator();
        tools.append(&fold);
        tools.append(&more);
        for (_, button) in &alignments {
            more.append(button);
        }
        let position = gtk::MenuButton::builder()
            .icon_name("scrptor-middle-symbolic")
            .menu_model(&menus::positions())
            .tooltip_text(tr("tip-position"))
            .focus_on_click(false)
            .build();
        more.append(&position);
        more.append(&separator());
        more.append(&bulleted);
        more.append(&numbered);
        more.append(&separator());
        for (icon, tip, action) in [
            ("scrptor-link-symbolic", "tip-link", "win.link"),
            ("scrptor-image-symbolic", "tip-image", "win.image"),
        ] {
            more.append(&button(icon, &tr(tip), action));
        }
        let new_table = Rc::new(RefCell::new(Weak::<Self>::new()));
        let table = {
            let editor = new_table.clone();
            table_grid::button(move |rows, columns, header| {
                if let Some(editor) = editor.borrow().upgrade() {
                    editor.edit(|d| d.insert_table(rows, columns, header, Some("")));
                    editor.view.grab_focus();
                }
            })
        };
        more.append(&table);
        for button in [&sizes, &position, &table, &zoom_label] {
            let give_back = give_back.clone();
            button.connect_active_notify(move |button| {
                if !button.is_active() {
                    give_back();
                }
            });
        }
        for (icon, tip, action) in [
            ("scrptor-note-symbolic", "tip-note", "win.footnote"),
            ("scrptor-formula-symbolic", "tip-formula", "win.formula"),
        ] {
            more.append(&button(icon, &tr(tip), action));
        }
        // The panels and the settings are always in sight, at the end.
        let panel = |icon: &str, tip: &str, action: &str, panel: &gtk::Box| {
            let button = style_button(icon, &tr(tip));
            button.set_action_name(Some(action));
            let shown = panel.bind_property("visible", &button, "active");
            shown.sync_create().build();
            button
        };
        let outline = Rc::new(Outline::new());
        let code = Rc::new(CodePanel::new());
        let ends = gtk::Box::builder()
            .css_classes(["toolbar", "tools"])
            .build();
        ends.append(&panel(
            "scrptor-outline-symbolic",
            "tip-outline",
            "win.outline",
            &outline.root,
        ));
        ends.append(&panel(
            "scrptor-code-symbolic",
            "tip-code",
            "win.code",
            &code.root,
        ));
        ends.append(&button(
            "scrptor-setup-symbolic",
            &tr("tip-setup"),
            "win.setup",
        ));
        toolbar.set_hexpand(true);
        let toolbar = {
            let both = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            both.append(&toolbar);
            both.append(&ends);
            both
        };

        // A line divides the bars from the page.
        let content = adw::ToolbarView::builder()
            .top_bar_style(adw::ToolbarStyle::RaisedBorder)
            .bottom_bar_style(adw::ToolbarStyle::RaisedBorder)
            .build();
        let bars = content.clone();
        content.add_top_bar(&header);
        content.add_top_bar(&toolbar);
        let below = gtk::Box::builder().css_classes(["toolbar"]).build();
        let below_scroller = gtk::ScrolledWindow::builder()
            .child(&below)
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .visible(false)
            .build();
        content.add_top_bar(&below_scroller);
        let find_bar = FindBar::new();
        content.add_top_bar(&find_bar.root);
        let banner = adw::Banner::new("");
        content.add_top_bar(&banner);
        code.connect_pieces();
        let sides = gtk::Paned::builder()
            .start_child(&scroller)
            .end_child(&code.root)
            .resize_end_child(false)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .build();
        let sides = gtk::Paned::builder()
            .start_child(&outline.root)
            .end_child(&sides)
            .resize_start_child(false)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .build();
        content.set_content(Some(&sides));
        content.add_bottom_bar(&bottom);
        let last = remembered::size(&data_folder());
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .default_width(last.map_or(1180, |s| s.width))
            .default_height(last.map_or(900, |s| s.height))
            .maximized(last.is_some_and(|s| s.maximized))
            .content(&content)
            // It is asked for by what changes with the width.
            .width_request(360)
            .height_request(300)
            .build();
        let narrower = |width: f64, unit| {
            let most = adw::BreakpointConditionLengthType::MaxWidth;
            adw::Breakpoint::new(adw::BreakpointCondition::new_length(most, width, unit))
        };
        // Only the last that applies does: the second has what the first does too.
        let narrow = narrower(1080.0, adw::LengthUnit::Sp);
        let small = narrower(f64::from(all_menus.width()), adw::LengthUnit::Px);
        for (point, on) in [&narrow, &small]
            .into_iter()
            .flat_map(|p| [(p, true), (p, false)])
        {
            let place = [below.clone(), tools.clone()];
            let (more, fold, row) = (more.clone(), fold.clone(), below_scroller.clone());
            let menus = (point == &small).then(|| all_menus.clone());
            let change = move |_: &adw::Breakpoint| {
                let [from, to] = match on {
                    true => [&place[1], &place[0]],
                    false => [&place[0], &place[1]],
                };
                from.remove(&more);
                to.append(&more);
                fold.set_visible(!on);
                row.set_visible(on);
                if let Some(menus) = &menus {
                    menus.fold(on);
                }
            };
            match on {
                true => point.connect_apply(change),
                false => point.connect_unapply(change),
            };
        }
        window.add_breakpoint(narrow);
        window.add_breakpoint(small);
        all_menus.connect_letters(&window);

        let chapters = Rc::new(ProjectPanel::new());
        let folder = folder::Folder::new(&outline, &chapters);
        let (jobs, answers) = worker::start();
        let editor = Rc::new_cyclic(|this| Self {
            this: this.clone(),
            window,
            title,
            view,
            bars,
            menus: all_menus,
            in_menus: Cell::new(false),
            typewriter: Cell::new(false),
            scroller,
            banner,
            status,
            counts,
            zoom_label,
            counting: Cell::new(false),
            outline,
            chapters,
            folder,
            spelling: Cell::new(true),
            speller: RefCell::default(),
            misspelled: RefCell::default(),
            misspelled_elsewhere: RefCell::default(),
            clicked_word: RefCell::default(),
            find_bar,
            recent,
            recent_files: RefCell::default(),
            code,
            code_length: Cell::new(0),
            clicked_code: RefCell::default(),
            search_from: Cell::new(0),
            formats,
            alignments,
            bulleted,
            numbered,
            styles,
            size,
            updating: Cell::new(false),
            context_menu,
            im: gtk::IMMulticontext::new(),
            document: RefCell::new(Document::new("")),
            disk: RefCell::new(OnDisk::new(&recovery_folder())),
            book: project::Book::default(),
            jobs,
            previewed: Cell::default(),
            version: Cell::new(0),
            shown: Cell::new(0),
            failed: Cell::new(false),
            requested: RefCell::default(),
            pending: RefCell::default(),
            hand: mouse::Hand::default(),
            offering: Cell::new(false),
            column: Cell::new(None),
            last_view: RefCell::default(),
        });
        new_table.replace(Rc::downgrade(&editor));
        OPEN.with_borrow_mut(|open| open.push(Rc::downgrade(&editor)));
        editor.clone().listen(answers);
        editor.connect_commands();
        editor.show_recent();
        let weak = Rc::downgrade(&editor);
        editor.window.connect_is_active_notify(move |window| {
            // Another window may have opened something.
            if let Some(editor) = weak.upgrade()
                && window.is_active()
            {
                editor.show_recent();
                editor.look_at_file();
            }
            // Included files may have been changed elsewhere, also in this program.
            if let Some(editor) = weak.upgrade()
                && window.is_active()
                && (editor.is_book() || editor.document.borrow().text().contains("include"))
            {
                editor.refresh();
            }
        });
        let weak = Rc::downgrade(&editor);
        editor.outline.list.connect_row_activated(move |_, row| {
            if let Some(editor) = weak.upgrade()
                && let Some(place) = editor.outline.place(row)
            {
                editor.navigate(|d| d.set_caret(place, false));
                editor.view.grab_focus();
            }
        });
        let weak = Rc::downgrade(&editor);
        editor.outline.connect_moved(move |place| {
            if let Some(editor) = weak.upgrade() {
                editor.navigate(|d| d.set_caret(place, false));
            }
        });
        let weak = Rc::downgrade(&editor);
        editor.outline.connect_drag(move |from, before| {
            if let Some(editor) = weak.upgrade() {
                editor.edit(|d| d.carry_section(from, before));
            }
        });
        let weak = Rc::downgrade(&editor);
        editor.outline.connect_menu(move |place| {
            if let Some(editor) = weak.upgrade() {
                editor.navigate(|d| d.set_caret(place, false));
            }
        });
        let weak = Rc::downgrade(&editor);
        editor.window.connect_is_active_notify(move |window| {
            // The session may be about to end: there may be no time for the next copy.
            if let Some(editor) = weak.upgrade()
                && !window.is_active()
            {
                editor.copy_for_safety();
            }
        });
        let weak = Rc::downgrade(&editor);
        editor.banner.connect_button_clicked(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.reload();
            }
        });
        editor.connect_chapters();
        editor.connect_folder();
        editor.connect_contrast();
        editor.connect_words();
        editor.connect_leaving([&bottom, &toolbar, &below]);
        editor.connect_keyboard();
        editor.connect_mouse();
        editor.connect_drop();
        editor.connect_find();
        editor.connect_code();
        editor.connect_window();
        editor.connect_safety_copy();
        editor
    }

    // -------------------------------------------------------------- layout

    fn listen(self: Rc<Self>, answers: async_channel::Receiver<Answer>) {
        let editor = Rc::downgrade(&self);
        glib::spawn_future_local(async move {
            while let Ok(answer) = answers.recv().await {
                let Some(editor) = editor.upgrade() else {
                    return;
                };
                editor.receive(answer);
            }
        });
    }

    fn receive(&self, answer: Answer) {
        match answer {
            Answer::Layout {
                version,
                layout,
                problem,
            } => {
                // Even if older than the text, it is the best view available.
                self.view.set_layout(Some(self.seen_from_here(layout)));
                self.show_misspelled_elsewhere();
                self.shown.set(version);
                self.failed.set(false);
                if version == self.version.get() {
                    if let Some(message) = &problem {
                        self.warn(&tr_with("status-problem", "message", &plain(message)));
                        self.code.show_error(Some(message));
                    } else {
                        self.status.set_text(&self.book.said.take());
                        if self.code.changed().is_none() {
                            self.code.show_error(None);
                        }
                    }
                    self.place_caret(true);
                    self.show_misspelled();
                    for action in self.pending.take() {
                        self.perform(action);
                    }
                } else if version > self.previewed.get().0 {
                    self.keep_caret_close();
                }
                self.update_view();
                self.count();
                if version == self.version.get() {
                    self.leave_what_is_gone();
                }
            }
            Answer::Error { version, message } => {
                if version == self.version.get() {
                    self.failed.set(true);
                    self.view.tell(false);
                    self.pending.borrow_mut().clear();
                    self.warn(&tr_with("status-error", "message", &plain(&message)));
                    self.code.show_error(Some(&message));
                }
            }
            Answer::Quick { version, preview } => {
                // Otherwise something else was written, or the real one is there.
                if version == self.version.get() && !self.is_current() {
                    self.previewed.set((version, preview.page));
                    self.jobs.cover(preview.page);
                    self.view.set_page(preview.page, preview.image);
                    self.view.set_caret(Some(preview.spot), Vec::new());
                    self.show_caret(true);
                }
            }
            Answer::Meanwhile(images) => self.view.fill_pages(images),
            Answer::Pages {
                version,
                keep,
                mut images,
            } => {
                // An older drawing would take away the letters just written.
                let (newer, page) = self.previewed.get();
                if version < newer {
                    images.retain(|(index, _)| *index != page);
                    self.jobs.cover(page);
                }
                self.view.update_pages(&keep, images);
            }
        }
    }

    /// Asks for the layout of the current text.
    fn refresh(&self) {
        let version = self.version.get() + 1;
        self.version.set(version);
        self.note_change();
        self.follow_code();
        let (text, placeholders) = self.document.borrow().layout_text();
        self.requested.replace((text.clone(), placeholders.clone()));
        self.jobs.send(Job::Layout {
            version,
            file: self.part(),
            text,
            placeholders,
            caret: self.document.borrow().caret(),
        });
        self.update_state();
        self.track_code();
    }

    fn is_current(&self) -> bool {
        self.shown.get() == self.version.get()
    }

    fn update_state(&self) {
        self.count();
        let doc = self.document.borrow();
        for (style, button) in &self.formats {
            button.set_active(doc.has_style(*style));
        }
        let alignment = doc.shared_alignment();
        for (value, button) in &self.alignments {
            button.set_active(Some(*value) == alignment);
        }
        let list = doc.shared_list();
        self.bulleted.set_active(list == Some(ListKind::Bulleted));
        self.numbered.set_active(list == Some(ListKind::Numbered));
        let level = doc.shared_level();
        self.updating.set(true);
        self.show_style(level);
        self.updating.set(false);
        self.show_size(&doc);
        if let Some(header) = self
            .window
            .lookup_action("header-row")
            .and_downcast::<gio::SimpleAction>()
        {
            header.set_state(&doc.has_table_header().to_variant());
        }
        let columns = doc.columns().to_string();
        let position = POSITIONS.iter().find(|(_, p)| *p == doc.position());
        let position = position.map_or("", |(name, _)| name).to_owned();
        for (name, now) in [("columns", columns), ("position", position)] {
            if let Some(action) = self
                .window
                .lookup_action(name)
                .and_downcast::<gio::SimpleAction>()
            {
                action.set_state(&now.to_variant());
            }
        }
        if let Some(lines) = self
            .window
            .lookup_action("table-lines")
            .and_downcast::<gio::SimpleAction>()
        {
            let now = doc.table_lines();
            let name = LINES.iter().find(|(_, lines)| Some(*lines) == now);
            lines.set_state(&name.map_or("", |(name, _)| name).to_variant());
        }
        if let Some(placement) = self
            .window
            .lookup_action("placement")
            .and_downcast::<gio::SimpleAction>()
        {
            let place = doc.placement(self.clicked_code.borrow().clone());
            self.allow(&["caption", "placement", "no-figure"], place.is_some());
            placement.set_state(&place.unwrap_or_default().to_variant());
        }
        let selected = doc.selection().is_some();
        self.allow(&["cut", "copy"], selected);
        self.allow(&TABLE_COMMANDS, doc.in_table());
        self.allow(&["open-link"], doc.link().is_some());
        self.allow(&["remove-link"], doc.has_link());
        drop(doc);
        self.show_title();
    }

    /// The style of the selected paragraphs in the list. Deeper titles than those that can
    /// be chosen, and nothing if there are more styles, are one entry more at its end: the
    /// list has no way to show none.
    fn show_style(&self, level: Option<usize>) {
        let known = menus::STYLES.len();
        let Some(names) = self.styles.model().and_downcast::<gtk::StringList>() else {
            return;
        };
        if let Some(level) = level.filter(|level| *level < known) {
            self.styles.set_selected(level as u32);
            names.splice(known as u32, names.n_items() - known as u32, &[]);
            return;
        }
        // As wide as a name, so that the rest of the bar does not move.
        let blank = || "\u{2007}".repeat(tr(menus::STYLES[1]).chars().count());
        let name = level.map_or_else(blank, |level| {
            tr(menus::STYLES[1]).replace('1', &level.to_string())
        });
        if names.string(known as u32).is_none_or(|old| old != name) {
            names.splice(known as u32, names.n_items() - known as u32, &[&name]);
        }
        self.styles.set_selected(known as u32);
    }

    /// Commands that would do nothing here are grey in the menus.
    fn allow(&self, commands: &[&str], possible: bool) {
        for name in commands {
            let action = self.window.lookup_action(name);
            if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
                action.set_enabled(possible);
            }
        }
    }

    /// The size at the caret, unless another one is being typed.
    fn show_size(&self, doc: &Document) {
        if self.size.focus_child().is_none() {
            // One decimal at most: headings have sizes such as 15.399.
            let size = doc.size().map(|size| (size * 10.0).round() / 10.0);
            let text = size.map_or(String::new(), |size| number(&size.to_string()));
            if self.size.text() != text {
                self.size.set_text(&text);
            }
        }
    }

    /// Draws the caret where the current layout says it is.
    fn place_caret(&self, scroll: bool) {
        let Some(layout) = self.view.layout() else {
            return;
        };
        let doc = self.document.borrow();
        let spot = layout
            .map
            .locate(doc.text(), doc.caret(), self.view.caret())
            .or_else(|| layout.map.nearest(doc.text(), doc.caret()));
        self.view.set_caret(spot, doc.selected_ranges());
        let image = doc.selection().and_then(|range| doc.image_width(&range));
        self.view.set_resizable(image.is_some());
        if doc.selection().is_some()
            && let Some(editor) = self.this.upgrade()
        {
            editor.offer_selection();
        }
        drop(doc);
        self.view.tell(true);
        self.show_caret(scroll);
    }

    /// While one writes faster than the page is laid out, the caret stays with the last
    /// letter that is seen.
    fn keep_caret_close(&self) {
        let doc = self.document.borrow();
        let (Some(layout), None) = (self.view.layout(), doc.selection()) else {
            return;
        };
        let Some(text) = layout.text_of(&layout.active()) else {
            return;
        };
        let caret = Range {
            start: doc.caret(),
            end: doc.caret(),
        };
        let place = follow(&[caret], doc.text(), &text);
        let place = place.first().map_or_else(
            || {
                let same = doc.text().bytes().zip(text.bytes());
                let same = same.take_while(|(a, b)| a == b).count();
                text.floor_char_boundary(same)
            },
            |place| place.start,
        );
        let spot = layout.map.locate(&text, place, self.view.caret());
        drop(doc);
        if spot.is_some() {
            self.view.set_caret(spot, Vec::new());
            self.show_caret(true);
        }
    }

    /// Tells the input method where the caret is, and brings it into view.
    fn show_caret(&self, scroll: bool) {
        // What code makes can end far from the pointer that is selecting it: then the page
        // only moves at the edges of the window.
        let scroll = scroll && !self.hand.is_on_object();
        if let Some(rect) = self.view.caret_rect() {
            let area =
                gdk::Rectangle::new(rect.x() as i32, rect.y() as i32, 1, rect.height() as i32);
            self.im.set_cursor_location(&area);
            let adjustment = self.scroller.vadjustment();
            // Before the window has its size, everything seems out of view.
            if scroll && adjustment.page_size() > f64::from(rect.height()) + 96.0 {
                let (top, bottom) = (f64::from(rect.y()), f64::from(rect.y() + rect.height()));
                // Not under the pointer, which would no longer be on the same words.
                if self.typewriter.get() && !self.hand.is_down() {
                    let half = adjustment.page_size() / 2.0;
                    adjustment.set_upper(adjustment.upper().max(top + half));
                    adjustment.set_value((top - half).max(0.0));
                    return;
                }
                // Pages just added are not measured yet: allow for them.
                adjustment.set_upper(adjustment.upper().max(bottom + 48.0));
                // With the first lines, the margin above them too.
                let first = self
                    .view
                    .caret()
                    .is_some_and(|c| c.page == 0 && c.top < 120.0);
                let above = match first && bottom + 48.0 <= adjustment.page_size() {
                    true => 0.0,
                    false => (top - 48.0).max(0.0),
                };
                adjustment.clamp_page(above, bottom + 48.0);
            }
        }
    }

    fn update_view(&self) {
        let adjustment = self.scroller.vadjustment();
        let view = self
            .view
            .set_visible_area(adjustment.value(), adjustment.page_size());
        if self.last_view.borrow().as_ref() != Some(&view) {
            let (pages, scale) = view.clone();
            self.jobs.send(Job::View { pages, scale });
            self.last_view.replace(Some(view));
            self.show_misspelled_elsewhere();
        }
    }

    // -------------------------------------------------------------- editing

    /// Says at the bottom why something was not done, so that it is seen.
    fn warn(&self, message: &str) {
        self.status.set_text(message);
        if !message.is_empty() {
            self.status.add_css_class("notice");
        }
    }

    fn edit(&self, operation: impl FnOnce(&mut Document) -> Result<(), Refusal>) {
        let result = operation(&mut self.document.borrow_mut());
        self.column.set(None);
        match result {
            Ok(()) => self.refresh(),
            Err(refusal) => {
                self.refuse(refusal);
                // A selection may have been removed before the refusal.
                self.after_move();
            }
        }
    }

    /// Says why a command was not done.
    fn refuse(&self, refusal: Refusal) {
        self.warn(&match refusal {
            Refusal::Code => tr("status-is-code"),
            Refusal::Invalid => tr("status-invalid"),
            Refusal::Nothing => String::new(),
            Refusal::List => tr("status-nested-list"),
            Refusal::Title => tr("status-title"),
            Refusal::Columns => tr("status-columns"),
            Refusal::NoColumns => tr("status-no-columns"),
            Refusal::NoNotes => tr("status-no-notes"),
            Refusal::NoPage => tr("status-no-page"),
            Refusal::Merged => tr("status-merged"),
        });
    }

    /// Moves inside the text, without needing the layout.
    fn navigate(&self, movement: impl FnOnce(&mut Document)) {
        movement(&mut self.document.borrow_mut());
        self.column.set(None);
        self.status.set_text("");
        // Code with an error stays until it is right, or the panel is closed.
        if self.code.is_open() && !self.code.is_refused() {
            self.clicked_code.take();
            if self.code.is_whole() && self.code.changed().is_none() {
                let doc = self.document.borrow();
                self.code.load(doc.text(), 0..doc.text().len(), doc.caret());
            } else {
                self.load_code();
            }
        }
        self.after_move();
    }

    /// Shows page, words and headings: soon, but not at each key.
    fn count(&self) {
        if self.counting.replace(true) {
            return;
        }
        let editor = self.this.clone();
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            if let Some(editor) = editor.upgrade() {
                editor.counting.set(false);
                editor.count_now();
            }
        });
    }

    fn count_now(&self) {
        let doc = self.document.borrow();
        let mut words = if doc.selection().is_some() {
            tr_with("count-selected", "count", &doc.words().to_string())
        } else {
            tr_with("count-words", "count", &doc.words().to_string())
        };
        // A document alone is not read twice.
        let more = self.is_book() || doc.text().contains("include");
        let all = more.then(|| self.read_project(|p| (p.files().len() > 1).then(|| p.words())));
        if let Some(all) = all
            .flatten()
            .flatten()
            .filter(|_| doc.selection().is_none())
        {
            let all = tr_with("count-all", "count", &all.to_string());
            words = format!("{words} {all}");
        }
        let page = self
            .view
            .layout()
            .zip(self.view.caret())
            .map(|(layout, caret)| {
                let page = format!("{} / {}", caret.page + 1, layout.document.pages().len());
                tr_with("count-page", "page", &page)
            });
        let parts: Vec<_> = page.into_iter().chain([words]).collect();
        self.counts.set_text(&parts.join(" · "));
        drop(doc);
        self.show_outline();
        self.check_spelling();
    }

    // ------------------------------------------------------------- spelling

    /// Finds the wrong words, once the dictionary is there.
    fn check_spelling(&self) {
        if !self.spelling.get() {
            return;
        }
        let doc = self.document.borrow();
        let language = self.language(&doc);
        if self.speller.borrow().0 != language {
            drop(doc);
            return self.load_dictionary(language);
        }
        let speller = self.speller.borrow().1.clone();
        let mut wrong = speller.map_or(Vec::new(), |speller| doc.misspelled(&speller));
        // The word being written is not finished.
        wrong.retain(|word| word.end != doc.caret());
        self.misspelled.replace((wrong, doc.text().to_owned()));
        drop(doc);
        self.show_misspelled();
        self.show_misspelled_elsewhere();
    }

    /// Reads the dictionary in the background: it can take a while.
    fn load_dictionary(&self, language: String) {
        self.speller.replace((language.clone(), None));
        self.misspelled_elsewhere.take();
        let editor = self.this.clone();
        glib::spawn_future_local(async move {
            let data = glib::user_data_dir().join("scrptor");
            let wanted = language.clone();
            let read = gio::spawn_blocking(move || {
                let (aff, dic) = dictionary(&wanted, &folders(&data, &wanted))?;
                Speller::new(&aff, &dic, &data.join("words.txt")).ok()
            });
            let speller = read.await.ok().flatten().map(Rc::new);
            let Some(editor) = editor.upgrade() else {
                return;
            };
            if editor.speller.borrow().0 == language {
                editor.speller.replace((language, speller));
                editor.check_spelling();
            }
        });
    }

    /// Underlines the wrong words where they are now.
    fn show_misspelled(&self) {
        // The page can still be the one of an older text.
        if self.is_current() {
            let (places, text) = &*self.misspelled.borrow();
            let now = follow(places, text, self.document.borrow().text());
            self.view.set_misspelled(now);
        }
    }

    /// Underlines the wrong words of the other files on the pages in sight. They are looked
    /// for once, until their text changes.
    fn show_misspelled_elsewhere(&self) {
        let speller = self.speller.borrow().1.clone();
        let speller = speller.filter(|_| self.spelling.get());
        let (Some(speller), Some(layout)) = (speller, self.view.layout()) else {
            return self.view.set_misspelled_elsewhere(Vec::new());
        };
        let seen = self.last_view.borrow().as_ref().map(|(p, _)| p.clone());
        let pages = seen.unwrap_or(0..2);
        let mut known = self.misspelled_elsewhere.borrow_mut();
        let mut places = Vec::new();
        for file in layout.others_on(pages.clone()) {
            let before = known.remove(&file);
            if let Some(found) = layout.misspelled(&file, &speller, before) {
                if !found.1.is_empty() {
                    places.extend(layout.marks(&file, &found.1, pages.clone()));
                }
                known.insert(file, found);
            }
        }
        self.view.set_misspelled_elsewhere(places);
    }

    fn toggle_spelling(&self) {
        let on = !self.spelling.get();
        self.spelling.set(on);
        if on {
            self.speller.take();
            self.misspelled.take();
            self.check_spelling();
            let editor = self.this.clone();
            let data = glib::user_data_dir().join("scrptor");
            let language = self.language(&self.document.borrow());
            glib::spawn_future_local(async move {
                let folder = data.join("dictionaries");
                let wanted = language.clone();
                let find = move || dictionary(&wanted, &folders(&data, &wanted)).is_some();
                let found = gio::spawn_blocking(find).await.unwrap_or(false);
                if let Some(editor) = editor.upgrade().filter(|_| !found) {
                    let folder = folder.display().to_string();
                    let title = tr_with("spelling-none", "language", &language);
                    editor.alert(&title, &tr_with("spelling-none-body", "folder", &folder));
                }
            });
        } else {
            self.misspelled.take();
            self.view.set_misspelled(Vec::new());
            self.view.set_misspelled_elsewhere(Vec::new());
        }
        self.status
            .set_text(&tr(if on { "spelling-on" } else { "spelling-off" }));
    }

    /// The wrong word at the caret, and what to write in its place.
    fn suggestions(&self) -> Option<Vec<String>> {
        let doc = self.document.borrow();
        let speller = self
            .speller
            .borrow()
            .1
            .clone()
            .filter(|_| self.spelling.get())?;
        let caret = doc.caret();
        let word = doc
            .misspelled(&speller)
            .into_iter()
            .find(|word| word.start <= caret && caret <= word.end)?;
        let suggestions = speller.suggest(&doc.plain(&word));
        self.clicked_word.replace(Some(word));
        Some(suggestions)
    }

    fn learn_word(&self) {
        let word = self
            .clicked_word
            .take()
            .map(|w| self.document.borrow().plain(&w));
        let speller = self.speller.borrow().1.clone();
        if let (Some(word), Some(speller)) = (word, speller) {
            if let Err(error) = speller.add(&word) {
                self.alert(&tr("spelling-not-kept"), &words(&error));
            }
            self.misspelled_elsewhere.take();
            self.check_spelling();
        }
    }

    fn after_move(&self) {
        // The caret may need a placeholder, or leave one behind; leaving empty bold
        // text also changes the document.
        let wanted = self.document.borrow().layout_text();
        if *self.requested.borrow() != wanted {
            self.refresh();
        } else {
            self.update_state();
            self.track_code();
            if self.is_current() {
                self.place_caret(true);
            }
        }
    }

    fn request(&self, action: Move) {
        // Without a layout of this text, the last one still tells where things are.
        if self.is_current() || self.failed.get() {
            self.perform(action);
        } else {
            self.pending.borrow_mut().push(action);
        }
    }

    fn perform(&self, action: Move) {
        let Some(layout) = self.view.layout() else {
            return;
        };
        if let Move::Point {
            x,
            y,
            extend: false,
            ..
        }
        | Move::Beside {
            x,
            y,
            extend: false,
            ..
        } = action
            && let Some((page, px, py)) = self.view.page_at(x, y)
        {
            let hit = layout.hit(self.document.borrow().text(), page, px, py);
            if let Some((file, _)) = hit.filter(|(file, _)| *file != layout.active()) {
                if self.activate(&file) {
                    self.request(action);
                }
                return;
            }
        }
        let mut doc = self.document.borrow_mut();
        let mut message = String::new();
        let mut elsewhere = None;
        let mut opening = false;
        let mut column = None;
        match action {
            Move::Point {
                x,
                y,
                extend,
                clicks,
            } => {
                let Some((page, px, py)) = self.view.page_at(x, y) else {
                    return;
                };
                let to = extend.then(|| {
                    let object = |code: &std::ops::Range<usize>| doc.is_object(code);
                    layout.map.reached(doc.text(), page, (px, py), object)
                });
                // From what was clicked, all of it, if the selection still starts there.
                let from = self
                    .hand
                    .pressed()
                    .filter(|from| doc.anchor() == from.start || doc.anchor() == from.end);
                let from = from.unwrap_or(doc.anchor()..doc.anchor());
                // On the text of another file the selection stops at the edge of this one.
                let hit = match &to {
                    Some(Some(to)) if to.is_empty() => Some(Hit::Text(to.start)),
                    _ => layout.map.hit(doc.text(), page, px, py),
                };
                match hit {
                    _ if to.as_ref().is_some_and(|to| {
                        to.as_ref()
                            .is_none_or(|to| !to.is_empty() || !from.is_empty())
                    }) =>
                    {
                        if let Some(to) = to.flatten() {
                            self.hand.on_object.set(!to.is_empty());
                            doc.select_between(&from, &to);
                        }
                    }
                    Some(Hit::Text(offset)) => {
                        self.hand.on_object.set(false);
                        // Under a table that ends the document there is no text yet.
                        let last = page + 1 == layout.document.pages().len();
                        let bottom = layout.map.cells(page).iter().map(|c| c.bottom);
                        let below = last && py > bottom.fold(0.0, f32::max) + 8.0;
                        let under = doc.after_last_block().filter(|_| below);
                        let offset = under.unwrap_or(offset);
                        // Remember where the click was: the text may be on more pages.
                        let near = scrptor::map::Spot {
                            page,
                            x: px,
                            top: py,
                            bottom: py,
                        };
                        self.view.set_caret(Some(near), Vec::new());
                        doc.set_caret(offset, extend);
                        match clicks {
                            2 => doc.select_word(),
                            3 => doc.select_paragraph(),
                            _ => {}
                        }
                    }
                    Some(Hit::Code(range)) => {
                        let code = doc.text().get(range.clone()).unwrap_or_default();
                        let code: String = code.chars().take(120).collect();
                        message = tr_with("status-code", "code", &code.replace('\n', " "));
                        self.clicked_code.replace(Some(range.clone()));
                        // What is seen on the page can be deleted, moved and replaced.
                        doc.select_object(&range);
                        self.hand.press_on(range);
                        opening = clicks == 2;
                    }
                    Some(Hit::File(path)) => {
                        drop(doc);
                        self.status.set_text(&tr_with("status-file", "file", &path));
                        return;
                    }
                    None => {}
                }
            }
            Move::Beside {
                x,
                y,
                extend,
                clicks,
            } => {
                let Some(line) = self.line_beside(&doc, x, y) else {
                    return;
                };
                self.hand.on_object.set(false);
                let from = doc.anchor()..doc.anchor();
                match clicks {
                    _ if extend => doc.select_between(&from, &line),
                    1 => doc.select_between(&line, &line),
                    2 => {
                        doc.set_caret(line.start, false);
                        doc.select_paragraph();
                    }
                    _ => doc.select_all(),
                }
            }
            Move::Vertical {
                down,
                screen,
                extend,
            } => {
                let Some(mut spot) = self.view.caret() else {
                    return;
                };
                let x = self.column.get().unwrap_or(spot.x);
                column = Some(x);
                let height = |spot| self.view.rect_of(spot).map_or(0.0, |r| f64::from(r.y()));
                let start = height(spot);
                let adjustment = self.scroller.vadjustment();
                let far = 0.85 * adjustment.page_size();
                let enough = |at: &Spot| !screen || (height(*at) - start).abs() >= far;
                let from = (spot, x);
                let reached = Self::travel(&layout, doc.text(), from, (down, extend), enough);
                let mut target = match reached {
                    Some(Reached::Here(next, at)) => {
                        spot = at;
                        Some(next)
                    }
                    Some(Reached::Elsewhere(file, next, at)) => {
                        spot = at;
                        elsewhere = Some((file, next, at));
                        None
                    }
                    None => None,
                };
                if screen {
                    // The caret stays where it was in the window: the pages go under it.
                    adjustment.set_value(adjustment.value() + height(spot) - start);
                }
                if let Some((file, next, at)) = elsewhere {
                    drop(doc);
                    self.go_to(&file, next, Some(at));
                    self.column.set(column);
                    return;
                }
                if target.is_none() && down && doc.in_table() {
                    target = doc.after_last_block();
                }
                let first = !down && !screen && target.is_none();
                if let Some(above) = doc.before_first_block().filter(|_| first) {
                    doc.set_caret(above, extend);
                }
                if let Some(target) = target {
                    self.view.set_caret(Some(spot), Vec::new());
                    doc.set_caret(target, extend);
                }
            }
            Move::Edge { end, extend } => {
                let Some(spot) = self.view.caret() else {
                    return;
                };
                let part = doc.text_around();
                if let Some(target) = layout.map.line_edge(doc.text(), spot, end, &part) {
                    if end {
                        doc.move_to_line_end(target, extend);
                    } else {
                        doc.set_caret(target, extend);
                    }
                }
            }
        }
        drop(doc);
        self.column.set(column);
        self.status.set_text(&message);
        if message.is_empty() {
            self.clicked_code.take();
        } else if opening {
            let code = self.clicked_code.borrow().clone();
            let width = code.and_then(|c| self.document.borrow().image_width(&c));
            // An image has its own window; its code is still in the menu.
            let action = if width.is_some() {
                "win.image"
            } else {
                "win.code"
            };
            let _ = self.view.activate_action(action, None);
        } else if self.code.is_open() && !self.code.is_refused() {
            self.load_code();
        }
        self.after_move();
    }

    // ---------------------------------------------------------------- input

    fn connect_keyboard(self: &Rc<Self>) {
        self.im.set_client_widget(Some(&self.view));
        let editor = Rc::downgrade(self);
        self.im.connect_commit(move |_, text| {
            if let Some(editor) = editor.upgrade() {
                editor.edit(|d| {
                    d.insert(text)?;
                    d.read_signs(text);
                    Ok(())
                });
            }
        });

        let focus = gtk::EventControllerFocus::new();
        let im = self.im.clone();
        focus.connect_enter(move |_| im.focus_in());
        let im = self.im.clone();
        focus.connect_leave(move |_| im.focus_out());
        self.view.add_controller(focus);

        let keys = gtk::EventControllerKey::new();
        keys.set_im_context(Some(&self.im));
        let editor = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, state| {
            let Some(editor) = editor.upgrade() else {
                return glib::Propagation::Proceed;
            };
            editor.key(key, state)
        });
        // The menu is a child of the page: its keys would also be typed in the text.
        let typing = keys.clone();
        self.context_menu
            .connect_map(move |_| typing.set_im_context(gtk::IMContext::NONE));
        let (typing, im) = (keys.clone(), self.im.clone());
        self.context_menu
            .connect_unmap(move |_| typing.set_im_context(Some(&im)));
        self.view.add_controller(keys);

        let editor = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(600), move || match editor.upgrade() {
            Some(editor) => {
                let blinks = gtk::Settings::default().is_none_or(|s| s.is_gtk_cursor_blink());
                editor.view.blink(blinks);
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
    }

    fn key(&self, key: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        if self.context_menu.is_mapped() {
            return glib::Propagation::Proceed;
        }
        if key == gdk::Key::Escape && self.window.is_fullscreen() {
            self.window.unfullscreen();
            return glib::Propagation::Stop;
        }
        let extend = state.contains(gdk::ModifierType::SHIFT_MASK);
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
        match key {
            gdk::Key::Return | gdk::Key::KP_Enter if extend => self.edit(Document::line_break),
            gdk::Key::Return | gdk::Key::KP_Enter => self.edit(Document::enter),
            gdk::Key::Tab | gdk::Key::ISO_Left_Tab if !ctrl => {
                let forward = key == gdk::Key::Tab && !extend;
                self.edit(|d| {
                    if d.in_table() && d.list_kind().is_none() {
                        d.next_cell(!forward)
                    } else if d.list_kind().is_some() {
                        d.change_level(forward)
                    } else {
                        d.tab(!forward)
                    }
                });
            }
            gdk::Key::Escape if self.document.borrow().in_footnote() => {
                self.edit(Document::footnote);
            }
            gdk::Key::Menu => self.open_menu_at_caret(),
            gdk::Key::F10 if extend => self.open_menu_at_caret(),
            // Not to the button that closes the panel, which comes first.
            gdk::Key::F6 if !extend && self.folder.focus() => {}
            gdk::Key::F6 if !extend && (self.chapters.focus() || self.outline.focus()) => {}
            gdk::Key::F10 if self.window.is_fullscreen() => self.show_menus(),
            gdk::Key::BackSpace if ctrl => self.edit(|d| d.delete_word(false)),
            gdk::Key::Delete | gdk::Key::KP_Delete if ctrl => self.edit(|d| d.delete_word(true)),
            gdk::Key::BackSpace => self.edit(Document::backspace),
            gdk::Key::Delete | gdk::Key::KP_Delete => self.edit(Document::delete_forward),
            gdk::Key::Left if ctrl => self.go_beside(false, extend, Document::move_word),
            gdk::Key::Right if ctrl => self.go_beside(true, extend, Document::move_word),
            gdk::Key::Left => self.go_beside(false, extend, Document::move_by),
            gdk::Key::Right => self.go_beside(true, extend, Document::move_by),
            gdk::Key::Home if ctrl => self.go_to_edge(false, extend),
            gdk::Key::End if ctrl => self.go_to_edge(true, extend),
            gdk::Key::Home => self.request(Move::Edge { end: false, extend }),
            gdk::Key::End => self.request(Move::Edge { end: true, extend }),
            gdk::Key::Up if ctrl => self.go_beside(false, extend, Document::move_paragraph),
            gdk::Key::Down if ctrl => self.go_beside(true, extend, Document::move_paragraph),
            gdk::Key::Up => self.request(Move::Vertical {
                down: false,
                screen: false,
                extend,
            }),
            gdk::Key::Down => self.request(Move::Vertical {
                down: true,
                screen: false,
                extend,
            }),
            gdk::Key::Page_Up => self.request(Move::Vertical {
                down: false,
                screen: true,
                extend,
            }),
            gdk::Key::Page_Down => self.request(Move::Vertical {
                down: true,
                screen: true,
                extend,
            }),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    /// The same menu from the keyboard.
    fn open_menu_at_caret(&self) {
        if let Some(rect) = self.view.caret_rect() {
            self.open_context_menu(
                f64::from(rect.x()),
                f64::from(rect.y() + rect.height() / 2.0),
                true,
            );
        }
    }

    /// The menu at a point. With the mouse the caret goes there; from the keyboard it is
    /// already in its place, and so is the selection.
    fn open_context_menu(&self, x: f64, y: f64, by_keys: bool) {
        self.view.grab_focus();
        if !by_keys && self.is_current() && !self.is_near_selected(x, y) {
            self.perform(Move::Point {
                x,
                y,
                extend: false,
                clicks: 1,
            });
        }
        let suggestions = self.suggestions();
        let place = {
            let doc = self.document.borrow();
            menus::Place {
                link: doc.link().is_some(),
                table: doc.in_table(),
                figure: doc.placement(self.clicked_code.borrow().clone()).is_some(),
            }
        };
        let menu = menus::context(suggestions.as_deref(), &place);
        self.context_menu.set_menu_model(Some(&menu));
        self.context_menu
            .set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        self.context_menu.popup();
        if !self.context_menu.is_mapped() {
            // The desktop may refuse it, for example if the key is already up.
            self.context_menu.popdown();
        }
    }

    /// Whether the menu at this point is about the selected text: also between two of its
    /// lines, or beside them.
    fn is_near_selected(&self, x: f64, y: f64) -> bool {
        if self.is_selected(x, y) {
            return true;
        }
        let doc = self.document.borrow();
        let (Some(layout), Some((page, x, y))) = (self.view.layout(), self.view.page_at(x, y))
        else {
            return false;
        };
        let Some(Hit::Text(at)) = layout.map.hit(doc.text(), page, x, y) else {
            return false;
        };
        doc.selected_ranges().iter().any(|range| {
            let lines = layout.map.highlight(page, range);
            let top = lines.iter().map(|c| c.top).reduce(f32::min);
            let bottom = lines.iter().map(|c| c.bottom).reduce(f32::max);
            // Up to half of the space between two lines.
            let more = lines.first().map_or(0.0, |c| 0.3 * (c.bottom - c.top));
            let beside =
                top.is_some_and(|top| top - more <= y) && bottom.is_some_and(|b| y <= b + more);
            beside && range.start <= at && at <= range.end
        })
    }

    /// Whether the point is on the selected text.
    fn is_selected(&self, x: f64, y: f64) -> bool {
        let doc = self.document.borrow();
        let (Some(layout), Some((page, x, y))) = (self.view.layout(), self.view.page_at(x, y))
        else {
            return false;
        };
        let ranges = doc.selected_ranges();
        ranges
            .iter()
            .flat_map(|range| layout.map.highlight(page, range))
            .any(|c| c.x0 <= x && x <= c.x1 && c.top <= y && y <= c.bottom)
    }

    /// If the keyboard is on a text field, the command is for it and not for the page.
    /// What the document took from the code panel is undone in the document: only what
    /// it refused is still of the panel.
    fn leaves_code(&self) -> bool {
        if !self.code.view.has_focus() {
            return false;
        }
        self.apply_code();
        self.code.changed().is_none()
    }

    fn in_field(&self, action: &str) -> bool {
        let focus = gtk::prelude::GtkWindowExt::focus(&self.window);
        let field = focus.filter(|w| w.is::<gtk::Text>() || w.is::<gtk::TextView>());
        match field {
            Some(field) => {
                let _ = field.activate_action(action, None);
                true
            }
            None => false,
        }
    }

    fn copy(&self, copied: Copied) {
        let html = format!(
            "<meta charset=\"utf-8\">{}",
            scrptor::html::from_typst(&copied.typst)
        );
        let both = gdk::ContentProvider::new_union(&[
            gdk::ContentProvider::for_bytes(HTML, &glib::Bytes::from_owned(html)),
            gdk::ContentProvider::for_value(&copied.plain.to_value()),
        ]);
        if self.view.clipboard().set_content(Some(&both)).is_err() {
            self.view.clipboard().set_text(&copied.plain);
        }
        COPIED.with(|c| c.replace(Some(copied)));
    }

    /// What another program copied with its formats.
    async fn copied_html(&self) -> Option<String> {
        let clipboard = self.view.clipboard();
        if !clipboard.formats().contain_mime_type(HTML) {
            return None;
        }
        let priority = glib::Priority::DEFAULT;
        let (stream, _) = clipboard.read_future(&[HTML], priority).await.ok()?;
        let mut bytes = Vec::new();
        loop {
            let part = stream.read_bytes_future(1 << 16, priority).await.ok()?;
            if part.is_empty() {
                break;
            }
            bytes.extend_from_slice(&part);
        }
        // Some programs write it in UTF-16.
        let encoding = match &bytes[..] {
            [0xfe, 0xff, ..] => encoding_rs::UTF_16BE,
            [0xff, 0xfe, ..] | [_, 0, _, 0, ..] => encoding_rs::UTF_16LE,
            _ => encoding_rs::UTF_8,
        };
        let text = encoding.decode(&bytes).0;
        Some(text.trim_end_matches('\0').to_owned())
    }

    async fn paste(&self, formatted: bool) {
        let clipboard = self.view.clipboard();
        let formats = clipboard.formats();
        let text = clipboard.read_text_future().await.ok().flatten();
        let text = text.unwrap_or_default();
        // With an image a browser gives the HTML that shows it, where there are no words.
        if text.trim().is_empty()
            && formats.contains_type(gdk::Texture::static_type())
            && self
                .copied_html()
                .await
                .is_none_or(|html| scrptor::html::to_typst(&html).is_none())
        {
            match clipboard.read_texture_future().await {
                Ok(Some(texture)) => self.paste_image(texture).await,
                Ok(None) => {}
                Err(error) => self.alert(&tr("image-failed"), error.message()),
            }
            return;
        }
        let own = COPIED
            .with(|c| c.borrow().clone())
            .filter(|c| c.plain == text.as_str());
        let html = match formatted && own.is_none() {
            true => self.copied_html().await,
            false => None,
        };
        self.edit(|d| match (&own, &html) {
            (Some(copied), _) if formatted => d.paste(copied),
            (_, Some(html)) => d.paste_html(html, &text),
            _ => d.paste_plain(&text),
        });
    }

    fn connect_commands(self: &Rc<Self>) {
        let add = |name: &str, run: fn(&Rc<Self>)| {
            let action = gio::SimpleAction::new(name, None);
            let editor = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(editor) = editor.upgrade() {
                    run(&editor);
                }
            });
            self.window.add_action(&action);
        };
        add("new", |e| {
            if let Some(app) = e.window.application().and_downcast::<adw::Application>() {
                open(&app, None);
            }
        });
        add("manual", |e| {
            let e = e.clone();
            glib::spawn_future_local(async move {
                let launcher = gtk::UriLauncher::new(&crate::help::manual());
                if let Err(error) = launcher.launch_future(Some(&e.window)).await {
                    e.alert(&tr("link-failed"), error.message());
                }
            });
        });
        add("shortcuts", |e| {
            if let Some(app) = e.window.application() {
                e.show_help(crate::help::shortcuts(&app).upcast_ref());
            }
        });
        add("about", |e| e.show_help(crate::help::about().upcast_ref()));
        add("template", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.choose_template().await });
        });
        add("open", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.choose_and_open().await });
        });
        add("open-folder", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.choose_folder().await });
        });
        add("close-folder", |e| e.close_folder());
        add("go-to-file", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.go_to_file().await });
        });
        let recent = gio::SimpleAction::new("open-recent", Some(glib::VariantTy::STRING));
        let editor = Rc::downgrade(self);
        recent.connect_activate(move |_, path| {
            let path = path.and_then(|p| p.str().map(str::to_owned));
            if let (Some(editor), Some(path)) = (editor.upgrade(), path) {
                glib::spawn_future_local(async move { editor.open_recent(path).await });
            }
        });
        self.window.add_action(&recent);
        add("clear-recent", |e| {
            remembered::forget_files(&data_folder());
            e.show_recent();
        });
        add("save", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.save(false).await });
        });
        add("save-as", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.save(true).await });
        });
        add("setup", |e| e.open_setup());
        add("link", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.edit_link().await });
        });
        add("remove-link", |e| e.edit(Document::remove_link));
        add("open-link", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.open_link().await });
        });
        add("table", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.new_table().await });
        });
        add("row-above", |e| e.change_table(TableChange::RowAbove));
        add("row-below", |e| e.change_table(TableChange::RowBelow));
        add("column-before", |e| {
            e.change_table(TableChange::ColumnBefore)
        });
        add("column-after", |e| e.change_table(TableChange::ColumnAfter));
        add("delete-row", |e| e.change_table(TableChange::DeleteRow));
        add("delete-column", |e| {
            e.change_table(TableChange::DeleteColumn)
        });
        add("merge", |e| e.change_table(TableChange::Merge));
        add("split", |e| e.change_table(TableChange::Split));
        add("column-width", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.edit_column_width().await });
        });
        let columns = gio::SimpleAction::new("align-column", Some(glib::VariantTy::STRING));
        let editor = Rc::downgrade(self);
        columns.connect_activate(move |_, alignment| {
            if let Some(editor) = editor.upgrade()
                && let Some(alignment) = alignment.and_then(|a| a.str())
            {
                editor.in_table(|d| d.align_columns(alignment));
            }
        });
        self.window.add_action(&columns);
        for (name, change) in [
            ("columns", set_columns as fn(&mut Document, &str) -> _),
            ("position", set_position),
        ] {
            let kind = Some(glib::VariantTy::STRING);
            let action = gio::SimpleAction::new_stateful(name, kind, &"".to_variant());
            let editor = Rc::downgrade(self);
            action.connect_activate(move |_, wanted| {
                if let Some(editor) = editor.upgrade()
                    && let Some(wanted) = wanted.and_then(|w| w.str())
                {
                    editor.edit(|d| change(d, wanted));
                    if name == "columns" && editor.document.borrow().columns() > 1 {
                        editor.status.set_text(&tr("status-column-break"));
                    } else if name == "columns" && editor.document.borrow().columns() == ACROSS {
                        editor.status.set_text(&tr("status-across"));
                    }
                }
            });
            self.window.add_action(&action);
        }
        let header = gio::SimpleAction::new_stateful("header-row", None, &false.to_variant());
        let editor = Rc::downgrade(self);
        header.connect_activate(move |_, _| {
            if let Some(editor) = editor.upgrade() {
                editor.in_table(|d| d.set_table_header(!d.has_table_header()));
            }
        });
        self.window.add_action(&header);
        let lines = gio::SimpleAction::new_stateful(
            "table-lines",
            Some(glib::VariantTy::STRING),
            &"".to_variant(),
        );
        let editor = Rc::downgrade(self);
        lines.connect_activate(move |_, lines| {
            if let Some(editor) = editor.upgrade()
                && let Some(lines) = lines.and_then(|a| a.str())
                && let Some((_, lines)) = LINES.iter().find(|(name, _)| *name == lines)
            {
                editor.in_table(|d| d.set_table_lines(*lines));
            }
        });
        self.window.add_action(&lines);
        let color = gio::SimpleAction::new("cell-color", Some(glib::VariantTy::STRING));
        let editor = Rc::downgrade(self);
        color.connect_activate(move |_, color| {
            if let Some(editor) = editor.upgrade()
                && let Some(color) = color.and_then(|a| a.str())
            {
                match color {
                    "none" => editor.in_table(|d| d.set_cell_color(None)),
                    "other" => {
                        glib::spawn_future_local(async move { editor.choose_cell_color().await });
                    }
                    _ => editor.in_table(|d| d.set_cell_color(Some(color))),
                }
            }
        });
        self.window.add_action(&color);
        add("delete-table", |e| e.change_table(TableChange::DeleteTable));
        add("image", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.choose_image().await });
        });
        add("reference", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.choose_place().await });
        });
        add("chapter-add", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.add_chapter().await });
        });
        add("chapter-rename", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.rename_chapter().await });
        });
        add("chapter-up", |e| e.move_chapter(true));
        add("chapter-down", |e| e.move_chapter(false));
        add("chapter-away", |e| e.take_chapter_away());
        add("package", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.add_package().await });
        });
        add("citation", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.choose_citation().await });
        });
        add("spelling", |e| e.toggle_spelling());
        add("learn", |e| e.learn_word());
        let correct = gio::SimpleAction::new("correct", Some(glib::VariantTy::STRING));
        let editor = Rc::downgrade(self);
        correct.connect_activate(move |_, word| {
            if let Some(editor) = editor.upgrade()
                && let Some(word) = word.and_then(glib::Variant::get::<String>)
                && let Some(range) = editor.clicked_word.take()
            {
                editor.edit(|d| d.correct(&range, &word));
            }
        });
        self.window.add_action(&correct);
        let typewriter = gio::SimpleAction::new_stateful("typewriter", None, &false.to_variant());
        let editor = Rc::downgrade(self);
        typewriter.connect_activate(move |action, _| {
            if let Some(editor) = editor.upgrade() {
                let on = !editor.typewriter.get();
                editor.typewriter.set(on);
                action.set_state(&on.to_variant());
                editor.show_caret(true);
            }
        });
        self.window.add_action(&typewriter);
        add("fullscreen", |e| match e.window.is_fullscreen() {
            true => e.window.unfullscreen(),
            false => e.window.fullscreen(),
        });
        let editor = Rc::downgrade(self);
        self.window.connect_fullscreened_notify(move |window| {
            if let Some(editor) = editor.upgrade() {
                editor.bars.set_reveal_top_bars(!window.is_fullscreen());
                editor.bars.set_reveal_bottom_bars(!window.is_fullscreen());
            }
        });
        // With the whole screen they come back when the pointer goes to the top.
        let motion = gtk::EventControllerMotion::new();
        motion.set_propagation_phase(gtk::PropagationPhase::Capture);
        let editor = Rc::downgrade(self);
        motion.connect_motion(move |_, _, y| {
            if let Some(editor) = editor.upgrade()
                && editor.window.is_fullscreen()
            {
                let shown = editor.bars.reveals_top_bars();
                let height = f64::from(editor.bars.top_bar_height());
                let find = editor.find_bar.root.reveals_child();
                let near = y < 4.0 || shown && y < height + 24.0;
                editor
                    .bars
                    .set_reveal_top_bars(find || near || editor.in_menus.get());
            }
        });
        self.window.add_controller(motion);
        add("list-start", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.choose_list_start().await });
        });
        add("outline", |e| {
            let open = !e.outline.root.is_visible();
            e.outline.root.set_visible(open);
            e.count_now();
            if !open {
                e.view.grab_focus();
            }
        });
        add("formula", |e| e.new_formula(false));
        add("formula-alone", |e| e.new_formula(true));
        add("footnote", |e| e.edit(Document::footnote));
        add("quote", |e| e.edit(Document::toggle_quote));
        add("page-break", |e| {
            e.edit(|d| d.insert_block("#pagebreak()"));
        });
        add("contents", |e| e.edit(|d| d.insert_block("#outline()")));
        add("tables-list", |e| e.insert_list("list-of-tables", "table"));
        add("figures-list", |e| {
            e.insert_list("list-of-figures", "image")
        });
        add("caption", |e| e.change_figure(Document::caption));
        let placement = gio::SimpleAction::new_stateful(
            "placement",
            Some(glib::VariantTy::STRING),
            &"none".to_variant(),
        );
        let editor = Rc::downgrade(self);
        placement.connect_activate(move |_, place| {
            if let Some(editor) = editor.upgrade()
                && let Some(place) = place.and_then(|p| p.get::<String>())
            {
                editor.change_figure(|d, code| d.set_placement(code, &place));
            }
        });
        self.window.add_action(&placement);
        add("no-figure", |e| e.change_figure(Document::leave_figure));
        add("code", |e| {
            if e.code.is_open() && e.code.view.has_focus() {
                e.close_code();
            } else {
                e.open_code();
            }
        });
        add("code-close", |e| e.close_code());
        add("find", |e| e.open_find(false));
        add("replace", |e| e.open_find(true));
        add("find-next", |e| e.find_next(false));
        add("find-previous", |e| e.find_next(true));
        add("find-close", |e| e.close_find());
        add("replace-one", |e| {
            let (query, new) = (e.find_bar.query(), e.find_bar.replace.text());
            let replaced = e.document.borrow_mut().replace(&query, &new);
            if replaced.is_ok() {
                e.refresh();
            }
            e.find_next(false);
        });
        add("replace-all", |e| {
            let (query, new) = (e.find_bar.query(), e.find_bar.replace.text());
            if let Some((count, files)) = e.replace_in_all(&query, &new) {
                e.find_bar.count.set_text("");
                let text = tr_with("status-replaced", "count", &count.to_string());
                let files = tr_with("status-replaced-files", "count", &files.to_string());
                let said = format!("{text} {files}");
                e.status.set_text(&said);
                if count > 0 {
                    e.book.said.replace(said);
                }
                return;
            }
            let replaced = e.document.borrow_mut().replace_all(&query, &new);
            e.refresh();
            let count = replaced.unwrap_or(0).to_string();
            e.find_bar.count.set_text("");
            e.status
                .set_text(&tr_with("status-replaced", "count", &count));
        });
        add("export", |e| {
            let e = e.clone();
            glib::spawn_future_local(async move { e.export(false).await });
        });
        add("export-part", |e| {
            let e = e.clone();
            glib::spawn_future_local(async move { e.export(true).await });
        });
        let alone = gio::SimpleAction::new_stateful("alone", None, &false.to_variant());
        let editor = Rc::downgrade(self);
        alone.connect_activate(move |_, _| {
            if let Some(editor) = editor.upgrade() {
                glib::spawn_future_local(async move { editor.toggle_alone().await });
            }
        });
        self.window.add_action(&alone);
        add("print", |e| {
            let e = e.clone();
            glib::spawn_future_local(async move { e.print().await });
        });
        add("undo", |e| {
            if !e.leaves_code() && e.in_field("text.undo") {
                return;
            }
            e.undo();
        });
        add("redo", |e| {
            if !e.leaves_code() && e.in_field("text.redo") {
                return;
            }
            e.redo();
        });
        add("raw", |e| e.edit(Document::toggle_raw));
        add("raw-block", |e| e.edit(Document::raw_block));
        add("bold", |e| e.edit(|d| d.toggle(Style::Bold)));
        add("italic", |e| e.edit(|d| d.toggle(Style::Italic)));
        add("underline", |e| e.edit(|d| d.toggle(Style::Underline)));
        add("highlight", |e| e.edit(|d| d.toggle(Style::Highlight)));
        add("small-caps", |e| e.edit(|d| d.toggle(Style::SmallCaps)));
        add("case", |e| e.edit(Document::change_case));
        add("hard-space", |e| e.edit(Document::hard_space));
        add("rule", |e| e.edit(Document::insert_rule));
        add("symbols", |e| {
            let editor = Rc::downgrade(e);
            symbols::dialog(move |sign| {
                if let Some(editor) = editor.upgrade() {
                    editor.edit(|d| d.insert(sign));
                    editor.view.grab_focus();
                }
            })
            .present(Some(&e.window));
        });
        add("strike", |e| e.edit(|d| d.toggle(Style::Strike)));
        add("superscript", |e| e.edit(|d| d.toggle(Style::Superscript)));
        add("subscript", |e| e.edit(|d| d.toggle(Style::Subscript)));
        add("character", |e| {
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.edit_character().await });
        });
        add("column-break", |e| e.edit(Document::column_break));
        add("left", |e| e.edit(|d| d.set_alignment(Alignment::Left)));
        add("center", |e| e.edit(|d| d.set_alignment(Alignment::Center)));
        add("section-up", |e| e.edit(|d| d.move_section(false)));
        add("section-down", |e| e.edit(|d| d.move_section(true)));
        add("section-deeper", |e| e.edit(|d| d.shift_section(true)));
        add("section-back", |e| e.edit(|d| d.shift_section(false)));
        // In the panel of a book the same keys are for its files.
        add("move-up", |e| match e.chapters.has_keys() {
            true => e.move_chapter(true),
            false => e.edit(|d| d.move_block(false)),
        });
        add("move-down", |e| match e.chapters.has_keys() {
            true => e.move_chapter(false),
            false => e.edit(|d| d.move_block(true)),
        });
        add("duplicate-block", |e| e.edit(Document::duplicate_block));
        add("join-paragraphs", |e| e.edit(Document::join_paragraphs));
        add("sort", |e| e.edit(|d| d.sort(false)));
        add("sort-down", |e| e.edit(|d| d.sort(true)));
        add("delete-block", |e| e.edit(Document::delete_block));
        add("right", |e| e.edit(|d| d.set_alignment(Alignment::Right)));
        add("justified", |e| {
            e.edit(|d| d.set_alignment(Alignment::Justified));
        });
        add("copy-format", |e| {
            let format = e.document.borrow().format();
            FORMAT.with(|f| f.replace(Some(format)));
            e.status.set_text(&tr("status-format"));
        });
        add("paste-format", |e| {
            let format = FORMAT.with(|f| f.borrow().clone());
            if let Some(format) = format {
                e.edit(|d| d.set_format(&format));
            }
        });
        add("clear-styles", |e| e.edit(Document::clear_styles));
        add("copy", |e| {
            if e.in_field("clipboard.copy") {
                return;
            }
            let copied = e.document.borrow().copy();
            if let Some(copied) = copied {
                e.copy(copied);
            }
        });
        add("cut", |e| {
            if e.in_field("clipboard.cut") {
                return;
            }
            e.edit(|d| d.cut().map(|copied| e.copy(copied)));
        });
        add("paste", |e| {
            if e.in_field("clipboard.paste") {
                return;
            }
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.paste(true).await });
        });
        add("paste-plain", |e| {
            if e.in_field("clipboard.paste") {
                return;
            }
            let editor = e.clone();
            glib::spawn_future_local(async move { editor.paste(false).await });
        });
        let heading = gio::SimpleAction::new("heading", Some(glib::VariantTy::INT32));
        let editor = Rc::downgrade(self);
        heading.connect_activate(move |_, level| {
            if let Some(editor) = editor.upgrade()
                && let Some(level) = level.and_then(|l| l.get::<i32>())
            {
                editor.edit(|d| d.set_heading(level.max(0) as usize));
            }
        });
        self.window.add_action(&heading);
        let editor = Rc::downgrade(self);
        self.styles.connect_selected_notify(move |list| {
            if let Some(editor) = editor.upgrade()
                && !editor.updating.get()
                && (list.selected() as usize) < menus::STYLES.len()
            {
                let level = list.selected() as usize;
                editor.edit(|d| d.set_heading(level));
                editor.view.grab_focus();
            }
        });
        let size = gio::SimpleAction::new("size", Some(glib::VariantTy::DOUBLE));
        let editor = Rc::downgrade(self);
        size.connect_activate(move |_, size| {
            if let Some(editor) = editor.upgrade()
                && let Some(size) = size.and_then(|s| s.get::<f64>())
            {
                editor.edit(|d| d.set_size(size));
                editor.view.grab_focus();
            }
        });
        self.window.add_action(&size);
        let editor = Rc::downgrade(self);
        self.size.connect_activate(move |entry| {
            let Some(editor) = editor.upgrade() else {
                return;
            };
            let size = entry.text().trim().replace(',', ".").parse::<f64>();
            editor.view.grab_focus();
            if let Ok(size) = size
                && (1.0..=400.0).contains(&size)
            {
                editor.edit(|d| d.set_size(size));
            }
            editor.show_size(&editor.document.borrow());
        });
        let leave = gtk::EventControllerKey::new();
        leave.set_propagation_phase(gtk::PropagationPhase::Capture);
        let editor = Rc::downgrade(self);
        leave.connect_key_pressed(move |_, key, _, _| match editor.upgrade() {
            Some(editor) if key == gdk::Key::Escape => {
                editor.view.grab_focus();
                editor.show_size(&editor.document.borrow());
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        self.size.add_controller(leave);
        // A click takes the whole number: what is typed replaces it.
        let focus = gtk::EventControllerFocus::new();
        let entry = self.size.downgrade();
        focus.connect_enter(move |_| {
            let entry = entry.clone();
            glib::timeout_add_local_once(Duration::from_millis(50), move || {
                if let Some(entry) = entry.upgrade() {
                    entry.select_region(0, -1);
                }
            });
        });
        // What was typed and not confirmed does not stay there.
        let editor = Rc::downgrade(self);
        focus.connect_leave(move |_| {
            let editor = editor.clone();
            glib::idle_add_local_once(move || {
                if let Some(editor) = editor.upgrade() {
                    editor.show_size(&editor.document.borrow());
                }
            });
        });
        self.size.add_controller(focus);
        add("select-all", |e| {
            if !e.in_field("selection.select-all") {
                e.navigate(Document::select_all);
            }
        });
        add("zoom-in", |e| e.zoom(1.1));
        add("zoom-reset", |e| e.zoom(1.0 / e.view.zoom()));
        add("zoom-out", |e| e.zoom(1.0 / 1.1));
        add("zoom-width", |e| {
            if let Some(zoom) = e.view.zoom_for_width(e.scroller.width()) {
                e.zoom(zoom / e.view.zoom());
            }
        });
        let zoom = gio::SimpleAction::new("zoom", Some(glib::VariantTy::INT32));
        let editor = Rc::downgrade(self);
        zoom.connect_activate(move |_, percent| {
            let percent = percent.and_then(|p| p.get::<i32>());
            if let (Some(e), Some(percent)) = (editor.upgrade(), percent) {
                e.zoom(f64::from(percent) / 100.0 / e.view.zoom());
            }
        });
        self.window.add_action(&zoom);
        add("bulleted", |e| {
            e.edit(|d| d.toggle_list(ListKind::Bulleted))
        });
        add("numbered", |e| {
            e.edit(|d| d.toggle_list(ListKind::Numbered))
        });
        add("deeper", |e| e.edit(|d| d.change_level(true)));
        add("shallower", |e| e.edit(|d| d.change_level(false)));
        for (button, action) in [
            (&self.formats[0].1, "win.bold"),
            (&self.formats[1].1, "win.italic"),
            (&self.formats[2].1, "win.underline"),
            (&self.formats[3].1, "win.strike"),
            (&self.alignments[0].1, "win.left"),
            (&self.alignments[1].1, "win.center"),
            (&self.alignments[2].1, "win.right"),
            (&self.alignments[3].1, "win.justified"),
            (&self.bulleted, "win.bulleted"),
            (&self.numbered, "win.numbered"),
        ] {
            button.connect_clicked(move |b| {
                let _ = b.activate_action(action, None);
            });
        }
    }

    // ------------------------------------------ references, citations, formulas

    async fn choose_place(&self) {
        let of_all = self.read_project(scrptor::project::Project::places);
        let of_all = of_all.filter(|_| self.is_book());
        let files: Vec<_> = of_all
            .iter()
            .flatten()
            .map(|(file, _)| file.clone())
            .collect();
        let places: Vec<_> = match of_all {
            Some(all) => all.into_iter().map(|(_, place)| place).collect(),
            None => {
                let mut places = self.document.borrow().places();
                places.retain(scrptor::references::Place::is_reachable);
                places
            }
        };
        if places.is_empty() {
            return self.alert(&tr("place-none"), &tr("place-none-body"));
        }
        let items: Vec<_> = places
            .iter()
            .enumerate()
            .map(|(index, place)| {
                let mut kind = tr(match place.kind {
                    PlaceKind::Heading => "place-heading",
                    PlaceKind::Figure => "place-figure",
                    PlaceKind::Table => "place-table",
                });
                if let Some(file) = files.get(index) {
                    kind = format!("{kind} · {}", self.short(file));
                }
                if place.text.is_empty() {
                    (kind, String::new())
                } else {
                    (place.text.clone(), kind)
                }
            })
            .collect();
        if let Some(index) =
            pick(&self.window, &tr("place-title"), &items, &tr("pick-insert")).await
        {
            match files
                .get(index)
                .filter(|file| Some(*file) != self.active().as_ref())
            {
                Some(file) => self.refer_to(file, &places[index]),
                None => self.edit(|d| d.insert_reference(&places[index])),
            }
        }
        self.view.grab_focus();
    }

    async fn choose_citation(&self) {
        if self.is_book() {
            return self.cite_in_book().await;
        }
        let Some(document) = self.need_file("citation-save-body").await else {
            return;
        };
        let known = self.document.borrow().bibliography();
        let is_new = known.is_none();
        let path = match known {
            Some(path) => path,
            None => match self.choose_bibliography(&document).await {
                Some(path) => path,
                None => return,
            },
        };
        let folder = document.parent().unwrap_or(std::path::Path::new("."));
        let entries = match read_bibliography(&folder.join(path.trim_start_matches('/'))) {
            Ok(entries) => entries,
            Err(error) => return self.alert(&tr("citation-failed"), &plain(&error)),
        };
        let items: Vec<_> = entries
            .iter()
            .map(|e| (e.title.clone(), format!("{} [{}]", e.about, e.key)))
            .collect();
        if let Some(index) = pick(
            &self.window,
            &tr("citation-title"),
            &items,
            &tr("pick-insert"),
        )
        .await
        {
            let group = self.document.borrow_mut().start_group();
            if is_new {
                self.edit(|d| d.add_bibliography(&path));
            }
            self.edit(|d| d.insert_citation(&entries[index].key));
            self.document.borrow_mut().end_group(group);
        }
        self.view.grab_focus();
    }

    /// Asks for the file of the bibliography, copied next to the document if needed.
    async fn choose_bibliography(&self, document: &std::path::Path) -> Option<String> {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&tr("citation-type")));
        for extension in ["bib", "yml", "yaml"] {
            filter.add_suffix(extension);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title(tr("citation-file"))
            .filters(&filters)
            .build();
        dialog.set_initial_folder(document.parent().map(gio::File::for_path).as_ref());
        let file = dialog.open_future(Some(&self.window)).await.ok()?;
        match images::link(document, &file.path()?, "") {
            Ok(path) => Some(path),
            Err(error) => {
                self.alert(&tr("citation-failed"), &words(&error));
                None
            }
        }
    }

    /// Adds a formula and opens it in the panel: the page is its preview.
    fn new_formula(&self, alone: bool) {
        let mut formula = None;
        self.edit(|d| d.insert_formula(alone).map(|range| formula = Some(range)));
        if let Some(range) = formula {
            self.clicked_code.replace(Some(range));
            self.open_code();
            self.code.select_inside();
        }
    }

    // --------------------------------------------------------------- tables

    async fn new_table(&self) {
        let rows = adw::SpinRow::with_range(1.0, 200.0, 1.0);
        setup::enter_applies(&rows);
        rows.set_title(&tr("table-rows"));
        rows.set_value(3.0);
        let columns = adw::SpinRow::with_range(1.0, 30.0, 1.0);
        setup::enter_applies(&columns);
        columns.set_title(&tr("table-columns"));
        columns.set_value(3.0);
        let header = adw::SwitchRow::builder().title(tr("table-header")).build();
        header.set_subtitle(&tr("table-header-use"));
        let group = adw::PreferencesGroup::new();
        group.add(&columns);
        group.add(&rows);
        group.add(&header);
        let figure = adw::SwitchRow::builder()
            .title(tr("table-figure"))
            .subtitle(tr("table-figure-use"))
            .active(true)
            .build();
        group.add(&figure);
        let caption = adw::EntryRow::builder()
            .title(tr("image-caption"))
            .activates_default(true)
            .build();
        group.add(&caption);
        figure
            .bind_property("active", &caption, "sensitive")
            .sync_create()
            .build();
        let dialog = adw::AlertDialog::new(Some(&tr("table-new")), None);
        dialog.set_extra_child(Some(&group));
        dialog.add_responses(&[
            ("cancel", &tr("answer-cancel")),
            ("apply", &tr("table-insert")),
        ]);
        dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("apply"));
        dialog.set_close_response("cancel");
        dialog.set_focus(Some(&columns));
        if dialog.choose_future(Some(&self.window)).await == "apply" {
            rows.update();
            columns.update();
            let size = (rows.value() as usize, columns.value() as usize);
            let text = caption.text();
            let caption = figure.is_active().then_some(text.as_str());
            self.edit(|d| d.insert_table(size.0, size.1, header.is_active(), caption));
        }
        self.view.grab_focus();
    }

    /// A command on the figure clicked last or, without one, on the one of the caret.
    fn change_figure(
        &self,
        change: impl FnOnce(&mut Document, Option<std::ops::Range<usize>>) -> Result<(), Refusal>,
    ) {
        let clicked = self.clicked_code.take();
        let mut done = Ok(());
        self.edit(|d| {
            done = change(d, clicked);
            done
        });
        if done == Err(Refusal::Nothing) {
            self.warn(&tr("figure-none"));
        }
        self.view.grab_focus();
    }

    /// The list of the figures of a kind, with the title in the language of the document.
    fn insert_list(&self, title: &str, kind: &str) {
        let language = self.language(&self.document.borrow());
        let title = tr_in(&language, title);
        let code = format!("#outline(title: [{title}], target: figure.where(kind: {kind}))");
        self.edit(|d| d.insert_block(&code));
    }

    fn change_table(&self, change: TableChange) {
        self.in_table(|d| d.change_table(change));
    }

    fn in_table(&self, change: impl FnOnce(&mut Document) -> Result<(), Refusal>) {
        if self.document.borrow().in_table() {
            self.edit(change);
        } else {
            self.warn(&tr("table-none"));
        }
    }

    async fn choose_list_start(&self) {
        let Some(now) = self.document.borrow().list_start() else {
            self.warn(&tr("list-none"));
            return;
        };
        let number = adw::SpinRow::with_range(0.0, 9999.0, 1.0);
        setup::enter_applies(&number);
        number.set_title(&tr("list-first"));
        number.set_value(now as f64);
        let group = adw::PreferencesGroup::new();
        group.add(&number);
        let dialog = adw::AlertDialog::new(Some(&tr("list-title")), None);
        dialog.set_extra_child(Some(&group));
        dialog.add_responses(&[
            ("cancel", &tr("answer-cancel")),
            ("apply", &tr("link-apply")),
        ]);
        dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("apply"));
        dialog.set_close_response("cancel");
        dialog.set_focus(Some(&number));
        if dialog.choose_future(Some(&self.window)).await == "apply" {
            number.update();
            self.edit(|d| d.set_list_start(number.value() as usize));
        }
        self.view.grab_focus();
    }

    async fn choose_cell_color(&self) {
        if !self.document.borrow().in_table() {
            self.warn(&tr("table-none"));
            return;
        }
        let now = self.document.borrow().cell_color();
        let now = now.and_then(|code| {
            let color = code.strip_prefix("rgb(\"")?.strip_suffix("\")")?;
            gdk::RGBA::parse(color).ok()
        });
        let dialog = gtk::ColorDialog::builder().with_alpha(false).build();
        let choice = dialog.choose_rgba_future(Some(&self.window), now.as_ref());
        if let Ok(color) = choice.await {
            self.edit(|d| d.set_cell_color(Some(&setup::hex(&color))));
        }
        self.view.grab_focus();
    }

    async fn edit_column_width(&self) {
        let Some(now) = self.document.borrow().column_width() else {
            self.warn(&tr("table-none"));
            return;
        };
        let fixed = now
            .strip_suffix("cm")
            .map(|n| n.parse::<f64>())
            .or_else(|| {
                let millimetres = now.strip_suffix("mm")?.parse::<f64>();
                Some(millimetres.map(|n| n / 10.0))
            });
        let fixed = fixed.and_then(Result::ok);
        let labels = [tr("width-share"), tr("width-words"), tr("width-fixed")];
        let labels: Vec<_> = labels.iter().map(String::as_str).collect();
        let kind = adw::ComboRow::builder()
            .title(tr("width-kind"))
            .model(&gtk::StringList::new(&labels))
            .build();
        kind.set_selected(match &*now {
            _ if fixed.is_some() => 2,
            "auto" => 1,
            _ => 0,
        });
        let size = adw::SpinRow::with_range(0.5, 100.0, 0.5);
        setup::enter_applies(&size);
        size.set_digits(1);
        size.set_title(&tr("width-centimetres"));
        size.set_value(fixed.unwrap_or(3.0));
        kind.bind_property("selected", &size, "sensitive")
            .transform_to(|_, selected: u32| Some(selected == 2))
            .sync_create()
            .build();
        let group = adw::PreferencesGroup::new();
        group.add(&kind);
        group.add(&size);
        let dialog = adw::AlertDialog::new(Some(&tr("width-title")), None);
        dialog.set_extra_child(Some(&group));
        dialog.add_responses(&[
            ("cancel", &tr("answer-cancel")),
            ("apply", &tr("link-apply")),
        ]);
        dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("apply"));
        dialog.set_close_response("cancel");
        if dialog.choose_future(Some(&self.window)).await == "apply" {
            size.update();
            let width = match kind.selected() {
                0 => "1fr".to_owned(),
                1 => "auto".to_owned(),
                _ => format!("{}cm", (size.value() * 10.0).round() / 10.0),
            };
            self.edit(|d| d.set_column_width(&width));
        }
        self.view.grab_focus();
    }

    // --------------------------------------------------------------- images

    /// Inserts an image from a file, or changes the one clicked last.
    async fn choose_image(&self) {
        // Or the one that was selected with the arrows.
        let clicked = self.clicked_code.borrow().clone();
        let clicked = clicked.or_else(|| self.document.borrow().selection());
        // Not in the condition below: the document would stay borrowed while waiting.
        let width = clicked
            .as_ref()
            .and_then(|code| self.document.borrow().image_width(code));
        if let (Some(code), Some(width)) = (clicked, width) {
            return self.resize_image(code, width).await;
        }
        let Some(document) = self.need_file("image-save-body").await else {
            return;
        };
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&tr("image-type")));
        for extension in images::EXTENSIONS {
            filter.add_suffix(extension);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title(tr("image-new"))
            .filters(&filters)
            .build();
        dialog.set_initial_folder(document.parent().map(gio::File::for_path).as_ref());
        if let Ok(file) = dialog.open_future(Some(&self.window)).await
            && let Some(path) = file.path()
        {
            self.insert_image(&path).await;
        }
    }

    /// The path of the document. Images and bibliographies are relative to it: without
    /// one, it is asked, and the label `why` says the reason.
    async fn need_file(&self, why: &str) -> Option<std::path::PathBuf> {
        let path = |e: &Self| e.disk.borrow().path();
        if path(self).is_none() {
            let dialog = adw::AlertDialog::new(Some(&tr("save-first-title")), Some(&tr(why)));
            dialog.add_responses(&[
                ("cancel", &tr("answer-cancel")),
                ("save", &tr("answer-save")),
            ]);
            dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("save"));
            dialog.set_close_response("cancel");
            if dialog.choose_future(Some(&self.window)).await != "save" || !self.save(true).await {
                return None;
            }
        }
        path(self)
    }

    async fn insert_image(&self, image: &std::path::Path) {
        let Some(document) = self.need_file("image-save-body").await else {
            return;
        };
        let caption = adw::EntryRow::builder()
            .title(tr("image-caption"))
            .activates_default(true)
            .build();
        let Some(width) = self.ask_width("image-new", 80.0, Some(&caption)).await else {
            return;
        };
        let main = self.main();
        let book = main.as_deref().and_then(Path::parent);
        let known = book.and_then(|book| images::in_book(book, &document, image));
        let path = known.map_or_else(|| images::link(&document, image, images::FOLDER), Ok);
        match path {
            Ok(path) => self.edit(|d| d.insert_image(&path, width, &caption.text())),
            Err(error) => self.alert(&tr("image-failed"), &words(&error)),
        }
    }

    /// An image from the clipboard, for example a screenshot.
    async fn paste_image(&self, texture: gdk::Texture) {
        let Some(document) = self.need_file("image-save-body").await else {
            return;
        };
        match images::store(
            &document,
            images::FOLDER,
            "image.png",
            &texture.save_to_png_bytes(),
        ) {
            Ok(path) => self.edit(|d| d.insert_image(&path, 80.0, "")),
            Err(error) => self.alert(&tr("image-failed"), &words(&error)),
        }
    }

    async fn resize_image(&self, code: std::ops::Range<usize>, width: Option<f64>) {
        let answer = self.ask_width("image-change", width.unwrap_or(100.0), None);
        if let Some(width) = answer.await {
            self.edit(|d| d.set_image_width(&code, width));
        }
    }

    async fn ask_width(
        &self,
        title: &str,
        width: f64,
        caption: Option<&adw::EntryRow>,
    ) -> Option<f64> {
        let rows = adw::PreferencesGroup::new();
        if let Some(caption) = caption {
            rows.add(caption);
        }
        let row = adw::SpinRow::with_range(5.0, 100.0, 5.0);
        setup::enter_applies(&row);
        row.set_title(&tr("image-width"));
        row.set_value(width);
        rows.add(&row);
        let dialog = adw::AlertDialog::new(Some(&tr(title)), None);
        dialog.set_extra_child(Some(&rows));
        dialog.add_responses(&[
            ("cancel", &tr("answer-cancel")),
            (
                "apply",
                &tr(caption.map_or("link-apply", |_| "table-insert")),
            ),
        ]);
        dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("apply"));
        dialog.set_close_response("cancel");
        match caption {
            Some(caption) => dialog.set_focus(Some(caption)),
            None => dialog.set_focus(Some(&row)),
        }
        let answer = dialog.choose_future(Some(&self.window)).await;
        self.view.grab_focus();
        // A number just typed counts even without Enter.
        row.update();
        (answer == "apply").then(|| row.value())
    }

    /// Images dropped on the page are inserted where they fall; documents are opened.
    fn connect_drop(self: &Rc<Self>) {
        let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let editor = Rc::downgrade(self);
        target.connect_drop(move |_, value, x, y| {
            let (Some(editor), Ok(files)) = (editor.upgrade(), value.get::<gdk::FileList>()) else {
                return false;
            };
            let paths: Vec<_> = files.files().iter().filter_map(gio::File::path).collect();
            let (pictures, others): (Vec<_>, Vec<_>) =
                paths.into_iter().partition(|p| images::is_image(p));
            for path in others
                .iter()
                .filter(|p| p.extension().is_some_and(|e| e == "typ"))
            {
                if let Some(app) = editor.window.application().and_downcast() {
                    open(&app, Some(gio::File::for_path(path)));
                }
            }
            if !pictures.is_empty() {
                if editor.is_current() {
                    editor.perform(Move::Point {
                        x,
                        y,
                        extend: false,
                        clicks: 1,
                    });
                }
                glib::spawn_future_local(async move {
                    for path in pictures {
                        editor.insert_image(&path).await;
                    }
                });
            }
            true
        });
        self.view.add_controller(target);
    }

    // ---------------------------------------------------------------- links

    async fn edit_link(&self) {
        let (link, selected) = {
            let doc = self.document.borrow();
            // More paragraphs cannot be shown in a line: they become a link as they are.
            let words = doc.selection().and_then(|_| doc.copy()).map(|c| c.plain);
            (doc.link(), words)
        };
        let is_new = link.is_none();
        let address = link.and_then(|l| l.address).unwrap_or_default();
        let rows = adw::PreferencesGroup::new();
        let text = adw::EntryRow::builder().title(tr("link-text")).build();
        let shown = selected.as_ref().is_none_or(|words| !words.contains('\n'));
        if shown {
            text.set_text(selected.as_deref().unwrap_or_default());
        }
        if is_new && shown {
            rows.add(&text);
        }
        let target = adw::EntryRow::builder()
            .title(tr("link-address"))
            .text(address)
            .activates_default(true)
            .build();
        rows.add(&target);
        let title = if is_new { "link-new" } else { "link-change" };
        let dialog = adw::AlertDialog::new(Some(&tr(title)), None);
        dialog.set_extra_child(Some(&rows));
        dialog.add_response("cancel", &tr("answer-cancel"));
        if !is_new {
            dialog.add_response("remove", &tr("link-remove"));
        }
        let apply = if is_new { "table-insert" } else { "link-apply" };
        dialog.add_response("apply", &tr(apply));
        dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("apply"));
        dialog.set_close_response("cancel");
        // Enter goes from the text to the address, if this is still to be written.
        text.connect_entry_activated({
            let (dialog, target) = (dialog.downgrade(), target.clone());
            move |_| match dialog.upgrade() {
                Some(_) if target.text().is_empty() => _ = target.grab_focus(),
                Some(dialog) => {
                    dialog.set_close_response("apply");
                    dialog.close();
                }
                None => {}
            }
        });
        let first = if is_new && selected.is_none() {
            &text
        } else {
            &target
        };
        dialog.set_focus(Some(first));
        match dialog.choose_future(Some(&self.window)).await.as_str() {
            "apply" => self.edit(|d| d.set_link(&target.text(), &text.text())),
            "remove" => self.edit(Document::remove_link),
            _ => {}
        }
        self.view.grab_focus();
    }

    async fn open_link(&self) {
        let link = self.document.borrow().link();
        let Some(address) = link.and_then(|l| l.address) else {
            self.warn(&tr("link-none"));
            return;
        };
        // The document can be of someone else: only web pages and mail open at once.
        let known = glib::Uri::peek_scheme(&address)
            .is_some_and(|s| ["http", "https", "mailto"].contains(&s.as_str()));
        if !known {
            let body = tr_with("link-ask-body", "address", &address);
            let dialog = adw::AlertDialog::new(Some(&tr("link-ask-title")), Some(&body));
            dialog.add_responses(&[
                ("cancel", &tr("answer-cancel")),
                ("open", &tr("answer-open")),
            ]);
            dialog.set_default_response(Some("cancel"));
            dialog.set_close_response("cancel");
            if dialog.choose_future(Some(&self.window)).await != "open" {
                return;
            }
        }
        let launcher = gtk::UriLauncher::new(&address);
        if let Err(error) = launcher.launch_future(Some(&self.window)).await {
            self.alert(&tr("link-failed"), error.message());
        }
    }

    // ----------------------------------------------------------------- code

    fn connect_code(self: &Rc<Self>) {
        let editor = Rc::downgrade(self);
        let last = Rc::new(Cell::new(0));
        self.code.view.buffer().connect_changed(move |_| {
            // Wait for a pause: half written code is seldom valid.
            last.set(last.get() + 1);
            let (editor, last, this) = (editor.clone(), last.clone(), last.get());
            glib::timeout_add_local_once(Duration::from_millis(250), move || {
                if let Some(editor) = editor.upgrade()
                    && last.get() == this
                {
                    editor.apply_code();
                }
            });
        });
        let editor = Rc::downgrade(self);
        self.code
            .view
            .buffer()
            .connect_cursor_position_notify(move |_| {
                if let Some(editor) = editor.upgrade()
                    && editor.code.view.has_focus()
                    // While something is being changed it waits for the end.
                    && editor.document.try_borrow_mut().is_ok()
                {
                    editor.track_code();
                }
            });
        let editor = Rc::downgrade(self);
        self.code.wider.connect_clicked(move |_| {
            if let Some(editor) = editor.upgrade() {
                editor.apply_code();
                if editor.code.is_refused() {
                    return;
                }
                let doc = editor.document.borrow();
                let range = doc.code_outside(&editor.code.range());
                let range = range.unwrap_or(0..doc.text().len());
                editor.code.load(doc.text(), range, doc.caret());
                drop(doc);
                editor.code.view.grab_focus();
            }
        });
        let keys = gtk::EventControllerKey::new();
        let editor = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| match editor.upgrade() {
            Some(editor) if key == gdk::Key::Escape => {
                editor.close_code();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        self.code.root.add_controller(keys);
        // Enter ends a formula, as a word; Shift+Enter goes on in a new line.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let editor = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, held| match editor.upgrade() {
            Some(editor)
                if matches!(key, gdk::Key::Return | gdk::Key::KP_Enter)
                    && !held.contains(gdk::ModifierType::SHIFT_MASK)
                    && editor.code.is_formula() =>
            {
                editor.close_formula();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        self.code.view.add_controller(keys);
    }

    /// Opens the panel on the code clicked last or on the one around the caret; if
    /// there is none, on the whole document.
    fn open_code(&self) {
        self.code.root.set_visible(true);
        self.load_code();
        self.code.view.grab_focus();
        self.track_code();
    }

    fn load_code(&self) {
        self.apply_code();
        let doc = self.document.borrow();
        let clicked = self.clicked_code.borrow().clone();
        let range = match clicked {
            Some(code) => doc.code_at(code.start).or(Some(code)),
            None => doc.code_at(doc.caret()),
        };
        let range = range.unwrap_or(0..doc.text().len());
        self.code.load(doc.text(), range, doc.caret());
    }

    /// Goes on writing after the formula, unless what is in the panel does not work.
    fn close_formula(&self) {
        self.apply_code();
        if self.code.changed().is_some() {
            return;
        }
        let end = self.code.range().end;
        self.document.borrow_mut().set_caret(end, false);
        self.close_code();
        self.update_view();
    }

    fn close_code(&self) {
        self.apply_code();
        self.code.root.set_visible(false);
        self.view.grab_focus();
        if self.code.forgive() {
            self.update_state();
        }
    }

    /// Puts in the document what was written in the panel.
    fn apply_code(&self) {
        // A movement can change the text too, when it leaves empty bold for example: the
        // panel must be on its code before writing there.
        self.follow_code();
        let Some(new) = self.code.changed() else {
            // What was refused has been taken away by hand.
            if self.code.forgive() {
                self.update_state();
            }
            return;
        };
        let range = self.code.range();
        let refused = self.code.is_refused();
        let result = self.document.borrow_mut().replace_code(&range, &new);
        match result {
            Ok(range) => {
                self.clicked_code.take();
                self.code.accepted(new, range);
                self.code_length.set(self.document.borrow().text().len());
                self.refresh();
                self.track_code();
            }
            Err(message) => {
                self.code.refuse(&message);
                if !refused {
                    self.update_state();
                }
            }
        }
    }

    /// Whether something would be lost by leaving the document as it is.
    fn is_unsaved(&self) -> bool {
        !self.unsaved().is_empty() || self.code.is_refused()
    }

    /// Whether the text of the active file is not on disk, because it changed or because its file went away.
    fn is_modified(&self) -> bool {
        self.document.borrow().is_modified() || self.disk.borrow().is_gone()
    }

    /// Keeps the panel on the same code while the document changes.
    fn follow_code(&self) {
        let doc = self.document.borrow();
        let length = self.code_length.replace(doc.text().len());
        if self.code.is_open() && !self.code.follow(length, doc.text()) {
            let start = self.code.range().start.min(doc.text().len());
            let range = (!self.code.is_whole())
                .then_some(start)
                .and_then(|start| doc.code_at(start))
                .unwrap_or(0..doc.text().len());
            self.code.load(doc.text(), range, doc.caret());
        }
    }

    /// Shows in the panel the code of the paragraph with the caret.
    fn track_code(&self) {
        if !self.code.is_open() {
            return;
        }
        self.follow_code();
        if self.code.changed().is_some() {
            return;
        }
        let doc = self.document.borrow();
        if self.code.view.has_focus() {
            self.code.track(&doc.block_at(self.code.caret()), None);
            return;
        }
        let range = self.code.range();
        let caret = doc.caret();
        if self.clicked_code.borrow().is_none() && (caret < range.start || range.end < caret) {
            self.code.load(doc.text(), 0..doc.text().len(), caret);
        }
        self.code.track(&doc.block_at(caret), Some(caret));
    }

    // --------------------------------------------------------------- search

    fn connect_find(self: &Rc<Self>) {
        let bar = &self.find_bar;
        let on = |action: fn(&Self)| {
            let editor = Rc::downgrade(self);
            move || {
                if let Some(editor) = editor.upgrade() {
                    action(&editor);
                }
            }
        };
        let changed = on(Self::search_again);
        bar.find.connect_search_changed(move |_| changed());
        for toggle in [&bar.case, &bar.words, &bar.here] {
            let changed = on(Self::search_again);
            toggle.connect_toggled(move |_| changed());
        }
        let next = on(|e| e.find_next(false));
        bar.find.connect_activate(move |_| next());
        let close = on(Self::close_find);
        bar.find.connect_stop_search(move |_| close());
        bar.replace.connect_activate(|entry| {
            let _ = entry.activate_action("win.replace-one", None);
        });
        let keys = gtk::EventControllerKey::new();
        let close = on(Self::close_find);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            close();
            glib::Propagation::Stop
        });
        bar.root.add_controller(keys);
    }

    fn open_find(&self, replacing: bool) {
        let selected = {
            let doc = self.document.borrow();
            self.search_from
                .set(doc.selection().map_or(doc.caret(), |s| s.start));
            doc.copy().map(|c| c.plain).filter(|t| !t.contains('\n'))
        };
        self.book.search_file.replace(self.active());
        self.bars.set_reveal_top_bars(true);
        self.find_bar.open(replacing, selected.as_deref());
    }

    fn close_find(&self) {
        self.find_bar.root.set_reveal_child(false);
        self.bars.set_reveal_top_bars(!self.window.is_fullscreen());
        self.view.grab_focus();
    }

    /// What to look for has changed: search from where the search began.
    fn search_again(&self) {
        if !self.find_bar.root.reveals_child() {
            return;
        }
        let file = self.book.search_file.borrow().clone();
        if let Some(file) = file {
            self.activate(&file);
        }
        self.navigate(|d| d.set_caret(self.search_from.get(), false));
        self.find_next(false);
    }

    fn find_next(&self, back: bool) {
        let query = self.find_bar.query();
        if query.text.is_empty() {
            self.find_bar.count.set_text("");
            self.find_bar.find.remove_css_class("error");
            return;
        }
        let found = self.find_in_all(&query, back).unwrap_or_else(|| {
            let mut found = None;
            self.navigate(|d| found = d.find_next(&query, back));
            found
        });
        let text = match found {
            Some((index, count)) => format!("{} / {count}", index + 1),
            None => tr("find-nothing"),
        };
        self.find_bar.count.set_text(&text);
        say(&self.find_bar.count, &text);
        match found {
            Some(_) => self.find_bar.find.remove_css_class("error"),
            None => self.find_bar.find.add_css_class("error"),
        }
    }

    /// Font, size and colour of the selection or of the word.
    async fn edit_character(&self) {
        let (looks, settings) = {
            let doc = self.document.borrow();
            (doc.looks(), doc.settings())
        };
        let changes = setup::ask_character(&self.window, &looks, &settings).await;
        if !changes.is_empty() {
            let group = self.document.borrow_mut().start_group();
            for look in &changes {
                self.edit(|d| d.set_look(look));
            }
            self.document.borrow_mut().end_group(group);
            self.refresh();
        }
        self.view.grab_focus();
    }

    /// The settings of the document, which are in the main file of a project: changes are seen at once, and undone together.
    fn open_setup(self: &Rc<Self>) {
        let Some(main) = self.main().filter(|_| self.part().is_some()) else {
            let settings = self.document.borrow().settings();
            let group = Cell::new(Some(self.document.borrow_mut().start_group()));
            let weak = Rc::downgrade(self);
            let dialog = setup::dialog(&settings, None, move |setting| {
                if let Some(editor) = weak.upgrade() {
                    editor.edit(|d| d.change_setting(&setting));
                }
            });
            let weak = Rc::downgrade(self);
            dialog.connect_closed(move |_| {
                if let (Some(editor), Some(group)) = (weak.upgrade(), group.take()) {
                    editor.document.borrow_mut().end_group(group);
                    editor.view.grab_focus();
                }
            });
            dialog.present(Some(&self.window));
            return;
        };
        let start = self.change(&main, |d| (d.settings(), d.start_group()));
        let Some((settings, group)) = start else {
            return;
        };
        let group = Cell::new(Some(group));
        let (weak, file) = (Rc::downgrade(self), main.clone());
        let name = self.short(&main);
        let dialog = setup::dialog(&settings, Some(&name), move |setting| {
            if let Some(editor) = weak.upgrade()
                && let Some(Err(refusal)) = editor.change(&file, |d| d.change_setting(&setting))
            {
                editor.refuse(refusal);
            }
        });
        let weak = Rc::downgrade(self);
        dialog.connect_closed(move |_| {
            if let (Some(editor), Some(group)) = (weak.upgrade(), group.take()) {
                editor.change(&main, |d| d.end_group(group));
                editor.view.grab_focus();
            }
        });
        dialog.present(Some(&self.window));
    }

    fn zoom(&self, factor: f64) {
        let before = self.view.zoom();
        self.view.set_zoom(before * factor);
        // What is in the middle stays there.
        let grown = self.view.zoom() / before;
        let adjustment = self.scroller.vadjustment();
        let half = adjustment.page_size() / 2.0;
        let top = match adjustment.value() {
            0.0 => 0.0,
            top => ((top + half) * grown - half).max(0.0),
        };
        adjustment.set_upper((adjustment.upper() * grown).max(adjustment.page_size()));
        adjustment.set_value(top);
        let percent = (self.view.zoom() * 100.0).round();
        self.zoom_label.set_label(&format!("{percent}%"));
        self.update_view();
    }

    fn connect_window(self: &Rc<Self>) {
        // The window keeps the editor alive.
        let editor = self.clone();
        let sure = Cell::new(false);
        let sure = Rc::new(sure);
        self.window.connect_close_request(move |window| {
            // The panel waits for a pause before giving what is written there.
            editor.apply_code();
            if sure.get() || !editor.is_unsaved() {
                editor.remember_folder();
                editor.close_files();
                editor.remember_size();
                return glib::Propagation::Proceed;
            }
            let (editor, window, sure) = (editor.clone(), window.clone(), sure.clone());
            glib::spawn_future_local(async move {
                if editor.confirm_discard().await {
                    sure.set(true);
                    window.close();
                }
            });
            glib::Propagation::Stop
        });
    }

    fn connect_safety_copy(self: &Rc<Self>) {
        let editor = Rc::downgrade(self);
        glib::timeout_add_seconds_local(SAFETY_COPY_SECONDS, move || match editor.upgrade() {
            Some(editor) => {
                editor.copy_for_safety();
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
    }

    /// For automatic tests: saves a picture of the window to the path in
    /// `SCRPTOR_SNAPSHOT` whenever a file with the extension `.request` appears.
    #[cfg(debug_assertions)]
    fn connect_snapshot(self: &Rc<Self>) {
        let Some(path) = std::env::var_os("SCRPTOR_SNAPSHOT") else {
            return;
        };
        let request = std::path::PathBuf::from(&path).with_extension("request");
        let editor = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(50), move || {
            let Some(editor) = editor.upgrade() else {
                return glib::ControlFlow::Break;
            };
            // With more windows, only the one in front has something to draw.
            if !editor.window.is_active() || std::fs::remove_file(&request).is_err() {
                return glib::ControlFlow::Continue;
            }
            let paintable = gtk::WidgetPaintable::new(Some(&editor.window));
            let snapshot = gtk::Snapshot::new();
            let (width, height) = (editor.window.width(), editor.window.height());
            paintable.snapshot(&snapshot, f64::from(width), f64::from(height));
            // The open menus are windows of their own: each goes over its place.
            let mut widgets = vec![editor.window.clone().upcast::<gtk::Widget>()];
            while let Some(widget) = widgets.pop() {
                widgets.extend(std::iter::successors(widget.first_child(), |c| {
                    c.next_sibling()
                }));
                let popover = widget.downcast_ref::<gtk::Popover>();
                let Some(popover) = popover.filter(|p| p.is_mapped()) else {
                    continue;
                };
                let popup = popover.surface().and_downcast::<gdk::Popup>();
                let Some(popup) = popup else { continue };
                let place = (popup.position_x() as f32, popup.position_y() as f32);
                snapshot.save();
                snapshot.translate(&gtk::graphene::Point::new(place.0, place.1));
                let (width, height) = (f64::from(popup.width()), f64::from(popup.height()));
                gtk::WidgetPaintable::new(Some(popover)).snapshot(&snapshot, width, height);
                snapshot.restore();
            }
            if let (Some(node), Some(renderer)) = (snapshot.to_node(), editor.window.renderer()) {
                let _ = renderer.render_texture(node, None).save_to_png(&path);
            }
            glib::ControlFlow::Continue
        });
    }

    // ---------------------------------------------------------------- files

    /// Asks what to do with unsaved changes; true if the document can be left.
    async fn confirm_discard(&self) -> bool {
        self.apply_code();
        if !self.is_unsaved() {
            return true;
        }
        let names = self.unsaved_names();
        let modified = !names.is_empty();
        let (title, body, discard) = match (modified, self.code.is_refused()) {
            (true, false) => ("unsaved-title", "unsaved-body", "answer-discard"),
            (true, true) => ("unsaved-title", "refused-rest", "answer-discard"),
            (false, _) => ("refused-title", "refused-body", "answer-lose"),
        };
        let mut body = tr(body);
        if modified && self.is_book() {
            body = format!("{body}\n\n{}", names.join("\n"));
        }
        let dialog = adw::AlertDialog::new(Some(&tr(title)), Some(&body));
        dialog.add_responses(&[("cancel", &tr("answer-cancel")), ("discard", &tr(discard))]);
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        if modified {
            dialog.add_response("save", &tr("answer-save"));
            dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("save"));
        }
        dialog.set_close_response("cancel");
        match dialog.choose_future(Some(&self.window)).await.as_str() {
            "save" => self.save(false).await,
            "discard" => true,
            _ => false,
        }
    }

    fn dialog(&self, title: &str) -> gtk::FileDialog {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&tr("file-type")));
        filter.add_pattern("*.typ");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title(title)
            .filters(&filters)
            .build();
        let folder = self.folder.path().map(gio::File::for_path);
        dialog.set_initial_folder(folder.as_ref());
        dialog
    }

    /// Shows the window with a file that it has.
    fn come_forward(&self, file: &gio::File) {
        self.window.present();
        if let Some(path) = self.own_name(file).filter(|_| self.is_book()) {
            self.activate(&path);
        }
        self.view.grab_focus();
    }

    /// Goes to a file that a window already has, here or in another one; false if none has
    /// it, or if it is the one shown here.
    fn is_elsewhere(&self, file: &gio::File) -> bool {
        let Some(editor) = showing(file) else {
            return false;
        };
        let here = editor.window == self.window;
        if here && editor.own_name(file) == self.active() {
            return false;
        }
        editor.come_forward(file);
        true
    }

    async fn choose_and_open(&self) {
        if !self.confirm_discard().await {
            return;
        }
        if let Ok(file) = self
            .dialog(&tr("dialog-open"))
            .open_future(Some(&self.window))
            .await
            && !self.is_elsewhere(&file)
        {
            self.load(&file);
        }
    }

    async fn open_recent(&self, path: String) {
        if Path::new(&path).is_dir() {
            return self.open_folder(Path::new(&path)).await;
        }
        let file = gio::File::for_path(path);
        if !self.is_elsewhere(&file) && self.confirm_discard().await {
            self.load(&file);
            self.view.grab_focus();
        }
    }

    fn remember_file(&self, file: &gio::File) {
        if let Some(path) = file.path() {
            remembered::add_file(&data_folder(), &path);
            // Its files do not push it down the list.
            if let Some(folder) = self.folder.path() {
                remembered::add_file(&data_folder(), &folder);
            }
            self.show_recent();
        }
    }

    /// Writes the last files in the menu, if they are not the ones already there.
    fn show_recent(&self) {
        let mut files = remembered::files(&data_folder());
        let open = [self.active(), self.main(), self.folder.path()];
        files.retain(|file| !open.iter().flatten().any(|open| open == file));
        if *self.recent_files.borrow() != files {
            menus::fill_recent(&self.recent, &files);
            self.recent_files.replace(files);
        }
    }

    fn remember_size(&self) {
        let (width, height) = self.window.default_size();
        let size = remembered::Size {
            width,
            height,
            maximized: self.window.is_maximized(),
        };
        if !self.window.is_fullscreen() {
            remembered::set_size(&data_folder(), size);
        }
    }

    // ------------------------------------------------------------- templates

    async fn choose_template(&self) {
        let Some(app) = self.window.application().and_downcast::<adw::Application>() else {
            return;
        };
        let language = document_language();
        match gallery::choose(&self.window, &language).await {
            Some(gallery::Chosen::Own(template)) => match template.files(&language) {
                Some(files) => {
                    if let Some(path) = self.make_book(files).await {
                        open(&app, Some(gio::File::for_path(path)));
                    }
                }
                None => open_window(&app, None, template.text(&language)),
            },
            Some(gallery::Chosen::Universe) => {
                if let Some(path) = self.template_from_universe().await {
                    open(&app, Some(gio::File::for_path(path)));
                }
            }
            None => {
                self.view.grab_focus();
            }
        }
    }

    /// Asks for the name of a new folder and writes there the files of a book.
    async fn make_book(&self, files: &[(&str, &str)]) -> Option<PathBuf> {
        let dialog = gtk::FileDialog::builder()
            .title(tr("template-book-folder"))
            .accept_label(tr("template-book-create"))
            .initial_name(tr("template-book-name"))
            .initial_folder(&gio::File::for_path(self.near()))
            .build();
        let chosen = dialog.save_future(Some(&self.window)).await;
        let Some(folder) = chosen.ok().and_then(|file| file.path()) else {
            self.view.grab_focus();
            return None;
        };
        match make(files, &folder) {
            Ok(path) => Some(path),
            Err(error) => {
                let reason = if error.kind() == std::io::ErrorKind::AlreadyExists {
                    let name = folder.file_name().unwrap_or_default().to_string_lossy();
                    tr_with("template-book-exists", "name", &name)
                } else {
                    words(&error)
                };
                self.alert(&tr("universe-failed"), &reason);
                None
            }
        }
    }

    /// The folder of this document, or where documents usually are.
    fn near(&self) -> PathBuf {
        let folder = self.disk.borrow().parent();
        folder
            .or_else(|| self.folder.path())
            .or_else(|| glib::user_special_dir(glib::UserDirectory::Documents))
            .unwrap_or_else(glib::home_dir)
    }

    /// Asks for a template of Typst Universe and makes a project with it.
    async fn template_from_universe(&self) -> Option<PathBuf> {
        let choice = universe::choose(&self.window, true, self.near()).await;
        let Some(universe::Choice::Template(package, folder)) = choice else {
            self.view.grab_focus();
            return None;
        };
        self.status.set_text(&tr("universe-working"));
        let made = gio::spawn_blocking(move || from_universe(&package, &folder)).await;
        self.status.set_text("");
        match made.unwrap_or_else(|_| Err(String::new())) {
            Ok(path) => Some(path),
            Err(error) => {
                self.alert(&tr("universe-failed"), &plain(&error));
                None
            }
        }
    }

    /// Asks for a package of Typst Universe and adds it to the document.
    async fn add_package(&self) {
        let choice = universe::choose(&self.window, false, PathBuf::new()).await;
        self.view.grab_focus();
        let Some(universe::Choice::Package(package, imports, example)) = choice else {
            return;
        };
        self.status.set_text(&tr("universe-working"));
        let got = gio::spawn_blocking(move || obtain(&package)).await;
        self.status.set_text("");
        if let Err(error) = got.unwrap_or_else(|_| Err(String::new())) {
            self.alert(&tr("package-failed"), &plain(&error));
            return;
        }
        let group = self.document.borrow_mut().start_group();
        if !example.is_empty() {
            self.edit(|d| d.insert_block(&example));
        }
        for line in &imports {
            self.edit(|d| d.add_import(line));
        }
        self.document.borrow_mut().end_group(group);
        if example.is_empty() {
            self.status
                .set_text(&tr_with("package-added", "line", &imports.join(" ")));
        }
    }

    /// Shows the text of the file just opened, or of none.
    fn replace_document(&self, text: &str) {
        self.document.replace(Document::new(text));
        self.forget_project();
        self.jobs.send(Job::Open {
            main: self.main(),
            active: self.part(),
        });
        self.pending.borrow_mut().clear();
        self.view.set_caret(None, Vec::new());
        self.view.set_layout(None);
        self.refresh();
    }

    /// Saves every file that changed; true if all is safely on disk.
    async fn save(&self, choose: bool) -> bool {
        self.apply_code();
        if choose || self.disk.borrow().file().is_none() {
            return self.save_with_name().await;
        }
        self.save_all().await
    }

    /// Whether to write over what another program has written.
    async fn ask_to_overwrite(&self, name: Option<&str>) -> bool {
        let title = match name {
            Some(name) => format!("{}: {name}", tr("changed-title")),
            None => tr("changed-title"),
        };
        let dialog = adw::AlertDialog::new(Some(&title), Some(&tr("changed-body")));
        dialog.add_responses(&[
            ("cancel", &tr("answer-cancel")),
            ("overwrite", &tr("answer-overwrite")),
        ]);
        dialog.set_response_appearance("overwrite", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        dialog.choose_future(Some(&self.window)).await == "overwrite"
    }

    /// The PDF of the document as it is now, even if it is not saved.
    async fn pdf(&self, only: Option<PathBuf>) -> Option<Vec<u8>> {
        self.apply_code();
        let (reply, answer) = async_channel::bounded(1);
        let text = self.document.borrow().text().to_owned();
        self.jobs.send(Job::Pdf {
            file: self.part(),
            text,
            only,
            reply,
        });
        match answer.recv().await {
            Ok(Ok(pdf)) => Some(pdf),
            Ok(Err(message)) => {
                self.alert(&tr("pdf-failed"), &plain(&message));
                None
            }
            Err(_) => None,
        }
    }

    /// Asks for a file and writes the PDF there: of all, or of the pages of the active file.
    async fn export(&self, part: bool) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("PDF"));
        filter.add_mime_type("application/pdf");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let file = match self.main().filter(|_| !part) {
            Some(main) => Some(gio::File::for_path(main)),
            None => self.disk.borrow().file().cloned(),
        };
        let name = file.as_ref().and_then(gio::File::basename);
        let name = name.unwrap_or_else(|| tr("default-file-name").into());
        let dialog = gtk::FileDialog::builder()
            .title(tr("dialog-export"))
            .filters(&filters)
            .initial_name(name.with_extension("pdf").to_string_lossy())
            .build();
        dialog.set_initial_folder(file.and_then(|f| f.parent()).as_ref());
        let Ok(target) = dialog.save_future(Some(&self.window)).await else {
            return;
        };
        let only = self.active().filter(|_| part);
        let Some(pdf) = self.pdf(only).await else {
            return;
        };
        let flags = gio::FileCreateFlags::NONE;
        match target
            .replace_contents_future(pdf, None, false, flags)
            .await
        {
            Ok(_) => {
                let name = target.basename().unwrap_or_default();
                let name = name.to_string_lossy();
                self.status
                    .set_text(&tr_with("status-exported", "name", &name));
            }
            Err((_, error)) => self.alert(&tr("save-failed"), error.message()),
        }
    }

    async fn print(&self) {
        let Some(pdf) = self.pdf(None).await else {
            return;
        };
        let dialog = gtk::PrintDialog::builder()
            .title(tr("dialog-print"))
            .build();
        let failed = |error: &glib::Error| {
            if !error.matches(gtk::DialogError::Dismissed) {
                self.alert(&tr("print-failed"), error.message());
            }
        };
        let stream = match dialog.print_future(Some(&self.window), None).await {
            Ok(stream) => stream,
            Err(error) => return failed(&error),
        };
        match stream.write_all_future(pdf, glib::Priority::DEFAULT).await {
            Ok((_, _, Some(error))) | Err((_, error)) => return failed(&error),
            Ok(_) => {}
        }
        if let Err(error) = stream.close_future(glib::Priority::DEFAULT).await {
            failed(&error);
        }
    }

    /// Shows a window to read, then the keys go back to the page.
    fn show_help(self: &Rc<Self>, dialog: &adw::Dialog) {
        let editor = Rc::downgrade(self);
        dialog.connect_closed(move |_| {
            if let Some(editor) = editor.upgrade() {
                editor.view.grab_focus();
            }
        });
        dialog.present(Some(&self.window));
    }

    fn alert(&self, title: &str, body: &str) {
        let dialog = adw::AlertDialog::new(Some(title), Some(body));
        dialog.add_response("ok", &tr("answer-close"));
        dialog.present(Some(&self.window));
    }
}
