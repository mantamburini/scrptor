//! The menu bar and the right button menu.

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::tr;

/// The labels of the paragraph styles, in the order of their heading level.
pub const STYLES: [&str; 4] = [
    "style-normal",
    "style-heading-1",
    "style-heading-2",
    "style-heading-3",
];

fn section(items: &[(&str, &str)]) -> gio::Menu {
    let menu = gio::Menu::new();
    for (label, action) in items {
        menu.append(Some(&tr(label)), Some(action));
    }
    menu
}

fn styles() -> gio::Menu {
    let menu = gio::Menu::new();
    for (level, label) in STYLES.iter().enumerate() {
        menu.append(Some(&tr(label)), Some(&format!("win.heading({level})")));
    }
    menu
}

/// The sizes offered, in points: the ones of word processors.
const SIZES: [u8; 16] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];

/// The sizes of the characters.
pub fn sizes() -> gio::Menu {
    let menu = gio::Menu::new();
    for size in SIZES {
        let item = gio::MenuItem::new(Some(&size.to_string()), None);
        let value = glib::Variant::from(f64::from(size));
        item.set_action_and_target_value(Some("win.size"), Some(&value));
        menu.append_item(&item);
    }
    menu
}

fn clipboard() -> gio::Menu {
    section(&[
        ("menu-cut", "win.cut"),
        ("menu-copy", "win.copy"),
        ("menu-paste", "win.paste"),
        ("menu-paste-plain", "win.paste-plain"),
    ])
}

fn formats() -> gio::Menu {
    let menu = section(&[("menu-bold", "win.bold"), ("menu-italic", "win.italic")]);
    menu.append_submenu(Some(&tr("menu-style")), &styles());
    menu.append_submenu(Some(&tr("menu-size")), &sizes());
    menu.append(Some(&tr("menu-character")), Some("win.character"));
    menu
}

/// The formats that are used less.
fn more_formats() -> gio::Menu {
    let menu = gio::Menu::new();
    for items in [
        &[
            ("menu-underline", "win.underline"),
            ("menu-strike", "win.strike"),
            ("menu-highlight", "win.highlight"),
        ][..],
        &[
            ("menu-superscript", "win.superscript"),
            ("menu-subscript", "win.subscript"),
            ("menu-small-caps", "win.small-caps"),
            ("menu-raw", "win.raw"),
        ],
        &[("menu-case", "win.case")],
    ] {
        menu.append_section(None, &section(items));
    }
    menu
}

const POSITIONS: [(&str, &str); 3] = [
    ("menu-top", "win.position::top"),
    ("menu-middle", "win.position::middle"),
    ("menu-bottom", "win.position::bottom"),
];

/// Across the page and down the page.
fn alignment() -> gio::Menu {
    let menu = gio::Menu::new();
    for items in [
        &[
            ("menu-left", "win.left"),
            ("menu-center", "win.center"),
            ("menu-right", "win.right"),
            ("menu-justified", "win.justified"),
        ][..],
        &POSITIONS,
    ] {
        menu.append_section(None, &section(items));
    }
    menu
}

/// Down the page only.
pub fn positions() -> gio::Menu {
    section(&POSITIONS)
}

fn columns() -> gio::Menu {
    let menu = gio::Menu::new();
    for items in [
        &[
            ("menu-across", "win.columns::0"),
            ("menu-one-column", "win.columns::1"),
            ("menu-two-columns", "win.columns::2"),
            ("menu-three-columns", "win.columns::3"),
            ("menu-four-columns", "win.columns::4"),
        ][..],
        &[("menu-column-break", "win.column-break")],
    ] {
        menu.append_section(None, &section(items));
    }
    menu
}

fn lists() -> gio::Menu {
    let menu = gio::Menu::new();
    for items in [
        &[
            ("menu-bulleted", "win.bulleted"),
            ("menu-numbered", "win.numbered"),
        ][..],
        &[
            ("menu-deeper", "win.deeper"),
            ("menu-shallower", "win.shallower"),
        ],
        &[("menu-list-start", "win.list-start")],
    ] {
        menu.append_section(None, &section(items));
    }
    menu
}

