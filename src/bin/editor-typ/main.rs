//! Graphical interface of the editor (GTK 4 and libadwaita).

mod page_view;
mod window;
mod worker;

use adw::prelude::*;
use gtk::{gio, glib};

const APP_ID: &str = "page.codeberg.editor_typ";

fn main() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN | gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_startup(|app| {
        for (action, keys) in [
            ("win.new", "<Ctrl>n"),
            ("win.open", "<Ctrl>o"),
            ("win.save", "<Ctrl>s"),
            ("win.save-as", "<Ctrl><Shift>s"),
            ("win.undo", "<Ctrl>z"),
            ("win.redo", "<Ctrl><Shift>z"),
            ("win.bold", "<Ctrl>b"),
            ("win.italic", "<Ctrl>i"),
            ("win.select-all", "<Ctrl>a"),
            ("win.zoom-in", "<Ctrl>plus"),
            ("win.zoom-out", "<Ctrl>minus"),
            ("window.close", "<Ctrl>w"),
        ] {
            app.set_accels_for_action(action, &[keys]);
        }
    });
    app.connect_activate(|app| window::open(app, None));
    app.connect_open(|app, files, _| {
        for file in files {
            window::open(app, Some(file.clone()));
        }
    });
    app.run()
}
