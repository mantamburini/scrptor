//! Clicks, dragging and the wheel on the page.

use super::*;

/// How near to the edge the page starts to scroll while something is dragged.
const EDGE: f64 = 24.0;

/// What a selection made with the mouse goes on by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Word,
    Paragraph,
    Line,
}

/// What the pressed button is doing.
#[derive(Debug, Default)]
pub(super) struct Hand {
    /// The word, the paragraph or the line that the selection started from.
    origin: RefCell<Option<(Range<usize>, Unit)>>,
    /// The code whose result was clicked last: a selection from there has all of it.
    object: RefCell<Option<Range<usize>>>,
    /// The pointer got to something made by code, that is selected as a whole.
    pub(super) on_object: Cell<bool>,
    /// The button is on the selection: what is dragged is its text.
    carrying: Cell<bool>,
    /// Where the pointer is, from the corner of what is seen, while it drags.
    pointer: Cell<Option<(f64, f64)>>,
    /// The frame of the image with the corner under the button: at the right, at the
    /// bottom.
    corner: Cell<Option<([f32; 4], bool, bool)>>,
    /// The border of a column under the button, and where it was taken.
    border: RefCell<Option<(scrptor::map::Border, f64)>>,
    /// The button is pressed.
    down: Cell<bool>,
}

impl Hand {
    pub(super) fn is_down(&self) -> bool {
        self.down.get()
    }

    pub(super) fn press_on(&self, code: Range<usize>) {
        self.object.replace(Some(code));
        self.on_object.set(true);
    }

    pub(super) fn is_on_object(&self) -> bool {
        self.is_down() && self.on_object.get()
    }