fn table(with_figure: bool) -> gio::Menu {
    let menu = gio::Menu::new();
    for items in [
        &[
            ("menu-row-above", "win.row-above"),
            ("menu-row-below", "win.row-below"),
        ][..],
        &[
            ("menu-column-before", "win.column-before"),
            ("menu-column-after", "win.column-after"),
        ],
        &[("menu-merge", "win.merge"), ("menu-split", "win.split")],
        &[
            ("menu-delete-row", "win.delete-row"),
            ("menu-delete-column", "win.delete-column"),
            ("menu-delete-table", "win.delete-table"),
        ],
    ] {
        menu.append_section(None, &section(items));
    }
    let columns = gio::Menu::new();
    let alignment = section(&[
        ("menu-column-left", "win.align-column::left"),
        ("menu-column-center", "win.align-column::center"),
        ("menu-column-right", "win.align-column::right"),
    ]);
    columns.append(Some(&tr("menu-column-width")), Some("win.column-width"));
    columns.append_submenu(Some(&tr("menu-column-align")), &alignment);
    menu.append_section(None, &columns);
    let lines = section(&[
        ("menu-lines-all", "win.table-lines::all"),
        ("menu-lines-rows", "win.table-lines::rows"),
        ("menu-lines-none", "win.table-lines::none"),
    ]);
    let colors = gio::Menu::new();
    colors.append_section(
        None,
        &section(&[
            ("menu-cell-grey", "win.cell-color::#e8e8e8"),
            ("menu-cell-yellow", "win.cell-color::#fff3c4"),
            ("menu-cell-green", "win.cell-color::#dcf0d8"),
            ("menu-cell-blue", "win.cell-color::#d8e8f8"),
            ("menu-cell-red", "win.cell-color::#fadcd9"),
        ]),
    );
    colors.append_section(
        None,
        &section(&[
            ("menu-cell-other", "win.cell-color::other"),
            ("menu-cell-none", "win.cell-color::none"),
        ]),
    );
    let look = gio::Menu::new();
    look.append(Some(&tr("menu-header-row")), Some("win.header-row"));
    look.append_submenu(Some(&tr("menu-lines")), &lines);
    look.append_submenu(Some(&tr("menu-cell-color")), &colors);
    menu.append_section(None, &look);
    // Two menus with the same name cannot be in one: the right button has it elsewhere.
    if with_figure {
        menu.append_section(None, &figure());
    }
    menu
}

/// What can be done with the figure around a table or an image.
fn figure() -> gio::Menu {
    let place = section(&[
        ("place-here", "win.placement::none"),
        ("place-auto", "win.placement::auto"),
        ("place-top", "win.placement::top"),
        ("place-bottom", "win.placement::bottom"),
    ]);
    let menu = section(&[("menu-caption", "win.caption")]);
    menu.append_submenu(Some(&tr("menu-placement")), &place);
    menu.append(Some(&tr("menu-no-figure")), Some("win.no-figure"));
    let whole = gio::Menu::new();
    whole.append_submenu(Some(&tr("menu-figure")), &menu);
    whole
}

/// What can be done with a heading and all that is under it.
pub fn sections() -> gio::Menu {
    let menu = gio::Menu::new();
    for items in [
        [
            ("menu-section-up", "win.section-up"),
            ("menu-section-down", "win.section-down"),
        ],
        [
            ("menu-section-deeper", "win.section-deeper"),
            ("menu-section-back", "win.section-back"),
        ],
    ] {
        menu.append_section(None, &section(&items));
    }
    menu
}

/// What is done with the files of a project.
pub fn chapters() -> gio::Menu {
    let menu = gio::Menu::new();
    for items in [
        &[("menu-chapter-add", "win.chapter-add")][..],
        &[
            ("menu-chapter-up", "win.chapter-up"),
            ("menu-chapter-down", "win.chapter-down"),
        ],
        &[
            ("menu-chapter-rename", "win.chapter-rename"),
            ("menu-chapter-away", "win.chapter-away"),
        ],
    ] {
        menu.append_section(None, &section(items));
    }
    menu
}

/// Writes in a section of the File menu the last files, if there are any.
pub fn fill_recent(recent: &gio::Menu, files: &[std::path::PathBuf]) {
    recent.remove_all();
    if files.is_empty() {
        return;
    }
    let list = gio::Menu::new();
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let folder = file.parent().unwrap_or(file).to_string_lossy();
        let home = gtk::glib::home_dir();
        let folder = match folder.strip_prefix(&*home.to_string_lossy()) {
            Some(rest) => format!("~{rest}"),
            None => folder.into_owned(),
        };
        // An underscore would be the sign of a letter.
        let label = format!("{name}   {folder}").replace('_', "__");
        let item = gio::MenuItem::new(Some(&label), None);
        let target = file.to_string_lossy().to_variant();
        item.set_action_and_target_value(Some("win.open-recent"), Some(&target));
        list.append_item(&item);
    }
    let all = gio::Menu::new();
    all.append_section(None, &list);
    all.append_section(None, &section(&[("menu-recent-clear", "win.clear-recent")]));
    recent.append_submenu(Some(&tr("menu-recent")), &all);
}

