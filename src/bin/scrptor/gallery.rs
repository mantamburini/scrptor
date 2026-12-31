//! The window with the templates of the program, each with a picture of its first page.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::accessible::Property;
use gtk::{gio, glib};
use scrptor::engine::{Engine, render};
use scrptor::templates::Template;

use crate::i18n::tr;
use crate::page_view::texture;

/// How large the pictures are on the screen.
const WIDTH: i32 = 168;
const HEIGHT: i32 = 238;

/// What was chosen.
pub enum Chosen {
    Own(Template),
    Universe,
}

/// A picture with a name and a few words under it.
fn card(picture: &gtk::Widget, name: &str, about: &str) -> gtk::Box {
    picture.set_size_request(WIDTH, HEIGHT);
    picture.add_css_class("sheet");
    let card = gtk::Box::new(gtk::Orientation::Vertical, 4);
    // Alone in its line, in a narrow window, it would be stretched.
    let sheet = adw::Clamp::builder()
        .child(picture)
        .maximum_size(WIDTH)
        .tightening_threshold(WIDTH)
        .build();
    card.append(&sheet);
    let name = gtk::Label::builder()
        .label(tr(name))
        .css_classes(["heading"])
        .margin_top(6)
        .build();
    let about = gtk::Label::builder()
        .label(tr(about))
        .css_classes(["caption", "dim-label"])
        .wrap(true)
        .max_width_chars(20)
        .justify(gtk::Justification::Center)
        .build();
    card.append(&name);
    card.append(&about);
    card
}

/// Asks for a template: a click or Enter takes it.
pub async fn choose(window: &adw::ApplicationWindow, language: &str) -> Option<Chosen> {
    let list = gtk::FlowBox::builder()
        .css_classes(["gallery"])
        .homogeneous(true)
        .max_children_per_line(3)
        .min_children_per_line(1)
        .column_spacing(12)
        .row_spacing(12)
        .activate_on_single_click(true)
        .build();
    list.update_property(&[Property::Label(&tr("template-title"))]);
    let texts = Template::ALL.map(|template| template.text(language));
    let pictures = Template::ALL.map(|template| {
        let picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Fill)
            .build();
        let (name, about) = match template {
            Template::Letter => ("template-letter", "template-letter-about"),
            Template::Report => ("template-report", "template-report-about"),
            Template::Article => ("template-article", "template-article-about"),
            Template::Book => ("template-book", "template-book-about"),
        };
        list.append(&card(picture.upcast_ref(), name, about));
        picture
    });
    let more = gtk::Image::builder()
        .icon_name("system-search-symbolic")
        .pixel_size(48)
        .build();
    list.append(&card(
        more.upcast_ref(),
        "template-universe",
        "template-universe-about",
    ));

    let content = adw::ToolbarView::new();
    content.add_top_bar(&adw::HeaderBar::new());
    let scroller = gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .build();
    content.set_content(Some(&scroller));
    let dialog = adw::Dialog::builder()
        .title(tr("template-title"))
        .content_width(720)
        .child(&content)
        .build();

    // The pages are drawn while the window opens. The chapters of the book are not there:
    // its first page is the cover.
    glib::spawn_future_local(async move {
        let scale = f64::from(pictures[0].scale_factor());
        let drawn = gio::spawn_blocking(move || {
            texts.map(|text| {
                let layout = Engine::new(None).layout_anyway(text, Vec::new()).ok()?.0;
                let page = layout.document.pages().first()?;
                let width = page.frame.width().to_pt();
                Some(render(page, f64::from(WIDTH) / width * scale))
            })
        });
        for (picture, image) in pictures.iter().zip(drawn.await.into_iter().flatten()) {
            picture.set_paintable(image.map(texture).as_ref());
        }
    });

    let (answer, wait) = async_channel::bounded(1);
    let answer = Rc::new(RefCell::new(Some(answer)));
    let send = answer.clone();
    let window_of_list = dialog.clone();
    list.connect_child_activated(move |_, child| {
        if let Some(answer) = send.take() {
            let own = Template::ALL.get(child.index() as usize).copied();
            _ = answer.try_send(own.map_or(Chosen::Universe, Chosen::Own));
        }
        window_of_list.close();
    });
    // Without a choice nobody is left to answer.
    dialog.connect_closed(move |_| drop(answer.take()));
    dialog.present(Some(window));
    if let Some(first) = list.child_at_index(0) {
        list.select_child(&first);
        // As with the Tab key: with `grab_focus` the list does not know where it is, and the
        // arrows do nothing.
        list.child_focus(gtk::DirectionType::TabForward);
    }
    wait.recv().await.ok()
}
