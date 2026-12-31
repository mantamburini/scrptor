//! A window to choose something from a list by typing part of it.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::tr;

/// Asks to choose among `items`, pairs of a text and of what it is; the answer is the
/// position in the list.
pub async fn pick(
    window: &adw::ApplicationWindow,
    title: &str,
    items: &[(String, String)],
    action: &str,
) -> Option<usize> {
    let search = gtk::SearchEntry::builder()
        .placeholder_text(tr("pick-search"))
        .build();
    let list = gtk::ListBox::builder()
        .css_classes(["boxed-list"])
        .valign(gtk::Align::Start)
        .selection_mode(gtk::SelectionMode::Browse)
        .build();
    for (text, about) in items {
        let row = adw::ActionRow::builder()
            .title(gtk::glib::markup_escape_text(text))
            .subtitle(gtk::glib::markup_escape_text(about))
            .activatable(true)
            .build();
        list.append(&row);
    }
    let words: Vec<String> = items
        .iter()
        .map(|(text, about)| format!("{text} {about}").to_lowercase())
        .collect();
    let query = search.clone();
    list.set_filter_func(move |row| {
        let query = query.text().to_lowercase();
        let text = usize::try_from(row.index()).ok().and_then(|i| words.get(i));
        text.is_none_or(|text| query.split_whitespace().all(|word| text.contains(word)))
    });
    let scroller = gtk::ScrolledWindow::builder()
        .child(&list)
        .min_content_height(320)
        .min_content_width(420)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&search);
    content.append(&scroller);

    let dialog = adw::AlertDialog::new(Some(title), None);
    dialog.set_extra_child(Some(&content));
    dialog.add_responses(&[("cancel", &tr("answer-cancel")), ("apply", action)]);
    dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("apply"));
    dialog.set_close_response("cancel");
    dialog.set_focus(Some(&search));

    // The first one that fits is always selected: Enter takes it.
    let first = |list: &gtk::ListBox| {
        let mut index = 0;
        while let Some(row) = list.row_at_index(index) {
            if row.is_child_visible() {
                list.select_row(Some(&row));
                return;
            }
            index += 1;
        }
        list.unselect_all();
    };
    first(&list);
    let (filtered, seen) = (list.clone(), RefCell::new(gtk::glib::GString::new()));
    let update = Rc::new(move |search: &gtk::SearchEntry| {
        if seen.replace(search.text()) != search.text() {
            filtered.invalidate_filter();
            first(&filtered);
        }
    });
    let changed = update.clone();
    search.connect_search_changed(move |search| changed(search));
    let (sender, chosen) = async_channel::bounded(1);
    let by_enter = (sender.clone(), dialog.clone());
    search.connect_activate(move |search| {
        // The last letters may have been typed right now.
        update(search);
        let _ = by_enter.0.try_send(());
        by_enter.1.close();
    });
    // The field takes Escape for itself.
    let left = dialog.downgrade();
    search.connect_stop_search(move |_| {
        if let Some(dialog) = left.upgrade() {
            dialog.close();
        }
    });
    let by_click = (sender, dialog.clone());
    list.connect_row_activated(move |_, _| {
        let _ = by_click.0.try_send(());
        by_click.1.close();
    });
    let answer = dialog.choose_future(Some(window)).await;
    (answer == "apply" || chosen.try_recv().is_ok())
        .then(|| list.selected_row())
        .flatten()
        .and_then(|row| usize::try_from(row.index()).ok())
}
