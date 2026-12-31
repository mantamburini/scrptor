//! The window with the settings of the whole document.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};
use scrptor::engine::font_families;
use scrptor::model::{Look, Looks};
use scrptor::settings::{self, Margins, NUMBER_PLACES, Setting, Settings};

use crate::i18n::{number, tr, tr_with};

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

const HEADING_NUMBERINGS: [(&str, &str); 5] = [
    ("1.", "1. · 1.1."),
    ("1.1", "1 · 1.1"),
    ("1.a", "1 · 1.a"),
    ("I.1", "I · I.1"),
    ("A.1", "A · A.1"),
];

const LIST_NUMBERINGS: [(&str, &str); 6] = [
    ("1.", "1. · 1."),
    ("1.a.i.", "1. · a. · i."),
    ("1)a)i)", "1) · a) · i)"),
    ("a)", "a) · a)"),
    ("A.1.", "A. · 1."),
    ("I.A.1.", "I. · A. · 1."),
];

const BULLETS: [(&str, &str); 5] = [
    (settings::BULLETS, "• · ‣ · –"),
    ("•", "•"),
    ("–", "–"),
    ("•◦", "• · ◦"),
    ("■□", "■ · □"),
];

/// A row with a line of text.
fn line(title: &str, current: Option<&str>, change: impl Fn(String) + 'static) -> adw::EntryRow {
    let title = match current {
        Some(_) => title.to_owned(),
        None => format!("{title} ({})", tr("setup-by-code")),
    };
    let row = adw::EntryRow::builder()
        .title(title)
        .text(current.unwrap_or(""))
        .build();
    row.connect_changed(move |row| change(row.text().into()));
    row
}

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
    enter_applies(&row);
    row.set_title(title);
    row.set_digits(match step {
        _ if step < 0.1 => 2,
        _ if step < 1.0 => 1,
        _ => 0,
    });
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

/// Shows each font of the list with its own letters.
fn with_fonts(row: adw::ComboRow) -> adw::ComboRow {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let name = item.item().and_downcast::<gtk::StringObject>();
        let name = name.map_or_else(String::new, |n| n.string().into());
        let label = gtk::Label::builder()
            .label(&name)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(28)
            .build();
        let letters = gtk::pango::AttrList::new();
        letters.insert(gtk::pango::AttrString::new_family(&name));
        letters.insert(gtk::pango::AttrFloat::new_scale(1.15));
        label.set_attributes(Some(&letters));
        item.set_child(Some(&label));
    });
    row.set_list_factory(Some(&factory));
    row
}

/// The installed fonts, as options.
fn fonts() -> Vec<(String, String)> {
    let mut fonts = font_families();
    fonts.sort_by_key(|name| name.to_lowercase());
    fonts.into_iter().map(|name| (name.clone(), name)).collect()
}

/// A row to choose a colour.
fn colour(title: &str, current: &str, change: impl Fn(String) + 'static) -> adw::ActionRow {
    let dialog = gtk::ColorDialog::builder().with_alpha(false).build();
    let button = gtk::ColorDialogButton::builder()
        .dialog(&dialog)
        .valign(gtk::Align::Center)
        .build();
    button.set_rgba(&gdk::RGBA::parse(current).unwrap_or(gdk::RGBA::BLACK));
    button.connect_rgba_notify(move |button| change(hex(&button.rgba())));
    let row = adw::ActionRow::builder().title(title).build();
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));
    row
}

pub fn hex(color: &gdk::RGBA) -> String {
    let byte = |part: f32| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        byte(color.red()),
        byte(color.green()),
        byte(color.blue())
    )
}

/// Enter in a number confirms the window, as in the other fields.
pub fn enter_applies(row: &adw::SpinRow) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(|keys, key, _, _| {
        if !matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
            return glib::Propagation::Proceed;
        }
        if let Some(row) = keys.widget().and_downcast::<adw::SpinRow>() {
            row.update();
            row.activate_default();
        }
        glib::Propagation::Stop
    });
    row.add_controller(keys);
}

