//! The menus in a window that is too narrow for their bar: one button with all of them.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::i18n::tr;

/// What goes beside the bar: the buttons of the window and something of the title.
const BESIDE: i32 = 180;

/// The bar of the menus or, when it does not fit, the button. One of the two is seen.
#[derive(Clone)]
pub struct Menus {
    bar: gtk::PopoverMenuBar,
    button: gtk::MenuButton,
    model: gio::Menu,
    /// The one menu that Alt with its letter opened from the button.
    one: gtk::PopoverMenu,
}

impl Menus {
    /// `leave` gives the keyboard back to the page.
    pub fn new(bar: &gtk::PopoverMenuBar, model: &gio::Menu, leave: impl Fn() + 'static) -> Self {
        let button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .menu_model(model)
            .tooltip_text(tr("tip-menus"))
            .primary(true)
            .focus_on_click(false)
            .visible(false)
            .build();
        let one = gtk::PopoverMenu::from_model(gio::MenuModel::NONE);
        one.set_has_arrow(false);
        one.set_halign(gtk::Align::Start);
        one.set_parent(&button);
        let leave = Rc::new(leave);
        let again = leave.clone();
        one.connect_closed(move |_| again());
        button.connect_active_notify(move |button| {
            if !button.is_active() {
                leave();
            }
        });
        Self {
            bar: bar.clone(),
            button,
            model: model.clone(),
            one,
        }
    }

    pub fn button(&self) -> &gtk::MenuButton {
        &self.button
    }

    /// The width that a window needs to show the bar, that is not the same in every language.
    pub fn width(&self) -> i32 {
        self.bar.measure(gtk::Orientation::Horizontal, -1).1 + BESIDE
    }

    /// Shows the button in place of the bar, or the bar again.
    pub fn fold(&self, folded: bool) {
        self.bar.set_visible(!folded);
        self.button.set_visible(folded);
    }

    /// Opens the first menu, as F10 does; false if it is not in sight yet.
    pub fn open(&self) -> bool {
        if self.button.is_visible() {
            let seen = self.button.is_mapped();
            if seen {
                self.button.popup();
            }
            return seen;
        }
        let first = self.bar.first_child().filter(gtk::Widget::is_mapped);
        first.is_some_and(|menu| menu.activate())
    }

    /// Alt with the letter of a menu opens it from the button as it does from the bar.
    pub fn connect_letters(&self, window: &adw::ApplicationWindow) {
        let keys = gtk::EventControllerKey::new();
        let menus = self.clone();
        keys.connect_key_pressed(move |_, key, _, held| {
            let held = held & gtk::accelerator_get_default_mod_mask();
            if held != gdk::ModifierType::ALT_MASK || !menus.button.is_mapped() {
                return glib::Propagation::Proceed;
            }
            let Some(menu) = key.to_unicode().and_then(|letter| menus.menu(letter)) else {
                return glib::Propagation::Proceed;
            };
            menus.one.set_menu_model(Some(&menu));
            menus.one.popup();
            glib::Propagation::Stop
        });
        window.add_controller(keys);
    }

    /// The menu with this letter in the bar.
    fn menu(&self, letter: char) -> Option<gio::MenuModel> {
        (0..self.model.n_items()).find_map(|i| {
            let label = self.model.item_attribute_value(i, "label", None)?;
            let own = label.str()?.split_once('_')?.1.chars().next()?;
            let same = own.to_lowercase().eq(letter.to_lowercase());
            same.then(|| self.model.item_link(i, "submenu")).flatten()
        })
    }
}
