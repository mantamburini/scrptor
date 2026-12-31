//! The widget that shows the pages, the selection and the caret.

mod spoken;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use adw::subclass::prelude::*;
use gtk::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use scrptor::engine::{Image, Layout};
use scrptor::map::{Border, Spot};

pub use spoken::Words;

use crate::i18n::tr;

/// Space around the pages, in pixels.
const MARGIN: f32 = 24.0;
/// The side of the squares at the corners of an image.
const HANDLE: f32 = 9.0;
/// Pixels per point at 100% (96 dpi).
const FULL_SIZE: f64 = 96.0 / 72.0;

mod imp {
    use super::*;

    pub struct PageView {
        pub layout: RefCell<Option<Arc<Layout>>>,
        pub textures: RefCell<HashMap<usize, gdk::MemoryTexture>>,
        pub zoom: Cell<f64>,
        pub caret: Cell<Option<Spot>>,
        pub caret_on: Cell<bool>,
        pub misspelled: RefCell<Vec<Range<usize>>>,
        /// Those of the other files: page, left, top, right and bottom.
        pub elsewhere: RefCell<Vec<(usize, [f32; 4])>>,
        pub selection: RefCell<Vec<Range<usize>>>,
        /// The selected object can be made larger or smaller.
        pub resizable: Cell<bool>,
        /// Its frame while it is dragged, in points on its page.
        pub resized: Cell<Option<[f32; 4]>>,
        /// A vertical line on a page, where the border of a column is carried.
        pub guide: Cell<Option<(usize, [f32; 3])>>,
        /// Vertical part on screen.
        pub visible: Cell<(f32, f32)>,
        /// The words, for a screen reader.
        pub spoken: spoken::Spoken,
    }

    impl Default for PageView {
        fn default() -> Self {
            Self {
                misspelled: RefCell::default(),
                elsewhere: RefCell::default(),
                layout: RefCell::default(),
                textures: RefCell::default(),
                zoom: Cell::new(FULL_SIZE),
                caret: Cell::new(None),
                caret_on: Cell::new(true),
                selection: RefCell::default(),
                resizable: Cell::new(false),
                resized: Cell::new(None),
                guide: Cell::new(None),
                visible: Cell::new((0.0, 2000.0)),
                spoken: spoken::Spoken::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PageView {
        const NAME: &'static str = "ScrptorPageView";
        type Type = super::PageView;
        type ParentType = gtk::Widget;
        type Interfaces = (gtk::AccessibleText,);

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::TextBox);
        }
    }