/// Asks for the look of some text and returns what changes.
pub async fn ask_character(
    window: &adw::ApplicationWindow,
    looks: &Looks,
    settings: &Settings,
) -> Vec<Look> {
    let wanted = Rc::new(RefCell::new(looks.clone()));
    let mut options = vec![(String::new(), tr("character-same"))];
    options.extend(fonts());
    let font = with_fonts(choice(
        &tr("setup-font"),
        options,
        Some(looks.font.as_deref().unwrap_or("")),
        {
            let wanted = wanted.clone();
            move |font| wanted.borrow_mut().font = Some(font).filter(|f| !f.is_empty())
        },
    ));
    let document_size = settings.size.unwrap_or(11.0);
    let size = amount(
        &tr("setup-size"),
        (4.0, 200.0, 0.5),
        Some(looks.size.unwrap_or(document_size)),
        document_size,
        {
            let wanted = wanted.clone();
            // The document's own size is no change at all.
            move |size| {
                wanted.borrow_mut().size = Some(size).filter(|s| (s - document_size).abs() > 0.01);
            }
        },
    );
    let color = colour(
        &tr("setup-colour"),
        looks.color.as_deref().unwrap_or("#000000"),
        {
            let wanted = wanted.clone();
            move |color| wanted.borrow_mut().color = Some(color).filter(|c| c != "#000000")
        },
    );
    let rows = group(
        "",
        &[font.upcast_ref(), size.upcast_ref(), color.upcast_ref()],
    );
    let dialog = adw::AlertDialog::new(Some(&tr("character-title")), None);
    dialog.set_extra_child(Some(&rows));
    dialog.add_responses(&[
        ("cancel", &tr("answer-cancel")),
        ("apply", &tr("link-apply")),
    ]);
    dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("apply"));
    dialog.set_focus(Some(&size));
    dialog.set_close_response("cancel");
    if dialog.choose_future(Some(window)).await != "apply" {
        return Vec::new();
    }
    size.update();
    let new = wanted.borrow().clone();
    let mut changes = Vec::new();
    if new.font != looks.font {
        changes.push(Look::Font(new.font));
    }
    if new.size != looks.size {
        changes.push(Look::Size(new.size));
    }
    if new.color != looks.color {
        changes.push(Look::Color(new.color));
    }
    changes
}

