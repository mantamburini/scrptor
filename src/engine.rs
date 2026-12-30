//! Compilation and rendering, without any graphical interface.

use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use typst::WorldExt;
use typst::diag::SourceDiagnostic;
use typst::ecow::{EcoVec, eco_vec};
use typst::syntax::{DiagSpan, LinkedNode, Side, Source, Span, SyntaxKind};
use typst_kit::fonts::FontStore;
use typst_layout::{Page, PagedDocument};
use typst_pdf::PdfOptions;
use typst_render::RenderOptions;

use crate::map::PageMap;
use crate::model::Document;
use crate::syntax::{call_name, code_around};
use crate::world::{EditorWorld, load_fonts};

/// How many compilations a cached result survives without being used.
const CACHE_AGE: usize = 10;

/// How many pieces of code that do not work are set aside to show the rest.
const MOST_PROBLEMS: usize = 8;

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
        if let Some(code) = endless(self.world.main_source()) {
            return Err(ENDLESS.replace("{}", &text[code]));
        }
        let result = compile(&self.world);
        comemo::evict(CACHE_AGE);
        match result {
            Ok(document) => {
                let map = PageMap::new(&document, self.world.main_source(), placeholders);
                Ok(Layout { document, map })
            }
            Err(errors) => Err(messages(&errors)),
        }
    }

    /// Like [`Engine::layout_text`], but code that does not work is replaced by a sign
    /// on the page: the rest can still be seen and edited. The error comes along.
    pub fn layout_anyway(
        &mut self,
        text: &str,
        placeholders: Vec<usize>,
    ) -> Result<(Layout, Option<String>), String> {
        let mut text = text.to_owned();
        let mut problem = None;
        for _ in 0..=MOST_PROBLEMS {
            self.world.set_text(&text);
            if let Some(code) = endless(self.world.main_source()) {
                problem.get_or_insert_with(|| ENDLESS.replace("{}", &text[code.clone()]));
                text.replace_range(code.clone(), &sign(code.len()));
                continue;
            }
            let result = compile(&self.world);
            comemo::evict(CACHE_AGE);
            let errors = match result {
                Ok(document) => {
                    let map = PageMap::new(&document, self.world.main_source(), placeholders);
                    return Ok((Layout { document, map }, problem));
                }
                Err(errors) => errors,
            };
            let message = problem.get_or_insert_with(|| messages(&errors)).clone();
            let mut places: Vec<_> = errors.iter().filter_map(|e| self.place(e)).collect();
            places.sort_by_key(|range| range.start);
            let mut done = 0;
            let mut changed = false;
            for place in places {
                if place.start >= done {
                    done = place.end;
                    changed |= text[place.clone()] != sign(place.len());
                    text.replace_range(place.clone(), &sign(place.len()));
                }
            }
            if !changed {
                return Err(message);
            }
        }
        Err(problem.unwrap_or_default())
    }

    /// The code in the document an error comes from, even through other files.
    fn place(&self, error: &SourceDiagnostic) -> Option<Range<usize>> {
        let main = self.world.main_source();
        std::iter::once(error.span)
            .chain(error.trace.iter().map(|call| DiagSpan::from(call.span)))
            .filter(|span| span.id() == Some(main.id()))
            .filter_map(|span| self.world.range(span))
            .find_map(|range| broken_code(main, range))
    }

    /// The PDF of a text: always the real one, without the caret stand-in.
    pub fn pdf(&mut self, text: &str) -> Result<Vec<u8>, String> {
        self.world.set_text(text);
        if let Some(code) = endless(self.world.main_source()) {
            return Err(ENDLESS.replace("{}", &text[code]));
        }
        let document = compile(&self.world).map_err(|errors| messages(&errors))?;
        pdf(&document)
    }
}

/// Turns every page into a PDF.
fn pdf(document: &PagedDocument) -> Result<Vec<u8>, String> {
    careful(|| typst_pdf::pdf(document, &PdfOptions::default()))?
        .map_err(|errors| messages(&errors))
}

/// Runs a part of Typst that could stop for a mistake of its own: the program goes on.
fn careful<T>(run: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(run)).map_err(|cause| {
        let cause = cause
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| cause.downcast_ref::<&str>().copied())
            .unwrap_or_default();
        format!("{CRASHED}: {cause}")
    })
}

/// Lays out the document; what stops Typst is an error like the others.
pub(crate) fn compile(world: &EditorWorld) -> Result<PagedDocument, EcoVec<SourceDiagnostic>> {
    careful(|| typst::compile::<PagedDocument>(world).output).unwrap_or_else(|message| {
        let error = SourceDiagnostic::error(Span::detached(), message);
        Err(eco_vec![error])
    })
}

/// What Typst says when it stops for a mistake of its own.
const CRASHED: &str = "Typst stopped on this document";

const ENDLESS: &str = "a list of contents cannot be in a note of a title or of a caption: {}";

/// A list of contents that lists itself, in a note of a heading or of a caption: Typst
/// 0.15 would go on forever.
fn endless(source: &Source) -> Option<Range<usize>> {
    fn search(node: &LinkedNode, title: bool, note: bool) -> Option<Range<usize>> {
        let name = (node.kind() == SyntaxKind::FuncCall)
            .then(|| call_name(node))
            .flatten();
        let name = name.as_deref();
        if note && name == Some("outline") {
            return code_around(&node.leftmost_leaf()?);
        }
        let note = note || (title && name == Some("footnote"));
        let title = title || node.kind() == SyntaxKind::Heading || name == Some("figure");
        node.children().find_map(|c| search(&c, title, note))
    }
    source.text().contains("outline").then_some(())?;
    search(&LinkedNode::new(source.root()), false, false)
}

fn broken_code(source: &Source, range: Range<usize>) -> Option<Range<usize>> {
    let root = LinkedNode::new(source.root());
    let leaf = root
        .leaf_at(range.start, Side::After)
        .or_else(|| root.leaf_at(range.start, Side::Before))?;
    code_around(&leaf)
}

/// What is shown in place of `len` bytes of code: as long, so that nothing moves.
fn sign(len: usize) -> String {
    match len {
        8.. => format!("#(\"⚠\"{})", " ".repeat(len - 8)),
        6.. => format!("#(\"!\"{})", " ".repeat(len - 6)),
        _ => " ".repeat(len),
    }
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
    let Ok(pixmap) = careful(|| typst_render::render(page, &options)) else {
        // A picture that cannot be drawn: the page is empty, the text can be corrected.
        let pixels = |length: typst::layout::Abs| (length.to_pt() * pixels_per_point).ceil();
        let (width, height) = (pixels(page.frame.width()), pixels(page.frame.height()));
        let (width, height) = (width.max(1.0) as u32, height.max(1.0) as u32);
        return Image {
            width,
            height,
            data: vec![255; width as usize * height as usize * 4].into(),
        };
    };
    Image {
        width: pixmap.width(),
        height: pixmap.height(),
        data: pixmap.take().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typst_stops_and_the_program_goes_on() {
        assert_eq!(careful(|| 1), Ok(1));
        let stopped = careful(|| panic!("cannot {}", "draw"));
        assert_eq!(stopped, Err::<(), _>(format!("{CRASHED}: cannot draw")));
    }
}
