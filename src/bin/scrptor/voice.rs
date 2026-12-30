//! What a screen reader is told.

use gtk::prelude::*;

/// Has a screen reader say something that is written where the keyboard is not.
pub fn say(widget: &impl IsA<gtk::Accessible>, message: &str) {
    if !message.is_empty() {
        widget.announce(message, gtk::AccessibleAnnouncementPriority::Medium);
    }
}
