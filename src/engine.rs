//! Compilation and rendering, without any graphical interface.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use typst::diag::SourceDiagnostic;
use typst_kit::fonts::FontStore;
use typst_layout::{Page, PagedDocument};
use typst_pdf::PdfOptions;
use typst_render::RenderOptions;

use crate::map::PageMap;
use crate::model::Document;
use crate::world::{EditorWorld, load_fonts};

/// How many compilations a cached result survives without being used.
const CACHE_AGE: usize = 10;

/// A laid out document with its map to the text.
pub struct Layout {
    pub document: PagedDocument,
    pub map: PageMap,
}

/// Pixels that can be shared without copying them.
#[derive(Clone)]
pub struct Pixels(Arc<Vec<u8>>);

impl AsRef<[u8]> for Pixels {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl From<Vec<u8>> for Pixels {
    fn from(data: Vec<u8>) -> Self {
        Self(Arc::new(data))
    }
}

/// An RGBA image with premultiplied alpha.
#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub data: Pixels,
}

/// Compiles the versions of one document.
pub struct Engine {
    world: EditorWorld,
}

pub(crate) fn shared_fonts() -> Arc<FontStore> {
    static FONTS: OnceLock<Arc<FontStore>> = OnceLock::new();
    FONTS.get_or_init(load_fonts).clone()
}

/// The names of the available font families.
pub fn font_families() -> Vec<String> {
    shared_fonts()
        .book()
        .families()
        .map(|(name, _)| name.to_owned())
        .collect()
}

impl Engine {
    /// An engine for the file at `path`: images and imports are relative to it.
    pub fn new(path: Option<&Path>) -> Self {
        Self {
            world: EditorWorld::new(path, shared_fonts()),
        }
    }

    /// Lays out the current state of a document.
    pub fn layout(&mut self, doc: &Document) -> Result<Layout, String> {
        let (text, placeholders) = doc.layout_text();
        self.layout_text(&text, placeholders)
    }

    /// Lays out a text; `placeholders` are the offsets of the stand-ins.
    pub fn layout_text(&mut self, text: &str, placeholders: Vec<usize>) -> Result<Layout, String> {
        self.world.set_text(text);
        let result = typst::compile::<PagedDocument>(&self.world).output;
        comemo::evict(CACHE_AGE);
        match result {
            Ok(document) => {
                let map = PageMap::new(&document, self.world.main_source(), placeholders);
                Ok(Layout { document, map })
            }
            Err(errors) => Err(messages(&errors)),
        }
    }

    /// The PDF of a text: always the real one, without the caret stand-in.
    pub fn pdf(&mut self, text: &str) -> Result<Vec<u8>, String> {
        self.world.set_text(text);
        let document = typst::compile::<PagedDocument>(&self.world)
            .output
            .map_err(|errors| messages(&errors))?;
        pdf(&document)
    }
}

/// Turns every page into a PDF.
fn pdf(document: &PagedDocument) -> Result<Vec<u8>, String> {
    typst_pdf::pdf(document, &PdfOptions::default()).map_err(|errors| messages(&errors))
}

fn messages(errors: &[SourceDiagnostic]) -> String {
    let messages: Vec<_> = errors.iter().map(|e| e.message.to_string()).collect();
    messages.join("; ")
}

/// Renders a page at the given number of pixels per point.
pub fn render(page: &Page, pixels_per_point: f64) -> Image {
    let options = RenderOptions {
        pixel_per_pt: pixels_per_point.into(),
        ..RenderOptions::default()
    };
    let pixmap = typst_render::render(page, &options);
    Image {
        width: pixmap.width(),
        height: pixmap.height(),
        data: pixmap.take().into(),
    }
}
