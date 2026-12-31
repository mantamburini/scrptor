//! A small window to go to a file of the folder by a few letters of its name.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use scrptor::folder::{files, fit, name};

use crate::i18n::tr;

/// How many files are listed: who wants another one goes on writing.
const MOST: usize = 50;

/// The files with their names in the folder, and those that fit.
struct Found {
    all: Vec<(PathBuf, String)>,
    shown: Vec<PathBuf>,
    /// The letters they were looked for with.
    wanted: glib::GString,
}

fn row(path: &Path, inside: &str) -> gtk::ListBoxRow {
    let title = gtk::Label::builder()
        .label(name(path))
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .xalign(0.0)
        .build();
    let above = Path::new(inside).parent().unwrap_or(Path::new(""));
    let about = gtk::Label::builder()
        .label(above.display().to_string())
        .ellipsize(gtk::pango::EllipsizeMode::Start)
        .xalign(1.0)
        .hexpand(true)
        .css_classes(["dim-label", "caption"])
        .build();
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    content.append(&title);
    content.append(&about);
    let row = gtk::ListBoxRow::builder().child(&content).build();
    row.update_property(&[gtk::accessible::Property::Label(inside)]);
    row
}

/// Asks for a file of `folder`. Those of `last`, from the most recent, come first.
pub async fn ask(
    window: &adw::ApplicationWindow,
    folder: PathBuf,
    last: Vec<PathBuf>,
) -> Option<PathBuf> {
    let search = gtk::SearchEntry::builder()
        .placeholder_text(tr("go-to-search"))
        .search_delay(0)
        .build();
    let list = gtk::ListBox::builder()
        .css_classes(["navigation-sidebar"])
        .selection_mode(gtk::SelectionMode::Browse)
        .build();
    let nothing = gtk::Label::builder()
        .label(tr("go-to-nothing"))
        .margin_top(24)
        .css_classes(["dim-label"])
        .build();
    let scroller = gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build();
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    content.append(&search);
    content.append(&scroller);
    let dialog = adw::Dialog::builder()
        .title(tr("go-to-title"))
        .content_width(520)
        .content_height(420)
        .child(&content)
        .focus_widget(&search)
        .build();

    let found = Rc::new(RefCell::new(Found {
        all: Vec::new(),
        shown: Vec::new(),
        wanted: glib::GString::new(),
    }));
    let update = {
        let (found, search, list) = (found.clone(), search.clone(), list.clone());
        Rc::new(move || {
            let mut found = found.borrow_mut();
            let wanted = search.text();
            let mut fits: Vec<_> = found
                .all
                .iter()
                .enumerate()
                .filter_map(|(place, (_, inside))| Some((fit(&wanted, inside)?, place)))
                .collect();
            fits.sort_unstable();
            fits.truncate(MOST);
            while let Some(row) = list.row_at_index(0) {
                list.remove(&row);
            }
            let shown = fits.iter().map(|(_, place)| &found.all[*place]);
            for (path, inside) in shown.clone() {
                list.append(&row(path, inside));
            }
            found.shown = shown.map(|(path, _)| path.clone()).collect();
            found.wanted = wanted;
            list.select_row(list.row_at_index(0).as_ref());
        })
    };
    let changed = update.clone();
    search.connect_search_changed(move |_| changed());

    // With letters in the field, it would only be emptied.
    let leaving = dialog.downgrade();
    search.connect_stop_search(move |_| {
        if let Some(dialog) = leaving.upgrade() {
            dialog.close();
        }
    });
    let (sender, chosen) = async_channel::bounded(1);
    let choose = {
        let (found, dialog) = (found.clone(), dialog.clone());
        move |row: Option<gtk::ListBoxRow>| {
            let index = row.and_then(|row| usize::try_from(row.index()).ok());
            let path = index.and_then(|index| found.borrow().shown.get(index).cloned());
            if let Some(path) = path {
                let _ = sender.try_send(Some(path));
                dialog.close();
            }
        }
    };
    let (by_enter, rows, last_letters) = (choose.clone(), list.clone(), update.clone());
    let seen = found.clone();
    search.connect_activate(move |search| {
        // The last letters may have been typed right now.
        let old = seen.borrow().wanted != search.text();
        if old {
            last_letters();
        }
        by_enter(rows.selected_row());
    });
    list.connect_row_activated(move |_, row| choose(Some(row.clone())));
    // The arrows go through the list while one is writing.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let rows = list.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        let step = match key {
            gdk::Key::Down | gdk::Key::KP_Down => 1,
            gdk::Key::Up | gdk::Key::KP_Up => -1,
            gdk::Key::Page_Down => 8,
            gdk::Key::Page_Up => -8,
            _ => return glib::Propagation::Proceed,
        };
        let count = std::iter::successors(rows.first_child(), |c| c.next_sibling()).count();
        let now = rows.selected_row().map_or(-1, |row| row.index());
        let next = (now + step).clamp(0, (count as i32 - 1).max(0));
        if let Some(row) = rows.row_at_index(next) {
            rows.select_row(Some(&row));
            // In sight, without taking the keyboard from the field.
            if let (Some(bounds), Some(view)) = (
                row.compute_bounds(&rows),
                rows.parent().and_then(|v| v.parent()),
            ) && let Some(view) = view.downcast_ref::<gtk::ScrolledWindow>()
            {
                let (top, height) = (f64::from(bounds.y()), f64::from(bounds.height()));
                view.vadjustment().clamp_page(top, top + height);
            }
        }
        glib::Propagation::Stop
    });
    search.add_controller(keys);
    let (closing, closed) = async_channel::bounded(1);
    dialog.connect_closed(move |_| {
        let _ = closing.try_send(());
    });
    dialog.present(Some(window));

    let inside = folder.clone();
    let all = gio::spawn_blocking(move || files(&folder)).await;
    let mut all: Vec<_> = all
        .unwrap_or_default()
        .into_iter()
        .map(|path| {
            let own = path.strip_prefix(&inside).unwrap_or(&path);
            let own = own.to_string_lossy().into_owned();
            (path, own)
        })
        .collect();
    all.sort_by_key(|(path, _)| last.iter().position(|p| p == path).unwrap_or(last.len()));
    found.borrow_mut().all = all;
    list.set_placeholder(Some(&nothing));
    update();
    let _ = closed.recv().await;
    chosen.try_recv().ok().flatten()
}