/// The menu bar.
pub fn bar(recent: &gio::Menu) -> gio::Menu {
    let file = gio::Menu::new();
    for items in [
        &[
            ("menu-new", "win.new"),
            ("menu-template", "win.template"),
            ("menu-open", "win.open"),
        ][..],
        &[("menu-save", "win.save"), ("menu-save-as", "win.save-as")],
        &[
            ("menu-export", "win.export"),
            ("menu-export-part", "win.export-part"),
            ("menu-print", "win.print"),
        ],
        &[("menu-alone", "win.alone")],
        &[("menu-setup", "win.setup")],
        &[("menu-close", "window.close")],
    ] {
        file.append_section(None, &section(items));
    }
    // After New and Open.
    file.insert_section(1, None, recent);

    let edit = gio::Menu::new();
    let history = section(&[("menu-undo", "win.undo"), ("menu-redo", "win.redo")]);
    edit.append_section(None, &history);
    edit.append_section(None, &clipboard());
    edit.append_section(None, &section(&[("menu-select-all", "win.select-all")]));
    let paragraph = section(&[
        ("menu-move-up", "win.move-up"),
        ("menu-move-down", "win.move-down"),
        ("menu-duplicate-block", "win.duplicate-block"),
        ("menu-delete-block", "win.delete-block"),
        ("menu-join-paragraphs", "win.join-paragraphs"),
        ("menu-sort", "win.sort"),
        ("menu-sort-down", "win.sort-down"),
    ]);
    let whole = gio::Menu::new();
    whole.append_submenu(Some(&tr("menu-paragraph")), &paragraph);
    whole.append_submenu(Some(&tr("menu-section")), &sections());
    whole.append_submenu(Some(&tr("menu-chapter")), &chapters());
    edit.append_section(None, &whole);
    let search = section(&[
        ("menu-find", "win.find"),
        ("menu-replace", "win.replace"),
        ("menu-find-next", "win.find-next"),
        ("menu-find-previous", "win.find-previous"),
    ]);
    edit.append_section(None, &search);

    let format = gio::Menu::new();
    let characters = formats();
    characters.append_submenu(Some(&tr("menu-more-formats")), &more_formats());
    let paragraphs = gio::Menu::new();
    paragraphs.append_submenu(Some(&tr("menu-alignment")), &alignment());
    paragraphs.append_submenu(Some(&tr("menu-lists")), &lists());
    paragraphs.append_submenu(Some(&tr("menu-columns")), &columns());
    paragraphs.append(Some(&tr("menu-quote")), Some("win.quote"));
    let copied = section(&[
        ("menu-copy-format", "win.copy-format"),
        ("menu-paste-format", "win.paste-format"),
        ("menu-clear-styles", "win.clear-styles"),
    ]);
    format.append_section(None, &characters);
    format.append_section(None, &paragraphs);
    format.append_section(None, &copied);
    format.append_section(None, &figure());

    let insert = gio::Menu::new();
    insert.append_section(
        None,
        &section(&[
            ("menu-table", "win.table"),
            ("menu-image", "win.image"),
            ("menu-footnote", "win.footnote"),
            ("menu-raw-block", "win.raw-block"),
            ("menu-page-break", "win.page-break"),
            ("menu-rule", "win.rule"),
        ]),
    );
    let signs = section(&[
        ("menu-symbols", "win.symbols"),
        ("menu-hard-space", "win.hard-space"),
    ]);
    insert.append_section(None, &signs);
    let lists = section(&[
        ("menu-contents", "win.contents"),
        ("menu-tables-list", "win.tables-list"),
        ("menu-figures-list", "win.figures-list"),
    ]);
    insert.append_section(None, &lists);
    let formulas = section(&[
        ("menu-formula", "win.formula"),
        ("menu-formula-alone", "win.formula-alone"),
    ]);
    insert.append_section(None, &formulas);
    let links = section(&[
        ("menu-reference", "win.reference"),
        ("menu-citation", "win.citation"),
        ("menu-link", "win.link"),
        ("menu-open-link", "win.open-link"),
        ("menu-remove-link", "win.remove-link"),
    ]);
    insert.append_section(None, &links);
    insert.append_section(None, &section(&[("menu-package", "win.package")]));

    let view = section(&[
        ("menu-zoom-in", "win.zoom-in"),
        ("menu-zoom-out", "win.zoom-out"),
        ("menu-zoom-reset", "win.zoom-reset"),
        ("menu-zoom-width", "win.zoom-width"),
    ]);

    let zoom = view;
    let view = gio::Menu::new();
    view.append_section(None, &zoom);
    view.append_section(
        None,
        &section(&[
            ("menu-outline", "win.outline"),
            ("menu-typewriter", "win.typewriter"),
            ("menu-fullscreen", "win.fullscreen"),
            ("menu-spelling", "win.spelling"),
            ("menu-code", "win.code"),
        ]),
    );

    let bar = gio::Menu::new();
    bar.append_submenu(Some(&tr("menu-file")), &file);
    bar.append_submenu(Some(&tr("menu-edit")), &edit);
    bar.append_submenu(Some(&tr("menu-view")), &view);
    bar.append_submenu(Some(&tr("menu-insert")), &insert);
    bar.append_submenu(Some(&tr("menu-format")), &format);
    bar.append_submenu(Some(&tr("menu-table-change")), &table(true));
    let help = gio::Menu::new();
    let pages = [
        ("menu-manual", "win.manual"),
        ("menu-shortcuts", "win.shortcuts"),
    ];
    help.append_section(None, &section(&pages));
    help.append_section(None, &section(&[("menu-about", "win.about")]));
    bar.append_submenu(Some(&tr("menu-help")), &help);
    bar
}

