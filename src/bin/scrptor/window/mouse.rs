//! Clicks, dragging and the wheel on the page.

use super::*;

/// How near to the edge the page starts to scroll while something is dragged.
const EDGE: f64 = 24.0;

/// What the pressed button is doing.
#[derive(Debug, Default)]
pub(super) struct Hand {
    /// The word or the paragraph that a double or triple click started from.
    origin: RefCell<Option<(Range<usize>, bool)>>,
    /// The button is on the selection: what is dragged is its text.
    carrying: Cell<bool>,
    /// Where the pointer is, down from the top of what is seen, while it drags.
    pointer: Cell<Option<(f64, f64)>>,
}

impl Editor {
    pub(super) fn connect_mouse(self: &Rc<Self>) {
        let drag = gtk::GestureDrag::new();
        let editor = Rc::downgrade(self);
        drag.connect_drag_update(move |gesture, dx, dy| {
            if let Some(editor) = editor.upgrade()
                && let Some((x, y)) = gesture.start_point()
                && (dx.hypot(dy) > 4.0 || editor.hand.pointer.get().is_some())
            {
                editor.drag_to(x + dx, y + dy);
            }
        });
        let editor = Rc::downgrade(self);
        drag.connect_drag_end(move |gesture, dx, dy| {
            if let Some(editor) = editor.upgrade()
                && let Some((x, y)) = gesture.start_point()
            {
                let state = gesture.current_event_state();
                editor.release(x + dx, y + dy, state);
            }
        });
        let click = gtk::GestureClick::new();
        let editor = Rc::downgrade(self);
        click.connect_pressed(move |gesture, clicks, x, y| {
            if let Some(editor) = editor.upgrade() {
                editor.press(clicks, x, y, gesture.current_event_state());
            }
        });
        let menu = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .build();
        let editor = Rc::downgrade(self);
        menu.connect_pressed(move |_, _, x, y| {
            if let Some(editor) = editor.upgrade() {
                editor.open_context_menu(x, y);
            }
        });
        let middle = gtk::GestureClick::builder()
            .button(gdk::BUTTON_MIDDLE)
            .build();
        let editor = Rc::downgrade(self);
        middle.connect_pressed(move |_, _, x, y| {
            let allowed = gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_primary_paste());
            if let Some(editor) = editor.upgrade().filter(|_| allowed) {
                glib::spawn_future_local(async move { editor.paste_selected(x, y).await });
            }
        });
        self.view.add_controller(menu);
        self.view.add_controller(middle);
        click.group_with(&drag);
        self.view.add_controller(click);
        self.view.add_controller(drag);

        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
        let editor = Rc::downgrade(self);
        wheel.connect_scroll(move |wheel, _, dy| {
            let control = wheel
                .current_event_state()
                .contains(gdk::ModifierType::CONTROL_MASK);
            match editor.upgrade() {
                Some(editor) if control => {
                    editor.zoom(1.1f64.powf(-dy));
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        self.scroller.add_controller(wheel);

        let adjustment = self.scroller.vadjustment();
        for signal in ["value-changed", "changed"] {
            let editor = Rc::downgrade(self);
            adjustment.connect_local(signal, false, move |_| {
                if let Some(editor) = editor.upgrade() {
                    editor.update_view();
                }
                None
            });
        }
    }

    fn press(self: &Rc<Self>, clicks: i32, x: f64, y: f64, state: gdk::ModifierType) {
        self.view.grab_focus();
        let extend = state.contains(gdk::ModifierType::SHIFT_MASK);
        self.hand.origin.take();
        self.hand.pointer.set(None);
        // It may be the start of a drag of the text: if not, the click comes at the end.
        let carrying = clicks == 1 && !extend && self.is_current() && self.is_selected(x, y);
        self.hand.carrying.set(carrying);
        if carrying {
            return;
        }
        self.request(Move::Point {
            x,
            y,
            extend,
            clicks,
        });
        if clicks == 2 || clicks == 3 {
            let selection = self.document.borrow().selection();
            self.hand
                .origin
                .replace(selection.map(|s| (s, clicks == 3)));
        }
        self.follow_link(clicks, state);
    }

    fn follow_link(self: &Rc<Self>, clicks: i32, state: gdk::ModifierType) {
        let control = state.contains(gdk::ModifierType::CONTROL_MASK);
        if control && clicks == 1 && self.document.borrow().link().is_some() {
            let editor = self.clone();
            glib::spawn_future_local(async move { editor.open_link().await });
        }
    }

    fn drag_to(self: &Rc<Self>, x: f64, y: f64) {
        let top = self.scroller.vadjustment().value();
        let first = self.hand.pointer.replace(Some((x, y - top))).is_none();
        if first {
            // Near the edges the page goes on scrolling, also with the pointer still.
            let editor = Rc::downgrade(self);
            glib::timeout_add_local(Duration::from_millis(40), move || {
                let Some(editor) = editor.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let Some((x, down)) = editor.hand.pointer.get() else {
                    return glib::ControlFlow::Break;
                };
                let adjustment = editor.scroller.vadjustment();
                let over = (down - EDGE).min(0.0) + (down + EDGE - adjustment.page_size()).max(0.0);
                if over != 0.0 {
                    let last = adjustment.upper() - adjustment.page_size();
                    let value = (adjustment.value() + over.clamp(-40.0, 40.0)).clamp(0.0, last);
                    adjustment.set_value(value);
                    editor.drag_to(x, value + down);
                }
                glib::ControlFlow::Continue
            });
        }
        if !self.is_current() {
            return;
        }
        if self.hand.carrying.get() {
            self.view.set_cursor_from_name(Some("grabbing"));
            // The caret shows where the text would go.
            if let Some((_, spot)) = self.place_at(x, y) {
                let selected = self.document.borrow().selected_ranges();
                self.view.set_caret(Some(spot), selected);
            }
            return;
        }
        let origin = self.hand.origin.borrow().clone();
        match origin {
            None => self.perform(Move::Point {
                x,
                y,
                extend: true,
                clicks: 1,
            }),
            Some((origin, paragraphs)) => {
                if let Some((pos, _)) = self.place_at(x, y) {
                    let mut document = self.document.borrow_mut();
                    document.select_up_to(&origin, pos, paragraphs);
                    drop(document);
                    self.after_move();
                }
            }
        }
    }

    fn release(self: &Rc<Self>, x: f64, y: f64, state: gdk::ModifierType) {
        let dragged = self.hand.pointer.take().is_some();
        self.view.set_cursor_from_name(Some("text"));
        if !self.hand.carrying.take() {
            return;
        }
        if !dragged {
            self.request(Move::Point {
                x,
                y,
                extend: false,
                clicks: 1,
            });
            self.follow_link(1, state);
            return;
        }
        let copy = state.contains(gdk::ModifierType::CONTROL_MASK);
        match self.place_at(x, y) {
            Some((pos, _)) => self.edit(|d| d.carry(pos, copy)),
            None => self.after_move(),
        }
    }

    /// The place of the text under a point, and where it is on the page.
    fn place_at(&self, x: f64, y: f64) -> Option<(usize, scrptor::map::Spot)> {
        let layout = self.view.layout()?;
        let (page, x, y) = self.view.page_at(x, y)?;
        let document = self.document.borrow();
        let Some(Hit::Text(pos)) = layout.map.hit(document.text(), page, x, y) else {
            return None;
        };
        let near = scrptor::map::Spot {
            page,
            x,
            top: y,
            bottom: y,
        };
        let spot = layout.map.locate(document.text(), pos, Some(near));
        Some((pos, spot.unwrap_or(near)))
    }

    /// Pastes where the middle button is pressed what is selected, here or elsewhere.
    async fn paste_selected(self: Rc<Self>, x: f64, y: f64) {
        self.view.grab_focus();
        let clipboard = self.view.primary_clipboard();
        // First of all: the click takes the selection away.
        let own = self
            .document
            .borrow()
            .copy()
            .filter(|_| clipboard.is_local());
        let text = match &own {
            Some(copied) => copied.plain.clone(),
            None => {
                let text = clipboard.read_text_future().await.ok().flatten();
                text.unwrap_or_default().to_string()
            }
        };
        if text.is_empty() || !self.is_current() {
            return;
        }
        self.perform(Move::Point {
            x,
            y,
            extend: false,
            clicks: 1,
        });
        self.edit(|d| match &own {
            Some(copied) => d.paste(copied),
            None => d.paste_plain(&text),
        });
    }

    /// Lets the middle button of the mouse paste what is selected, in any program.
    pub(super) fn offer_selection(self: &Rc<Self>) {
        if self.offering.replace(true) {
            return;
        }
        // Not at every step of the pointer.
        let editor = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            if let Some(editor) = editor.upgrade() {
                editor.offering.set(false);
                let copied = editor.document.borrow().copy();
                if let Some(copied) = copied {
                    editor.view.primary_clipboard().set_text(&copied.plain);
                }
            }
        });
    }
}
