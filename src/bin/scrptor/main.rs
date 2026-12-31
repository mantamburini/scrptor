//! Graphical interface of the editor (GTK 4 and libadwaita).

mod code_colors;
mod code_panel;
mod file_tree;
mod find_bar;
mod gallery;
mod go_to_file;
mod help;
mod i18n;
mod menus;
mod on_disk;
mod outline;
mod page_view;
mod picker;
mod plain_words;
mod project_panel;
mod setup;
mod small_menus;
mod symbols;
mod table_grid;
mod universe;
mod voice;
mod window;
mod worker;

use adw::prelude::*;
use gtk::{gio, glib};

const APP_ID: &str = "page.codeberg.mantamburini.Scrptor";

fn main() -> glib::ExitCode {
    // The icons and the style are found by themselves under this path.
    let data = include_bytes!(concat!(env!("OUT_DIR"), "/scrptor.gresource"));
    let data = gio::Resource::from_data(&glib::Bytes::from_static(data));
    gio::resources_register(&data.expect("made by the build"));
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .resource_base_path("/page/codeberg/mantamburini/Scrptor")
        .flags(gio::ApplicationFlags::HANDLES_OPEN | gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_startup(|app| {
        gtk::Window::set_default_icon_name(APP_ID);
        for (action, keys) in [
            ("win.new", "<Ctrl>n"),
            ("win.template", "<Ctrl><Shift>t"),
            ("win.open", "<Ctrl>o"),
            ("win.open-folder", "<Ctrl><Shift>o"),
            ("win.go-to-file", "<Ctrl><Alt>o"),
            ("win.save", "<Ctrl>s"),
            ("win.save-as", "<Ctrl><Shift>s"),
            ("win.undo", "<Ctrl>z"),
            ("win.bold", "<Ctrl>b"),
            ("win.italic", "<Ctrl>i"),
            ("win.cut", "<Ctrl>x"),
            ("win.copy", "<Ctrl>c"),
            ("win.paste", "<Ctrl>v"),
            ("win.paste-plain", "<Ctrl><Shift>v"),
            ("win.export", "<Ctrl><Shift>e"),
            ("win.print", "<Ctrl>p"),
            ("win.find", "<Ctrl>f"),
            ("win.replace", "<Ctrl>h"),
            ("win.find-next", "<Ctrl>g"),
            ("win.find-previous", "<Ctrl><Shift>g"),
            ("win.outline", "F9"),
            ("win.manual", "F1"),
            ("win.shortcuts", "<Ctrl>question"),
            ("win.section-up", "<Alt>Page_Up"),
            ("win.section-down", "<Alt>Page_Down"),
            ("win.section-deeper", "<Alt><Shift>Right"),
            ("win.section-back", "<Alt><Shift>Left"),
            ("win.fullscreen", "F11"),
            ("win.spelling", "F7"),
            ("win.code", "<Ctrl><Shift>k"),
            ("win.left", "<Ctrl>l"),
            ("win.center", "<Ctrl>e"),
            ("win.right", "<Ctrl>r"),
            ("win.justified", "<Ctrl>j"),
            ("win.reference", "<Ctrl><Alt>r"),
            ("win.citation", "<Ctrl><Alt>c"),
            ("win.formula", "<Ctrl><Alt>m"),
            ("win.link", "<Ctrl>k"),
            ("win.table", "<Ctrl><Alt>t"),
            ("win.image", "<Ctrl><Alt>i"),
            ("win.footnote", "<Ctrl><Alt>f"),
            ("win.page-break", "<Ctrl>Return"),
            ("win.quote", "<Ctrl><Shift>q"),
            ("win.setup", "<Ctrl><Shift>p"),
            ("win.character", "<Ctrl>d"),
            ("win.underline", "<Ctrl>u"),
            ("win.highlight", "<Ctrl><Shift>h"),
            ("win.case", "<Shift>F3"),
            ("win.hard-space", "<Ctrl><Shift>space"),
            ("win.symbols", "<Ctrl><Alt>s"),
            ("win.raw", "<Ctrl><Shift>c"),
            ("win.raw-block", "<Ctrl><Alt>k"),
            ("win.superscript", "<Ctrl>period"),
            ("win.subscript", "<Ctrl>comma"),
            ("win.copy-format", "<Ctrl><Shift><Alt>c"),
            ("win.paste-format", "<Ctrl><Shift><Alt>v"),
            ("win.clear-styles", "<Ctrl>backslash"),
            ("win.bulleted", "<Ctrl><Shift>l"),
            ("win.numbered", "<Ctrl><Shift>n"),
            ("win.select-all", "<Ctrl>a"),
            ("win.duplicate-block", "<Ctrl><Shift>d"),
            ("win.delete-block", "<Ctrl><Shift>BackSpace"),
            ("win.heading(0)", "<Ctrl><Alt>0"),
            ("win.heading(1)", "<Ctrl><Alt>1"),
            ("win.heading(2)", "<Ctrl><Alt>2"),
            ("win.heading(3)", "<Ctrl><Alt>3"),
            ("win.zoom-reset", "<Ctrl>0"),
            ("win.zoom-in", "<Ctrl>plus"),
            ("win.zoom-out", "<Ctrl>minus"),
            ("window.close", "<Ctrl>w"),
        ] {
            app.set_accels_for_action(action, &[keys]);
        }
        // Those of Word have Shift too.
        app.set_accels_for_action("win.move-up", &["<Alt>Up", "<Alt><Shift>Up"]);
        app.set_accels_for_action("win.move-down", &["<Alt>Down", "<Alt><Shift>Down"]);
        // Who comes from Word looks for the second.
        app.set_accels_for_action("win.redo", &["<Ctrl><Shift>z", "<Ctrl>y"]);
    });
    app.connect_activate(|app| {
        window::open(app, None);
        window::offer_recovery(app);
    });
    app.connect_open(|app, files, _| {
        for file in files {
            window::open(app, Some(file.clone()));
        }
        window::offer_recovery(app);
    });
    app.run()
}
