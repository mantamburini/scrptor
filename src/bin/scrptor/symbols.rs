//! The window with the signs that are not on the keyboard.

use std::rc::Rc;

use adw::prelude::*;
use gtk::accessible::Relation;

use crate::i18n::tr;

/// The groups, with the label of their name.
const GROUPS: [(&str, &str); 7] = [
    ("symbols-punctuation", "«»“”„‘’‚‹›–—…·•¡¿§¶†‡′″‰¦№ªº"),
    ("symbols-currency", "€£¥¢₤₿©®™℗"),
    (
        "symbols-maths",
        "±×÷−≠≈≡≤≥<>∞√∑∏∫∂∆∇∈∉∋⊂⊃⊆⊇∪∩∅∀∃¬∧∨∝∠⊥∥°½⅓⅔¼¾⅛¹²³⁴ⁿ₀₁₂₃",
    ),
    ("symbols-arrows", "←→↑↓↔↕⇐⇒⇑⇓⇔↦↩↪⟶⟵"),
    (
        "symbols-greek",
        "αβγδεζηθικλμνξοπρσςτυφχψωΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩ",
    ),
    (
        "symbols-accents",
        "ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÑÒÓÔÕÖØŒÙÚÛÜÝàáâãäåæçèéêëìíîïñòóôõöøœùúûüýÿßǽčšžłő",
    ),
    ("symbols-shapes", "■□▪▫▲△▼▽◆◇●○★☆✓✗✠☩☧℣℟♩♪♫♭♮♯☎✉☞♠♣♥♦"),
];

/// Calls `chosen` with the sign that is clicked, and closes.
pub fn dialog(chosen: impl Fn(&str) + 'static) -> adw::Dialog {
    let chosen = Rc::new(chosen);
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_start(12)
        .margin_end(12)
        .margin_bottom(12)
        .build();
    let dialog = adw::Dialog::builder()
        .title(tr("symbols-title"))
        .content_width(560)
        .content_height(560)
        .build();
    for (name, signs) in GROUPS {
        let title = gtk::Label::builder()
            .label(tr(name))
            .halign(gtk::Align::Start)
            .margin_top(6)
            .css_classes(["heading"])
            .build();
        content.append(&title);
        let grid = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(14)
            .min_children_per_line(6)
            .homogeneous(true)
            .build();
        grid.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        for sign in signs.chars() {
            let sign = sign.to_string();
            let label = gtk::Label::builder()
                .label(&sign)
                .css_classes(["title-4"])
                .build();
            let child = gtk::FlowBoxChild::builder().child(&label).build();
            child.set_tooltip_text(Some(&format!("U+{:04X}", code(&sign))));
            grid.append(&child);
        }
        let (chosen, window) = (chosen.clone(), dialog.downgrade());
        grid.connect_child_activated(move |_, child| {
            if let Some(label) = child.child().and_downcast::<gtk::Label>() {
                if let Some(window) = window.upgrade() {
                    window.close();
                }
                chosen(&label.label());
            }
        });
        content.append(&grid);
    }
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&content)
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&scrolled));
    dialog.set_child(Some(&view));
    dialog
}

fn code(sign: &str) -> u32 {
    sign.chars().next().map_or(0, u32::from)
}