    impl ObjectImpl for PageView {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for PageView {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let sizes = self.obj().page_sizes();
            let size = if orientation == gtk::Orientation::Horizontal {
                sizes.iter().map(|s| s.0).fold(0.0, f32::max) + 2.0 * MARGIN
            } else {
                sizes.iter().map(|s| s.1 + MARGIN).sum::<f32>() + MARGIN
            };
            (size.ceil() as i32, size.ceil() as i32, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            // The only children are menus: they follow the widget.
            let mut child = self.obj().first_child();
            while let Some(widget) = child {
                if let Some(popover) = widget.downcast_ref::<gtk::Popover>() {
                    popover.present();
                }
                child = widget.next_sibling();
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let view = self.obj();
            let zoom = self.zoom.get() as f32;
            let (top, bottom) = self.visible.get();
            // The style gives it the colour chosen in the system.
            let accent = view.color();
            // More contrast, if the system asks for it.
            let strong = adw::StyleManager::default().is_high_contrast();
            // Neutral grey desk, readable with both light and dark themes.
            let desk = graphene::Rect::new(0.0, 0.0, view.width() as f32, view.height() as f32);
            snapshot.append_color(&gdk::RGBA::new(0.5, 0.5, 0.5, 0.16), &desk);
            let textures = self.textures.borrow();
            let layout = self.layout.borrow();
            let selection = self.selection.borrow();
            for (page, rect) in view.page_rects().into_iter().enumerate() {
                if rect.y() + rect.height() < top || rect.y() > bottom {
                    continue;
                }
                let outline = gsk::RoundedRect::from_rect(rect, 0.0);
                // A thin edge and a soft shadow, as of a sheet on a desk.
                let edge = match strong {
                    true => gdk::RGBA::new(0.5, 0.5, 0.5, 1.0),
                    false => gdk::RGBA::new(0.0, 0.0, 0.0, 0.12),
                };
                snapshot.append_outset_shadow(&outline, &edge, 0.0, 0.0, 1.0, 0.0);
                let shadow = gdk::RGBA::new(0.0, 0.0, 0.0, 0.18);
                snapshot.append_outset_shadow(&outline, &shadow, 0.0, 3.0, 0.0, 14.0);
                match textures.get(&page) {
                    Some(texture) => {
                        // Its own size, point by point: stretched by less than a pixel
                        // the letters would be blurred.
                        let scale = view.scale() as f32;
                        let (w, h) = (texture.width() as f32, texture.height() as f32);
                        let own = graphene::Rect::new(rect.x(), rect.y(), w / scale, h / scale);
                        let same = (own.width() - rect.width()).abs() < 1.0
                            && (own.height() - rect.height()).abs() < 1.0;
                        snapshot.append_texture(texture, if same { &own } else { &rect });
                    }
                    None => snapshot.append_color(&gdk::RGBA::WHITE, &rect),
                }
                if let Some((_, [x, top, bottom])) = self.guide.get().filter(|g| g.0 == page) {
                    let line = graphene::Rect::new(
                        rect.x() + x * zoom - 1.0,
                        rect.y() + top * zoom,
                        2.0,
                        (bottom - top) * zoom,
                    );
                    snapshot.append_color(&accent, &line);
                }
                let mut object = false;
                for (range, layout) in selection.iter().zip(layout.iter().cycle()) {
                    // An object has a frame, which is seen on any colour, and no caret.
                    if let Some(frame) = layout.map.object(page, range) {
                        let [x0, top, x1, bottom] = self.resized.get().unwrap_or(frame);
                        object = true;
                        let area = graphene::Rect::new(
                            rect.x() + x0 * zoom - 3.0,
                            rect.y() + top * zoom - 3.0,
                            (x1 - x0) * zoom + 6.0,
                            (bottom - top) * zoom + 6.0,
                        );
                        let blue = accent;
                        let frame = gsk::RoundedRect::from_rect(area, 2.0);
                        snapshot.append_border(&frame, &[2.0; 4], &[blue; 4]);
                        if self.resizable.get() {
                            let (right, bottom) =
                                (area.x() + area.width(), area.y() + area.height());
                            for (x, y) in [
                                (area.x(), area.y()),
                                (right, area.y()),
                                (area.x(), bottom),
                                (right, bottom),
                            ] {
                                let half = HANDLE / 2.0;
                                let square =
                                    graphene::Rect::new(x - half, y - half, HANDLE, HANDLE);
                                snapshot.append_color(&blue, &square);
                                snapshot.append_color(&gdk::RGBA::WHITE, &square.inset_r(1.5, 1.5));
                            }
                        }
                    }
                    let color = accent.with_alpha(if strong { 0.5 } else { 0.3 });
                    for cell in layout.map.highlight(page, range) {
                        let area = graphene::Rect::new(
                            rect.x() + cell.x0 * zoom,
                            rect.y() + cell.top * zoom,
                            (cell.x1 - cell.x0) * zoom,
                            (cell.bottom - cell.top) * zoom,
                        );
                        snapshot.append_color(&color, &area);
                    }
                }
                if let Some(layout) = &*layout {
                    let red = gdk::RGBA::new(0.85, 0.1, 0.1, 1.0);
                    // Dots under the words, at the same steps in all the letters.
                    let own = self.misspelled.borrow();
                    let own = layout.map.marked(page, &own);
                    let own = own.map(|c| (c.x0, c.x1, c.bottom));
                    let others = self.elsewhere.borrow();
                    let others = others.iter().filter(|(p, _)| *p == page);
                    let others = others.map(|(_, [x0, _, x1, bottom])| (*x0, *x1, *bottom));
                    for (x0, x1, bottom) in own.chain(others) {
                        let y = rect.y() + bottom * zoom;
                        let mut x = (x0 * zoom / 4.0).ceil() * 4.0;
                        while x < x1 * zoom {
                            let size = if strong { (3.0, 2.5) } else { (2.0, 1.5) };
                            let dot = graphene::Rect::new(rect.x() + x, y, size.0, size.1);
                            snapshot.append_color(&red, &dot);
                            x += 4.0;
                        }
                    }
                }
                if let Some(spot) = self.caret.get()
                    && spot.page == page
                    && self.caret_on.get()
                    && !object
                    && view.has_focus()
                {
                    let caret = view.spot_rect(rect, spot);
                    let caret = if strong {
                        caret.inset_r(-0.5, 0.0)
                    } else {
                        caret
                    };
                    snapshot.append_color(&gdk::RGBA::BLACK, &caret);
                }
            }
        }
    }
}

glib::wrapper! {
    pub struct PageView(ObjectSubclass<imp::PageView>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::AccessibleText, gtk::Buildable, gtk::ConstraintTarget;
}

impl PageView {
    pub fn new() -> Self {
        let view: Self = glib::Object::builder().property("focusable", true).build();
        view.add_css_class("pages");
        view.update_property(&[
            gtk::accessible::Property::Label(&tr("page-name")),
            gtk::accessible::Property::MultiLine(true),
        ]);
        view.set_cursor_from_name(Some("text"));
        let page = view.downgrade();
        adw::StyleManager::default().connect_high_contrast_notify(move |_| {
            if let Some(page) = page.upgrade() {
                page.queue_draw();
            }
        });
        view
    }

    fn page_sizes(&self) -> Vec<(f32, f32)> {
        let zoom = self.imp().zoom.get();
        let size = |w: f64, h: f64| ((w * zoom) as f32, (h * zoom) as f32);
        match &*self.imp().layout.borrow() {
            Some(layout) => layout
                .document
                .pages()
                .iter()
                .map(|p| size(p.frame.width().to_pt(), p.frame.height().to_pt()))
                .collect(),
            None => vec![size(595.28, 841.89)],
        }
    }

    /// The pixels of the screen for each one of the interface, also between two integers.
    pub fn scale(&self) -> f64 {
        let surface = self.native().and_then(|n| n.surface());
        surface.map_or(f64::from(self.scale_factor()), |s| s.scale())
    }

    fn page_rects(&self) -> Vec<graphene::Rect> {
        let width = self.width() as f32;
        // The pages start on a whole pixel, or they would be blurred.
        let scale = self.scale() as f32;
        let whole = |v: f32| (v * scale).round() / scale;
        let mut y = MARGIN;
        self.page_sizes()
            .into_iter()
            .map(|(w, h)| {
                let x = whole((width - w) / 2.0).max(MARGIN);
                let rect = graphene::Rect::new(x, whole(y), w, h);
                y += h + MARGIN;
                rect
            })
            .collect()
    }

    fn spot_rect(&self, page: graphene::Rect, spot: Spot) -> graphene::Rect {
        let zoom = self.imp().zoom.get() as f32;
        graphene::Rect::new(
            page.x() + (spot.x * zoom).round() - 0.5,
            page.y() + spot.top * zoom,
            1.5,
            (spot.bottom - spot.top) * zoom,
        )
    }

    /// The caret area in widget coordinates.
    pub fn caret_rect(&self) -> Option<graphene::Rect> {
        self.rect_of(self.imp().caret.get()?)
    }

    /// Where a place of the page is in the view.
    pub fn rect_of(&self, spot: Spot) -> Option<graphene::Rect> {
        let page = *self.page_rects().get(spot.page)?;
        Some(self.spot_rect(page, spot))
    }

    pub fn layout(&self) -> Option<Arc<Layout>> {
        self.imp().layout.borrow().clone()
    }

    pub fn set_layout(&self, layout: Option<Arc<Layout>>) {
        let old = self.page_sizes();
        if layout.is_none() {
            self.imp().textures.borrow_mut().clear();
        }
        self.imp().layout.replace(layout);
        self.imp().spoken.page_changed();
        if self.page_sizes() != old {
            self.queue_resize();
        }
        self.queue_draw();
    }

    /// Shows another image for a page, until its real one.
    pub fn set_page(&self, page: usize, image: Image) {
        self.imp()
            .textures
            .borrow_mut()
            .insert(page, texture(image));
        self.queue_draw();
    }

    /// Shows these images for the pages that have none.
    pub fn fill_pages(&self, images: Vec<(usize, Image)>) {
        let mut textures = self.imp().textures.borrow_mut();
        for (page, image) in images {
            textures.entry(page).or_insert_with(|| texture(image));
        }
        self.queue_draw();
    }

    pub fn update_pages(&self, keep: &Range<usize>, images: Vec<(usize, Image)>) {
        let mut textures = self.imp().textures.borrow_mut();
        textures.retain(|page, _| keep.contains(page));
        for (page, image) in images {
            textures.insert(page, texture(image));
        }
        self.queue_draw();
    }

    pub fn caret(&self) -> Option<Spot> {
        self.imp().caret.get()
    }

    pub fn set_caret(&self, spot: Option<Spot>, selection: Vec<Range<usize>>) {
        self.imp().caret.set(spot);
        self.imp().selection.replace(selection);
        self.imp().caret_on.set(true);
        self.queue_draw();
    }

    /// The words to underline, in the text of the layout shown.
    pub fn set_misspelled(&self, words: Vec<Range<usize>>) {
        if *self.imp().misspelled.borrow() != words {
            self.imp().misspelled.replace(words);
            self.queue_draw();
        }
    }

    /// The places to underline in the other files of the book, on the pages shown.
    pub fn set_misspelled_elsewhere(&self, places: Vec<(usize, [f32; 4])>) {
        if *self.imp().elsewhere.borrow() != places {
            self.imp().elsewhere.replace(places);
            self.queue_draw();
        }
    }

    /// Whether the selected object has squares at its corners, to change its size.
    pub fn set_resizable(&self, resizable: bool) {
        self.imp().resizable.set(resizable);
        self.imp().resized.set(None);
        self.queue_draw();
    }

    /// The frame of the object while it is dragged, in points on its page.
    pub fn set_resized(&self, frame: Option<[f32; 4]>) {
        self.imp().resized.set(frame);
        self.queue_draw();
    }

    /// Where the border of a column would go: the page, the place across, top and bottom.
    pub fn set_guide(&self, guide: Option<(usize, [f32; 3])>) {
        self.imp().guide.set(guide);
        self.queue_draw();
    }

    /// The border between two columns of a table at a point.
    pub fn border_at(&self, x: f64, y: f64) -> Option<Border> {
        let layout = self.layout()?;
        let (page, x, y) = self.page_at(x, y)?;
        let near = 4.0 / self.imp().zoom.get() as f32;
        layout.map.border(page, x, y, near)
    }

    /// The corner of the selected object at a point: its frame, in points on its page,
    /// and whether the corner is at the right and at the bottom.
    pub fn corner_at(&self, x: f64, y: f64) -> Option<([f32; 4], bool, bool)> {
        if !self.imp().resizable.get() {
            return None;
        }
        let layout = self.layout()?;
        let selection = self.imp().selection.borrow();
        let (page, x, y) = self.page_at(x, y)?;
        let frame = layout.map.object(page, selection.first()?)?;
        let near = (HANDLE + 3.0) / self.imp().zoom.get() as f32;
        let at = |a: f32, b: f32| (a - b).abs() <= near;
        let [x0, top, x1, bottom] = frame;
        ((at(x, x0) || at(x, x1)) && (at(y, top) || at(y, bottom)))
            .then(|| (frame, at(x, x1), at(y, bottom)))
    }

    /// Shows or hides the caret in turn; it stays there if the system wants it still.
    pub fn blink(&self, blinks: bool) {
        let on = !blinks || !self.imp().caret_on.get();
        if self.imp().caret_on.replace(on) != on {
            self.queue_draw();
        }
    }

    pub fn zoom(&self) -> f64 {
        self.imp().zoom.get() / FULL_SIZE
    }

    /// The zoom at which the widest page takes all of a width.
    pub fn zoom_for_width(&self, width: i32) -> Option<f64> {
        let pages = self.page_sizes().into_iter().map(|(w, _)| w);
        let widest = pages.reduce(f32::max).filter(|w| *w > 0.0)?;
        Some(self.zoom() * f64::from((width as f32 - 2.0 * MARGIN) / widest))
    }

    pub fn set_zoom(&self, zoom: f64) {
        self.imp().zoom.set(zoom.clamp(0.4, 4.0) * FULL_SIZE);
        self.queue_resize();
        self.queue_draw();
    }

    /// Records what is on screen; returns the pages and their resolution.
    pub fn set_visible_area(&self, top: f64, height: f64) -> (Range<usize>, f64) {
        let (top, bottom) = (top as f32, (top + height) as f32);
        self.imp().visible.set((top, bottom));
        self.queue_draw();
        let shown: Vec<usize> = self
            .page_rects()
            .iter()
            .enumerate()
            .filter(|(_, r)| r.y() + r.height() >= top && r.y() <= bottom)
            .map(|(i, _)| i)
            .collect();
        let pages = shown
            .first()
            .map_or(0..1, |first| *first..shown[shown.len() - 1] + 1);
        (pages, self.imp().zoom.get() * self.scale())
    }

    /// The page under a point (or the closest one) and the point on it, in points.
    pub fn page_at(&self, x: f64, y: f64) -> Option<(usize, f32, f32)> {
        let zoom = self.imp().zoom.get() as f32;
        let (x, y) = (x as f32, y as f32);
        let distance = |r: &graphene::Rect| (r.y() - y).max(y - r.y() - r.height()).max(0.0);
        let (page, rect) = self
            .page_rects()
            .into_iter()
            .enumerate()
            .min_by(|a, b| distance(&a.1).total_cmp(&distance(&b.1)))?;
        Some((page, (x - rect.x()) / zoom, (y - rect.y()) / zoom))
    }
}

pub fn texture(image: Image) -> gdk::MemoryTexture {
    gdk::MemoryTexture::new(
        image.width as i32,
        image.height as i32,
        gdk::MemoryFormat::R8g8b8a8Premultiplied,
        &glib::Bytes::from_owned(image.data),
        image.width as usize * 4,
    )
}
