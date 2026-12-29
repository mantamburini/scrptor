//! The window with the settings of the whole document.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use scrptor::engine::font_families;
use scrptor::settings::{Margins, Setting, Settings};

use crate::i18n::tr;

/// What applies a change to the document.
type Apply = Rc<dyn Fn(Setting)>;

const PAPERS: [(&str, &str); 9] = [
    ("a3", "A3 (29.7 × 42 cm)"),
    ("a4", "A4 (21 × 29.7 cm)"),
    ("a5", "A5 (14.8 × 21 cm)"),
    ("a6", "A6 (10.5 × 14.8 cm)"),
    ("iso-b5", "B5 (17.6 × 25 cm)"),
    ("us-letter", "US Letter (21.6 × 27.9 cm)"),
    ("us-legal", "US Legal (21.6 × 35.6 cm)"),
    ("presentation-16-9", "16:9"),
    ("presentation-4-3", "4:3"),
];

/// Every language under its own name, so there is nothing to translate.
const LANGUAGES: [(&str, &str); 25] = [
    ("ca", "Català"),
    ("cs", "Čeština"),
    ("da", "Dansk"),
    ("de", "Deutsch"),
    ("et", "Eesti"),
    ("en", "English"),
    ("es", "Español"),
    ("fr", "Français"),
    ("hr", "Hrvatski"),
    ("it", "Italiano"),
    ("la", "Latina"),
    ("hu", "Magyar"),
    ("nl", "Nederlands"),
    ("nb", "Norsk bokmål"),
    ("pl", "Polski"),
    ("pt", "Português"),
    ("ro", "Română"),
    ("sk", "Slovenčina"),
    ("sl", "Slovenščina"),
    ("fi", "Suomi"),
    ("sv", "Svenska"),
    ("tr", "Türkçe"),
    ("el", "Ελληνικά"),
    ("ru", "Русский"),
    ("uk", "Українська"),
];

const NUMBERINGS: [(&str, &str); 4] = [
    ("1", "1, 2, 3"),
    ("1 / 1", "1 / 9, 2 / 9"),
    ("— 1 —", "— 1 —"),
    ("i", "i, ii, iii"),
];

/// A row to choose one of `options`: pairs of a value and its label.
///
/// A value that is not among them is added to the list; an unknown one is shown as
/// set by code, and is only replaced if something else is chosen.
fn choice(
    title: &str,
    mut options: Vec<(String, String)>,
    current: Option<&str>,
    change: impl Fn(String) + 'static,
) -> adw::ComboRow {
    let position = |options: &[(String, String)], value: &str| {
        options
            .iter()
            .position(|(v, _)| v.eq_ignore_ascii_case(value))
    };
    let selected = match current {
        Some(value) => position(&options, value).unwrap_or_else(|| {
            options.push((value.to_owned(), value.to_owned()));
            options.len() - 1
        }),
        None => options.len(),
    };
    let mut labels: Vec<String> = options.iter().map(|(_, label)| label.clone()).collect();
    if current.is_none() {
        labels.push(tr("setup-by-code"));
    }
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let row = adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(&labels))
        .expression(gtk::PropertyExpression::new(
            gtk::StringObject::static_type(),
            gtk::Expression::NONE,
            "string",
        ))
        .enable_search(options.len() > 20)
        .selected(selected as u32)
        .build();
    row.connect_selected_notify(move |row| {
        if let Some((value, _)) = options.get(row.selected() as usize) {
            change(value.clone());
        }
    });
    row
}

fn pairs(options: &[(&str, &str)]) -> Vec<(String, String)> {
    let own = |(value, label): &(&str, &str)| ((*value).to_owned(), (*label).to_owned());
    options.iter().map(own).collect()
}

/// A row with a number.
fn amount(
    title: &str,
    (from, to, step): (f64, f64, f64),
    current: Option<f64>,
    default: f64,
    change: impl Fn(f64) + 'static,
) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(from, to, step);
    row.set_title(title);
    row.set_digits(if step < 0.1 { 2 } else { 1 });
    // A value outside of the range is shown, not corrected.
    let value = current.unwrap_or(default);
    row.adjustment().set_lower(from.min(value));
    row.adjustment().set_upper(to.max(value));
    row.set_value(value);
    if current.is_none() {
        row.set_subtitle(&tr("setup-by-code"));
    }
    row.connect_value_notify(move |row| {
        row.set_subtitle("");
        change(row.value());
    });
    row
}

