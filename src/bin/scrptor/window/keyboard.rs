//! The window without a mouse: the way back to the page from everything else.

use super::*;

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
                let find = editor.find_bar.root.reveals_child();
                editor.bars.set_reveal_top_bars(find);
            }
        });
        self.view.add_controller(focus);
    }

    /// In full screen the menus are out of sight, and GTK does not open them.
    pub(super) fn show_menus(&self) {
        self.bars.set_reveal_top_bars(true);
        self.menus.grab_focus();
    }
}