/// Builds the window; every change is passed to `apply` at once. `file` is the name of the
/// file with the settings, if it is not the one being written.
pub fn dialog(
    settings: &Settings,
    file: Option<&str>,
    apply: impl Fn(Setting) + 'static,
) -> adw::PreferencesDialog {
    let apply: Apply = Rc::new(apply);
    let send = |make: fn(String) -> Setting| {
        let apply = apply.clone();
        move |value: String| apply(make(value))
    };

    let paper = choice(
        &tr("setup-paper"),
        PAPERS
            .map(|(value, label)| (value.to_owned(), number(label)))
            .to_vec(),
        settings.paper.as_deref(),
        send(Setting::Paper),
    );
    let landscape = switch(&tr("setup-landscape"), settings.landscape, {
        let apply = apply.clone();
        move |on| apply(Setting::Landscape(on))
    });
    let columns = amount(
        &tr("setup-columns"),
        (1.0, 6.0, 1.0),
        settings.columns.map(|c| c as f64),
        1.0,
        {
            let apply = apply.clone();
            move |count| apply(Setting::Columns(count as usize))
        },
    );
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

    let font = with_fonts(choice(
        &tr("setup-font"),
        fonts(),
        settings.font.as_deref(),
        send(Setting::Font),
    ));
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
    let when = [
        ("auto", "hyphens-auto"),
        ("true", "hyphens-always"),
        ("false", "hyphens-never"),
    ];
    let hyphenate = choice(
        &tr("setup-hyphens"),
        when.map(|(value, label)| (value.to_owned(), tr(label)))
            .to_vec(),
        settings.hyphenate.as_deref(),
        send(Setting::Hyphenate),
    );
    let leading = amount(
        &tr("setup-leading"),
        (0.0, 3.0, 0.05),
        settings.leading,
        0.65,
        {
            let apply = apply.clone();
            move |em| apply(Setting::Leading(em))
        },
    );
    let spacing = amount(
        &tr("setup-spacing"),
        (0.0, 6.0, 0.1),
        settings.spacing,
        1.2,
        {
            let apply = apply.clone();
            move |em| apply(Setting::Spacing(em))
        },
    );
    let indent = amount(
        &tr("setup-indent"),
        (0.0, 10.0, 0.5),
        settings.indent,
        0.0,
        {
            let apply = apply.clone();
            move |em| apply(Setting::Indent(em))
        },
    );

    let places = NUMBER_PLACES
        .iter()
        .zip([
            "place-bottom-left",
            "place-bottom-center",
            "place-bottom-right",
            "place-top-left",
            "place-top-center",
            "place-top-right",
        ])
        .map(|(value, label)| ((*value).to_owned(), tr(label).replace('_', "")))
        .collect();
    let place = choice(
        &tr("setup-number-place"),
        places,
        settings.number_place.as_deref(),
        send(Setting::NumberPlace),
    );
    let header = line(
        &tr("setup-header"),
        settings.header.as_deref(),
        send(Setting::Header),
    );
    let footer = line(
        &tr("setup-footer"),
        settings.footer.as_deref(),
        send(Setting::Footer),
    );

    let mut patterns = vec![(String::new(), tr("setup-no-numbers"))];
    patterns.extend(pairs(&HEADING_NUMBERINGS));
    let heading_numbering = choice(
        &tr("setup-heading-numbering"),
        patterns,
        settings.heading_numbering.as_deref(),
        send(Setting::HeadingNumbering),
    );
    let list_numbering = choice(
        &tr("setup-list-numbering"),
        pairs(&LIST_NUMBERINGS),
        settings.list_numbering.as_deref(),
        send(Setting::ListNumbering),
    );
    let bullets = choice(
        &tr("setup-bullets"),
        pairs(&BULLETS),
        settings.bullets.as_deref(),
        send(Setting::Bullets),
    );
    let mut heading_fonts = vec![(String::new(), tr("setup-heading-same"))];
    heading_fonts.extend(fonts());
    let heading_font = with_fonts(choice(
        &tr("setup-font"),
        heading_fonts,
        settings.heading_font.as_deref(),
        send(Setting::HeadingFont),
    ));
    let heading_color = colour(
        &tr("setup-colour"),
        settings.heading_color.as_deref().unwrap_or("#000000"),
        send(Setting::HeadingColor),
    );

    let sheet = |icon: &str, title: &str| {
        adw::PreferencesPage::builder()
            .icon_name(icon)
            .title(tr(title))
            .build()
    };
    let page = sheet("scrptor-page-symbolic", "setup-page");
    let text = sheet("scrptor-text-symbolic", "setup-text");
    let titles = sheet("scrptor-heading-symbolic", "setup-tab-headings");
    let around = sheet("scrptor-edges-symbolic", "setup-tab-edges");
    page.add(&group(
        &tr("setup-page"),
        &[
            paper.upcast_ref(),
            landscape.upcast_ref(),
            columns.upcast_ref(),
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
    text.add(&group(
        &tr("setup-text"),
        &[
            font.upcast_ref(),
            size.upcast_ref(),
            language.upcast_ref(),
            justify.upcast_ref(),
            hyphenate.upcast_ref(),
            leading.upcast_ref(),
            spacing.upcast_ref(),
            indent.upcast_ref(),
        ],
    ));
    titles.add(&group(
        &tr("setup-headings"),
        &[
            heading_numbering.upcast_ref(),
            heading_font.upcast_ref(),
            heading_color.upcast_ref(),
        ],
    ));
    titles.add(&group(
        &tr("setup-lists"),
        &[list_numbering.upcast_ref(), bullets.upcast_ref()],
    ));
    let edges = group(
        &tr("setup-edges"),
        &[
            numbering.upcast_ref(),
            place.upcast_ref(),
            header.upcast_ref(),
            footer.upcast_ref(),
        ],
    );
    edges.set_description(Some(&tr("setup-edges-use")));
    around.add(&edges);
    let dialog = adw::PreferencesDialog::builder()
        .title(tr("setup-title"))
        .content_width(680)
        .build();
    for page in [&page, &text, &titles, &around] {
        if let Some(file) = file {
            // Said on every page, because each is seen alone.
            page.set_description(&tr_with("setup-file", "file", file));
        }
        dialog.add(page);
    }
    dialog.set_focus(Some(&paper));
    // Numbers just typed count even without Enter.
    let numbers = [
        columns, top, bottom, left, right, size, leading, spacing, indent,
    ];
    dialog.connect_closed(move |_| numbers.iter().for_each(adw::SpinRow::update));
    dialog
}
