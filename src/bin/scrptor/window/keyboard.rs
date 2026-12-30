//! The window without a mouse or without looking at it: the way back to the page from everything else.

use super::*;
use crate::page_view::Words;

impl Editor {
    /// Escape goes back to the page from the bars and from the outline.
    pub(super) fn connect_leaving(self: &Rc<Self>, bars: [&gtk::Box; 3]) {
        for part in bars.into_iter().chain([&self.outline.root]) {
            let keys = gtk::EventControllerKey::new();
            let editor = Rc::downgrade(self);
            keys.connect_key_pressed(move |_, key, _, _| match editor.upgrade() {
                Some(editor) if key == gdk::Key::Escape => {
                    editor.view.grab_focus();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            });
            part.add_controller(keys);
        }
        // The menus that F10 showed go away again.
        let focus = gtk::EventControllerFocus::new();
        let editor = Rc::downgrade(self);
        focus.connect_enter(move |_| {
            if let Some(editor) = editor.upgrade()
                && editor.window.is_fullscreen()
            {
                editor.in_menus.set(false);
                let find = editor.find_bar.root.reveals_child();
                editor.bars.set_reveal_top_bars(find);
            }
        });
        self.view.add_controller(focus);
    }

    /// More visible edges, if the system asks for more contrast.
    pub(super) fn connect_contrast(&self) {
        let window = self.window.downgrade();
        let choose = move |style: &adw::StyleManager| {
            if let Some(window) = window.upgrade() {
                match style.is_high_contrast() {
                    true => window.add_css_class("contrast"),
                    false => window.remove_css_class("contrast"),
                }
            }
        };
        let style = adw::StyleManager::default();
        choose(&style);
        style.connect_high_contrast_notify(choose);
    }

    /// What a screen reader reads on the page.
    pub(super) fn connect_words(self: &Rc<Self>) {
        let editor = Rc::downgrade(self);
        self.view.set_words(move || {
            let editor = editor.upgrade()?;
            let doc = editor.document.try_borrow().ok()?;
            Some(Words {
                reading: doc.reading(),
                text: doc.text().to_owned(),
                caret: doc.caret(),
                selected: doc.selected_ranges(),
                around: doc.text_around(),
            })
        });
    }

    /// In full screen the menus are out of sight, and GTK does not open them.
    pub(super) fn show_menus(&self) {
        self.in_menus.set(true);
        self.bars.set_reveal_top_bars(true);
        // The first one opens as soon as the bar is seen.
        let (menus, tries) = (self.menus.clone(), Cell::new(0));
        self.bars.add_tick_callback(move |_, _| {
            tries.set(tries.get() + 1);
            let first = menus.first_child().filter(gtk::Widget::is_mapped);
            match first.is_some_and(|menu| menu.activate()) || tries.get() > 30 {
                true => glib::ControlFlow::Break,
                false => glib::ControlFlow::Continue,
            }
        });
    }
}
