//! What the program can do and who makes it: the shortcuts, the manual, the version.

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::tr;

const PROJECT: &str = env!("CARGO_PKG_REPOSITORY");

/// The page of the manual for the version of the repository.
pub fn manual() -> String {
    format!("{PROJECT}/src/branch/main/docs/manual/index.md")
}

/// The name, the version, the licence and where to report a problem.
pub fn about() -> adw::AboutDialog {
    adw::AboutDialog::builder()
        .application_name("Scrptor")
        .application_icon(crate::APP_ID)
        .version(env!("CARGO_PKG_VERSION"))
        .comments(tr("about-comments"))
        .developer_name(tr("about-made"))
        .license_type(gtk::License::Gpl30Only)
        .website(PROJECT)
        .issue_url(format!("{PROJECT}/issues"))
        .build()
}

/// The commands of the menus that have a key, one group for each menu.
pub fn shortcuts(app: &gtk::Application) -> adw::PreferencesDialog {
    let page = adw::PreferencesPage::new();
    let bar = crate::menus::bar(&gio::Menu::new());
    for i in 0..bar.n_items() {
        let Some(menu) = bar.item_link(i, "submenu") else {
            continue;
        };
        let mut commands = Vec::new();
        collect(&menu, &mut commands);
        let group = adw::PreferencesGroup::builder().title(label(bar.upcast_ref(), i));
        let group = group.build();
        let mut any = false;
        for (name, action) in commands {
            let Some(key) = app.accels_for_action(&action).first().cloned() else {
                continue;
            };
            let Some((key, modifiers)) = gtk::accelerator_parse(&key) else {
                continue;
            };
            let row = adw::ActionRow::builder().title(glib::markup_escape_text(&name));
            let row = row.build();
            let keys = gtk::Label::new(Some(&gtk::accelerator_get_label(key, modifiers)));
            keys.add_css_class("dim-label");
            row.add_suffix(&keys);
            group.add(&row);
            any = true;
        }
        if any {
            page.add(&group);
        }
    }
    let dialog = adw::PreferencesDialog::builder()
        .title(tr("shortcuts-title"))
        .search_enabled(true)
        .content_height(640)
        .build();
    dialog.add(&page);
    dialog
}

/// The entries of a menu and of what opens from it, with their actions.
fn collect(menu: &gio::MenuModel, commands: &mut Vec<(String, String)>) {
    for i in 0..menu.n_items() {
        let action = menu.item_attribute_value(i, "action", None);
        if let Some(action) = action.and_then(|a| a.str().map(str::to_owned)) {
            commands.push((label(menu, i), action));
        }
        for link in ["section", "submenu"] {
            if let Some(inner) = menu.item_link(i, link) {
                collect(&inner, commands);
            }
        }
    }
}

/// The name of an entry, without the sign of its letter.
fn label(menu: &gio::MenuModel, i: i32) -> String {
    let label = menu.item_attribute_value(i, "label", None);
    let label = label.and_then(|l| l.str().map(str::to_owned));
    label.unwrap_or_default().replace(['_', '…'], "")
}