/// The menu of the zoom at the bottom.
pub fn zoom() -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append_section(None, &section(&[("menu-zoom-width", "win.zoom-width")]));
    let sizes = gio::Menu::new();
    for percent in [50, 75, 100, 125, 150, 200] {
        let item = gio::MenuItem::new(Some(&format!("{percent}%")), None);
        item.set_action_and_target_value(Some("win.zoom"), Some(&percent.to_variant()));
        sizes.append_item(&item);
    }
    menu.append_section(None, &sizes);
    menu
}

/// What there is where the right button is pressed.
#[derive(Default)]
pub struct Place {
    pub link: bool,
    pub table: bool,
    pub figure: bool,
}

/// The menu of the right button: what does not apply there is left out.
pub fn context(suggestions: Option<&[String]>, place: &Place) -> gio::Menu {
    let menu = gio::Menu::new();
    if let Some(suggestions) = suggestions {
        let words = gio::Menu::new();
        for word in suggestions {
            let item = gio::MenuItem::new(Some(&word.replace('_', "__")), None);
            item.set_action_and_target_value(
                Some("win.correct"),
                Some(&glib::Variant::from(word.as_str())),
            );
            words.append_item(&item);
        }
        words.append(Some(&tr("menu-learn")), Some("win.learn"));
        menu.append_section(None, &words);
    }
    menu.append_section(None, &clipboard());
    menu.append_section(None, &formats());
    let links = section(&[("menu-link", "win.link")]);
    if place.link {
        links.append(Some(&tr("menu-open-link")), Some("win.open-link"));
        links.append(Some(&tr("menu-remove-link")), Some("win.remove-link"));
    }
    menu.append_section(None, &links);
    let blocks = gio::Menu::new();
    if place.table {
        blocks.append_submenu(Some(&tr("menu-table-change")), &table(false));
    }
    if place.figure {
        blocks.append_section(None, &figure());
    }
    menu.append_section(None, &blocks);
    let last = section(&[
        ("menu-select-all", "win.select-all"),
        ("menu-code", "win.code"),
    ]);
    menu.append_section(None, &last);
    menu
}

/// When a menu of the bar closes, one goes on writing: the focus goes back where it was.
pub fn give_back_focus(bar: &gtk::PopoverMenuBar) {
    bar.connect_root_notify(|bar| {
        let Some(window) = bar.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let last = glib::WeakRef::<gtk::Widget>::new();
        let bar = bar.downgrade();
        window.connect_focus_widget_notify(move |window| {
            let (Some(bar), Some(now)) = (bar.upgrade(), GtkWindowExt::focus(window)) else {
                return;
            };
            if !now.is_ancestor(&bar) {
                last.set(Some(&now));
                return;
            }
            let (last, window) = (last.clone(), window.downgrade());
            glib::idle_add_local_once(move || {
                let children = |widget: Option<gtk::Widget>| {
                    std::iter::successors(widget, |c| c.next_sibling())
                };
                let open = children(bar.first_child())
                    .flat_map(|item| children(item.first_child()))
                    .any(|child| child.is::<gtk::Popover>() && child.is_visible());
                let still = window
                    .upgrade()
                    .and_then(|w| GtkWindowExt::focus(&w))
                    .is_some_and(|now| now.is_ancestor(&bar));
                if still
                    && !open
                    && let Some(last) = last.upgrade()
                {
                    last.grab_focus();
                }
            });
        });
    });
}
