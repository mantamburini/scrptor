//! The squares under the button of the tables: rows and columns are chosen in one gesture.

use std::cell::Cell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::i18n::tr;
use crate::voice::say;

const COLUMNS: usize = 8;
const ROWS: usize = 8;
/// The side of a square with its space.
const STEP: f64 = 24.0;

/// A button that opens the squares; `insert` has rows, columns and whether there is a
/// header.
pub fn button(insert: impl Fn(usize, usize, bool) + 'static) -> gtk::MenuButton {
    let size = Rc::new(Cell::new((1, 1)));
    let label = gtk::Label::builder()
        .css_classes(["heading", "numeric"])
        .build();
    let area = gtk::DrawingArea::builder()
        .content_width((COLUMNS as f64 * STEP) as i32)
        .content_height((ROWS as f64 * STEP) as i32)
        .focusable(true)
        .css_classes(["squares"])
        // Without a role it could not have a name.
        .accessible_role(gtk::AccessibleRole::Group)
        .build();
    area.update_property(&[gtk::accessible::Property::Label(&tr("table-new"))]);
    let now = size.clone();
    area.set_draw_func(move |area, context, _, _| {
        let (rows, columns) = now.get();
        let accent = area.color();
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let inside = row < rows && column < columns;
                let (x, y) = (column as f64 * STEP + 2.5, row as f64 * STEP + 2.5);
                context.rectangle(x, y, STEP - 5.0, STEP - 5.0);
                if inside {
                    context.set_source_color(&accent.with_alpha(0.35));
                    _ = context.fill_preserve();
                }
                context.set_source_color(&match inside {
                    true => accent,
                    false => gdk::RGBA::new(0.5, 0.5, 0.5, 1.0),
                });
                context.set_line_width(1.0);
                _ = context.stroke();
            }
        }
    });
    let show = {
        let (area, label, size) = (area.clone(), label.clone(), size.clone());
        Rc::new(move |rows: usize, columns: usize| {
            let new = (rows.clamp(1, ROWS), columns.clamp(1, COLUMNS));
            size.set(new);
            label.set_text(&format!("{} × {}", new.1, new.0));
            if area.is_mapped() {
                let (columns, rows) = (tr("table-columns"), tr("table-rows"));
                say(&area, &format!("{columns}: {}, {rows}: {}", new.1, new.0));
            }
            area.queue_draw();
        })
    };

    let header = gtk::CheckButton::with_label(&tr("table-header"));
    let more = gtk::Button::builder()
        .label(tr("table-more"))
        .action_name("win.table")
        .css_classes(["flat"])
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    content.append(&label);
    content.append(&area);
    content.append(&header);
    content.append(&more);
    let popover = gtk::Popover::builder().child(&content).build();
    let button = gtk::MenuButton::builder()
        .icon_name("scrptor-table-symbolic")
        .tooltip_text(tr("tip-table"))
        .popover(&popover)
        .focus_on_click(false)
        .build();

    let start = show.clone();
    let squares = area.clone();
    popover.connect_map(move |_| {
        start(3, 3);
        squares.grab_focus();
    });
    let close = popover.clone();
    more.connect_clicked(move |_| close.popdown());
    let done = Rc::new(move |size: (usize, usize)| {
        popover.popdown();
        insert(size.0, size.1, header.is_active());
    });

    let at = |x: f64, y: f64| ((y / STEP) as usize + 1, (x / STEP) as usize + 1);
    let motion = gtk::EventControllerMotion::new();
    let moved = show.clone();
    motion.connect_motion(move |_, x, y| {
        let (rows, columns) = at(x, y);
        moved(rows, columns);
    });
    area.add_controller(motion);
    let click = gtk::GestureClick::new();
    let (chosen, now) = (done.clone(), size.clone());
    let clicked = show.clone();
    click.connect_released(move |_, _, x, y| {
        let (rows, columns) = at(x, y);
        clicked(rows, columns);
        chosen(now.get());
    });
    area.add_controller(click);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, key, _, _| {
        let (rows, columns) = size.get();
        match key {
            gdk::Key::Left => show(rows, columns - 1),
            gdk::Key::Right => show(rows, columns + 1),
            gdk::Key::Up => show(rows - 1, columns),
            gdk::Key::Down => show(rows + 1, columns),
            gdk::Key::Return | gdk::Key::KP_Enter => done((rows, columns)),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    area.add_controller(keys);
    button
}
