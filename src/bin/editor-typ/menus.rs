//! The menu bar and the right button menu.

use gtk::gio;

/// The paragraph styles, in the order of their title level.
pub const STYLES: [&str; 4] = ["Normale", "Titolo 1", "Titolo 2", "Titolo 3"];

fn section(items: &[(&str, &str)]) -> gio::Menu {
    let menu = gio::Menu::new();
    for (label, action) in items {
        menu.append(Some(label), Some(action));
    }
    menu
}

fn styles() -> gio::Menu {
    let menu = gio::Menu::new();
    for (level, name) in STYLES.iter().enumerate() {
        menu.append(Some(name), Some(&format!("win.heading({level})")));
    }
    menu
}

fn clipboard() -> gio::Menu {
    section(&[
        ("_Taglia", "win.cut"),
        ("_Copia", "win.copy"),
        ("_Incolla", "win.paste"),
    ])
}

fn formats() -> gio::Menu {
    let menu = section(&[("_Grassetto", "win.bold"), ("C_orsivo", "win.italic")]);
    menu.append_submenu(Some("_Stile"), &styles());
    menu
}

/// The menu bar.
pub fn bar() -> gio::Menu {
    let file = gio::Menu::new();
    file.append_section(
        None,
        &section(&[("_Nuovo", "win.new"), ("_Apri…", "win.open")]),
    );
    file.append_section(
        None,
        &section(&[("_Salva", "win.save"), ("Salva _con nome…", "win.save-as")]),
    );
    file.append_section(None, &section(&[("_Chiudi", "window.close")]));

    let edit = gio::Menu::new();
    edit.append_section(
        None,
        &section(&[("_Annulla", "win.undo"), ("_Ripeti", "win.redo")]),
    );
    edit.append_section(None, &clipboard());
    edit.append_section(None, &section(&[("_Seleziona tutto", "win.select-all")]));

    let view = section(&[
        ("_Ingrandisci", "win.zoom-in"),
        ("_Riduci", "win.zoom-out"),
        ("_Dimensione reale", "win.zoom-reset"),
    ]);

    let bar = gio::Menu::new();
    bar.append_submenu(Some("_File"), &file);
    bar.append_submenu(Some("_Modifica"), &edit);
    bar.append_submenu(Some("F_ormato"), &formats());
    bar.append_submenu(Some("_Visualizza"), &view);
    bar
}

/// The menu of the right button.
pub fn context() -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append_section(None, &clipboard());
    menu.append_section(None, &formats());
    menu.append_section(None, &section(&[("Seleziona _tutto", "win.select-all")]));
    menu
}