    pub(super) fn pressed(&self) -> Option<Range<usize>> {
        self.object.borrow().clone()
    }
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
                editor.open_context_menu(x, y, false);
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
        // A press out of the open menu only closes it: the right button wants another one.
        let editor = Rc::downgrade(self);
        self.context_menu.connect_closed(move |_| {
            let Some(editor) = editor.upgrade() else {
                return;
            };
            if let Some((x, y)) = editor.right_button_at() {
                glib::idle_add_local_once(move || editor.open_context_menu(x, y, false));
            }
        });
        let motion = gtk::EventControllerMotion::new();
        let editor = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            if let Some(editor) = editor.upgrade()
                && editor.hand.pointer.get().is_none()
            {
                editor
                    .view
                    .set_cursor_from_name(Some(match editor.view.corner_at(x, y) {
                        Some((_, right, low)) if right == low => "nwse-resize",
                        Some(_) => "nesw-resize",
                        None if editor.border_at(x, y).is_some() => "col-resize",
                        None if editor.is_in_margin(x, y) => "default",
                        None => "text",
                    }));
            }
        });
        self.view.add_controller(motion);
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

    /// Where the right button is pressed, if it is on the page.
    fn right_button_at(&self) -> Option<(f64, f64)> {
        let surface = self.window.surface()?;
        let pointer = WidgetExt::display(&self.window).default_seat()?.pointer()?;
        let (x, y, state) = surface.device_position(&pointer)?;
        if !state.contains(gdk::ModifierType::BUTTON3_MASK) {
            return None;
        }
        let (left, top) = self.window.surface_transform();
        let (x, y) = (x - left, y - top);
        let under = self.window.pick(x, y, gtk::PickFlags::DEFAULT)?;
        if under != *self.view.upcast_ref::<gtk::Widget>() {
            return None;
        }
        let point = gtk::graphene::Point::new(x as f32, y as f32);
        let point = self.window.compute_point(&self.view, &point)?;
        Some((point.x().into(), point.y().into()))
    }

    fn press(self: &Rc<Self>, clicks: i32, x: f64, y: f64, state: gdk::ModifierType) {
        self.view.grab_focus();
        self.hand.down.set(true);
        self.hand.on_object.set(false);
        let extend = state.contains(gdk::ModifierType::SHIFT_MASK);
        self.hand.origin.take();
        self.hand.pointer.set(None);
        self.hand.corner.set(None);
        if clicks == 1
            && self.is_current()
            && let Some(corner) = self.view.corner_at(x, y)
        {
            self.hand.corner.set(Some(corner));
            self.hand.carrying.set(false);
            return;
        }
        self.hand.border.take();
        if let Some(border) = self.border_at(x, y).filter(|_| clicks < 3 && !extend) {
            self.hand.carrying.set(false);
            if clicks == 2 {
                self.edit(|d| d.fit_column(&border));
            } else {
                let mut border = border;
                if let Some(layout) = self.view.layout() {
                    let doc = self.document.borrow();
                    layout.map.measure_words(doc.text(), &mut border);
                }
                self.hand.border.replace(Some((border, x)));
            }
            return;
        }
        // It may be the start of a drag of the text: if not, the click comes at the end.
        let carrying = clicks == 1 && !extend && self.is_current() && self.is_selected(x, y);
        self.hand.carrying.set(carrying);
        if carrying {
            return;
        }
        let beside = self.is_in_margin(x, y);
        self.request(if beside {
            Move::Beside {
                x,
                y,
                extend,
                clicks,
            }
        } else {
            Move::Point {
                x,
                y,
                extend,
                clicks,
            }
        });
        let unit = match clicks {
            1 if beside => Some(Unit::Line),
            2 if beside => Some(Unit::Paragraph),
            2 => Some(Unit::Word),
            3 if !beside => Some(Unit::Paragraph),
            _ => None,
        };
        if let Some(unit) = unit {
            let document = self.document.borrow();
            let origin = match unit {
                // It can be an empty one, and with Shift it goes on from where it was.
                Unit::Line if extend => Some(document.anchor()..document.anchor()),
                Unit::Line => Some(document.selection().unwrap_or_else(|| {
                    let caret = document.caret();
                    caret..caret
                })),
                _ => document.selection(),
            };
            self.hand.origin.replace(origin.map(|s| (s, unit)));
        }
        if beside {
            return;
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
        let left = self.scroller.hadjustment().value();
        let top = self.scroller.vadjustment().value();
        let first = self
            .hand
            .pointer
            .replace(Some((x - left, y - top)))
            .is_none();
        if first {
            // Near the edges the page goes on scrolling, also with the pointer still.
            let editor = Rc::downgrade(self);
            glib::timeout_add_local(Duration::from_millis(40), move || {
                let Some(editor) = editor.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let Some((across, down)) = editor.hand.pointer.get() else {
                    return glib::ControlFlow::Break;
                };
                let scroll = |adjustment: gtk::Adjustment, at: f64| {
                    let over = (at - EDGE).min(0.0) + (at + EDGE - adjustment.page_size()).max(0.0);
                    let last = adjustment.upper() - adjustment.page_size();
                    let before = adjustment.value();
                    let value = (before + over.clamp(-40.0, 40.0)).clamp(0.0, last.max(0.0));
                    adjustment.set_value(value);
                    (value + at, value != before)
                };
                let (y, moved) = scroll(editor.scroller.vadjustment(), down);
                let (x, aside) = scroll(editor.scroller.hadjustment(), across);
                if moved || aside {
                    editor.drag_to(x, y);
                }
                glib::ControlFlow::Continue
            });
        }
        if !self.is_current() {
            return;
        }
        if let Some(corner) = self.hand.corner.get() {
            self.view.set_resized(self.resized(corner, x));
            return;
        }
        if let Some((border, from)) = &*self.hand.border.borrow() {
            let x = border.x + border.limit(self.points(x - from));
            let guide = (border.page, [x, border.top, border.bottom]);
            self.view.set_guide(Some(guide));
            return;
        }
        if self.hand.carrying.get() {
            // The caret shows where the text would go.
            let here = self.place_at(x, y).map(|(_, spot)| spot);
            let spot = here.or_else(|| self.place_elsewhere(x, y).map(|(.., spot)| spot));
            let cursor = if spot.is_some() {
                "grabbing"
            } else {
                "no-drop"
            };
            self.view.set_cursor_from_name(Some(cursor));
            if spot.is_some() {
                let selected = self.document.borrow().selected_ranges();
                self.view.set_caret(spot, selected);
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
            Some((origin, Unit::Line)) => {
                let mut document = self.document.borrow_mut();
                let Some(line) = self.line_beside(&document, x, y) else {
                    return;
                };
                document.select_between(&origin, &line);
                drop(document);
                self.after_move();
            }
            Some((origin, unit)) => {
                let paragraphs = unit == Unit::Paragraph;
                let Some(to) = self.reached(x, y) else {
                    return;
                };
                self.hand.on_object.set(!to.is_empty());
                let mut document = self.document.borrow_mut();
                if to.is_empty() {
                    document.select_up_to(&origin, to.start, paragraphs);
                } else {
                    document.select_between(&origin, &to);
                }
                drop(document);
                self.after_move();
            }
        }
    }

    fn release(self: &Rc<Self>, x: f64, y: f64, state: gdk::ModifierType) {
        let dragged = self.hand.pointer.take().is_some();
        self.hand.down.set(false);
        self.view.set_cursor_from_name(Some("text"));
        if let Some(corner) = self.hand.corner.take() {
            self.view.set_resized(None);
            if let Some(frame) = self.resized(corner, x).filter(|_| dragged) {
                self.stretch_image(corner.0, frame);
            }
            return;
        }
        let border = self.hand.border.take();
        if let Some((border, from)) = border {
            self.view.set_guide(None);
            if dragged && self.is_current() {
                let by = self.points(x - from);
                self.edit(|d| d.carry_border(&border, by));
            }
            return;
        }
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
        match self.place_elsewhere(x, y) {
            Some((file, pos, _)) => self.carry_to(&file, pos, copy),
            None => match self.place_at(x, y) {
                Some((pos, _)) => self.edit(|d| d.carry(pos, copy)),
                None => self.after_move(),
            },
        }
    }

    /// Carries the selection to another file of the project, as one thing to undo.
    fn carry_to(&self, file: &Path, pos: usize, copy: bool) {
        let mut done = false;
        let mut taken = None;
        self.together(|| {
            self.edit(|d| {
                taken = Some(d.take(copy)?);
                Ok(())
            });
            if let Some(carried) = &taken
                && self.activate(file)
            {
                self.edit(|d| {
                    let outcome = d.put(pos, carried);
                    done = outcome.is_ok();
                    outcome
                });
            }
        });
        if !done && !copy && taken.is_some() {
            self.undo();
        }
    }

    /// The border of a column at a point, if it can be moved.
    fn border_at(&self, x: f64, y: f64) -> Option<scrptor::map::Border> {
        let border = self.view.border_at(x, y).filter(|_| self.is_current())?;
        self.document.borrow().can_carry(&border).then_some(border)
    }

    /// How long a piece of the screen is on the page, in points.
    fn points(&self, pixels: f64) -> f32 {
        let place = |x| self.view.page_at(x, 0.0).map_or(0.0, |(_, x, _)| x);
        place(pixels) - place(0.0)
    }

    /// The frame with a corner carried to `x`: the opposite one stays, as the shape does.
    fn resized(&self, corner: ([f32; 4], bool, bool), x: f64) -> Option<[f32; 4]> {
        let ([x0, top, x1, bottom], right, low) = corner;
        let (_, x, _) = self.view.page_at(x, 0.0)?;
        let width = if right { x - x0 } else { x1 - x }.max(12.0);
        let height = (bottom - top) * width / (x1 - x0).max(1.0);
        let (x0, x1) = if right {
            (x0, x0 + width)
        } else {
            (x1 - width, x1)
        };
        let (top, bottom) = if low {
            (top, top + height)
        } else {
            (bottom - height, bottom)
        };
        Some([x0, top, x1, bottom])
    }

    fn stretch_image(&self, before: [f32; 4], after: [f32; 4]) {
        let Some(range) = self.document.borrow().selection() else {
            return;
        };
        let Some(old) = self.document.borrow().image_width(&range) else {
            return;
        };
        let width = |frame: [f32; 4]| f64::from(frame[2] - frame[0]);
        let percent = match old {
            Some(old) => old * width(after) / width(before),
            // The first time it is measured on the lines of the page.
            None => {
                let page = self.view.caret().map_or(0, |spot| spot.page);
                let layout = self.view.layout();
                let paper = layout
                    .and_then(|l| Some(l.document.pages().get(page)?.frame.width().to_pt()))
                    .unwrap_or(595.0);
                let margins = self.document.borrow().settings().margins;
                let sides = margins.map_or(5.0, |m| m.left + m.right) * 72.0 / 2.54;
                100.0 * width(after) / (paper - sides).max(50.0)
            }
        };
        let percent = percent.round().clamp(5.0, 100.0);
        self.edit(|d| d.set_image_width(&range, percent));
        let start = range.start;
        // It is still the selected one.
        let mut document = self.document.borrow_mut();
        if let Some(code) = document.code_at(start) {
            document.select_object(&code);
        }
        drop(document);
        self.after_move();
    }

    /// Whether a click there selects the line beside: under a table that ends the document
    /// it is for writing.
    fn is_in_margin(&self, x: f64, y: f64) -> bool {
        let (Some(layout), Some((page, x, y))) = (self.view.layout(), self.view.page_at(x, y))
        else {
            return false;
        };
        let document = self.document.borrow();
        let margin = document.settings().margins.map(|m| m.left * 72.0 / 2.54);
        let margin = margin.map(|m| m as f32).or_else(|| {
            // What Typst does by itself.
            let size = layout.document.pages().get(page)?.frame.size();
            Some((size.x.min(size.y).to_pt() * 2.5 / 21.0) as f32)
        });
        let last = page + 1 == layout.document.pages().len();
        let bottom = layout.map.cells(page).iter().map(|c| c.bottom);
        let below = last && y > bottom.fold(0.0, f32::max) + 8.0;
        layout.map.in_margin(page, x, margin.unwrap_or(0.0))
            && !(below && document.after_last_block().is_some())
    }

    /// The line of the text at a height of the page, or the row of a table.
    pub(super) fn line_beside(&self, document: &Document, x: f64, y: f64) -> Option<Range<usize>> {
        let layout = self.view.layout()?;
        let (page, x, y) = self.view.page_at(x, y)?;
        let around = |place| document.text_around_place(place);
        let object = |code: &Range<usize>| document.is_object(code);
        let line =
            layout
                .map
                .line_beside(document.text(), page, (x, y), around, object, |end| {
                    document.after_notes(end)
                })?;
        Some(document.whole_row(line))
    }

    /// What a selection gets to at a point: a place in the text, or all of an object.
    fn reached(&self, x: f64, y: f64) -> Option<Range<usize>> {
        let layout = self.view.layout()?;
        let (page, x, y) = self.view.page_at(x, y)?;
        let document = self.document.borrow();
        let object = |code: &Range<usize>| document.is_object(code);
        layout.map.reached(document.text(), page, (x, y), object)
    }

    /// The place under a point in another file of the project, and where it is on the page.
    fn place_elsewhere(&self, x: f64, y: f64) -> Option<(PathBuf, usize, scrptor::map::Spot)> {
        let layout = self.view.layout()?;
        let (page, x, y) = self.view.page_at(x, y)?;
        let (file, hit) = layout.hit(self.document.borrow().text(), page, x, y)?;
        let Hit::Text(pos) = hit else {
            return None;
        };
        if file == layout.active() {
            return None;
        }
        let other = layout.for_file(&file)?;
        let near = scrptor::map::Spot {
            page,
            x,
            top: y,
            bottom: y,
        };
        let text = layout.text_of(&file)?;
        let spot = other.map.locate(&text, pos, Some(near)).unwrap_or(near);
        Some((file, pos, spot))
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