fn switch(title: &str, current: Option<bool>, change: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder()
        .title(title)
        .active(current.unwrap_or(false))
        .build();
    if current.is_none() {
        row.set_subtitle(&tr("setup-by-code"));
    }
    row.connect_active_notify(move |row| {
        row.set_subtitle("");
        change(row.is_active());
    });
    row
}

fn group(title: &str, rows: &[&gtk::Widget]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();
    for row in rows {
        group.add(*row);
    }
    group
}

/// Builds the window; every change is passed to `apply` at once.
pub fn dialog(settings: &Settings, apply: impl Fn(Setting) + 'static) -> adw::PreferencesDialog {
    let apply: Apply = Rc::new(apply);
    let send = |make: fn(String) -> Setting| {
        let apply = apply.clone();
        move |value: String| apply(make(value))
    };

    let paper = choice(
        &tr("setup-paper"),
        pairs(&PAPERS),
        settings.paper.as_deref(),
        send(Setting::Paper),
    );
    let landscape = switch(&tr("setup-landscape"), settings.landscape, {
        let apply = apply.clone();
        move |on| apply(Setting::Landscape(on))
    });
    let mut numberings = vec![(String::new(), tr("setup-no-numbers"))];
    numberings.extend(pairs(&NUMBERINGS));
    let numbering = choice(
        &tr("setup-numbering"),
        numberings,
        settings.numbering.as_deref(),
        send(Setting::Numbering),
    );

    let even = Margins {
        top: 2.5,
        bottom: 2.5,
        left: 2.5,
        right: 2.5,
    };
    let margins = Rc::new(Cell::new(settings.margins.unwrap_or(even)));
    let side = |label: String, get: fn(&mut Margins) -> &mut f64| {
        let (margins, apply) = (margins.clone(), apply.clone());
        let current = settings.margins.map(|mut m| *get(&mut m));
        amount(&label, (0.0, 20.0, 0.1), current, 2.5, move |value| {
            let mut all = margins.get();
            *get(&mut all) = value;
            margins.set(all);
            apply(Setting::Margins(all));
        })
    };
    let top = side(tr("setup-top"), |m| &mut m.top);
    let bottom = side(tr("setup-bottom"), |m| &mut m.bottom);
    let left = side(tr("setup-left"), |m| &mut m.left);
    let right = side(tr("setup-right"), |m| &mut m.right);

    let mut fonts = font_families();
    fonts.sort_by_key(|name| name.to_lowercase());
    let font = choice(
        &tr("setup-font"),
        fonts.into_iter().map(|name| (name.clone(), name)).collect(),
        settings.font.as_deref(),
        send(Setting::Font),
    );
    let size = amount(&tr("setup-size"), (4.0, 96.0, 0.5), settings.size, 11.0, {
        let apply = apply.clone();
        move |points| apply(Setting::Size(points))
    });
    let language = choice(
        &tr("setup-language"),
        pairs(&LANGUAGES),
        settings.language.as_deref(),
        send(Setting::Language),
    );
    language.set_subtitle(&tr("setup-language-use"));
    let justify = switch(&tr("setup-justify"), settings.justify, {
        let apply = apply.clone();
        move |on| apply(Setting::Justify(on))
    });
    let leading = amount(
        &tr("setup-leading"),
        (0.0, 3.0, 0.05),
        settings.leading,
        0.65,
        move |em| apply(Setting::Leading(em)),
    );

    let page = adw::PreferencesPage::new();
    page.add(&group(
        &tr("setup-page"),
        &[
            paper.upcast_ref(),
            landscape.upcast_ref(),
            numbering.upcast_ref(),
        ],
    ));
    page.add(&group(
        &tr("setup-margins"),
        &[
            top.upcast_ref(),
            bottom.upcast_ref(),
            left.upcast_ref(),
            right.upcast_ref(),
        ],
    ));
    page.add(&group(
        &tr("setup-text"),
        &[
            font.upcast_ref(),
            size.upcast_ref(),
            language.upcast_ref(),
            justify.upcast_ref(),
            leading.upcast_ref(),
        ],
    ));
    let dialog = adw::PreferencesDialog::builder()
        .title(tr("setup-title"))
        .content_width(520)
        .build();
    dialog.add(&page);
    // Numbers just typed count even without Enter.
    let numbers = [top, bottom, left, right, size, leading];
    dialog.connect_closed(move |_| numbers.iter().for_each(adw::SpinRow::update));
    dialog
}
