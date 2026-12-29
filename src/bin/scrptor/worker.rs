//! Background thread that lays out and draws, so that typing never waits.

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use scrptor::engine::{Engine, Image, Layout, render};

/// Requests from the interface.
pub enum Job {
    /// Another file was opened (or the document got a name).
    Open(Option<PathBuf>),
    /// Lay out this version of the text.
    Layout {
        version: u64,
        text: String,
        placeholders: Vec<usize>,
    },
    /// Make the PDF of this text.
    Pdf {
        text: String,
        reply: async_channel::Sender<Result<Vec<u8>, String>>,
    },
    /// These pages are on screen, at this many pixels per point.
    View { pages: Range<usize>, scale: f64 },
}

/// Answers for the interface.
pub enum Answer {
    Layout {
        version: u64,
        layout: Arc<Layout>,
    },
    Error {
        version: u64,
        message: String,
    },
    /// New drawings; those outside of `keep` can be thrown away.
    Pages {
        keep: Range<usize>,
        images: Vec<(usize, Image)>,
    },
}

/// Starts the thread.
pub fn start() -> (Sender<Job>, async_channel::Receiver<Answer>) {
    let (jobs, inbox) = channel();
    let (outbox, answers) = async_channel::unbounded();
    thread::Builder::new()
        .name("layout".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(move || run(&inbox, &outbox))
        .expect("the system can start a thread");
    (jobs, answers)
}

fn run(inbox: &Receiver<Job>, outbox: &async_channel::Sender<Answer>) {
    let mut engine = Engine::new(None);
    let mut current: Option<Arc<Layout>> = None;
    let mut view = (0..2, 2.0);
    let mut drawn: HashMap<usize, (u128, f64)> = HashMap::new();

    while let Ok(first) = inbox.recv() {
        // Only the latest text and the latest view matter.
        let mut request = None;
        for job in std::iter::once(first).chain(inbox.try_iter()) {
            match job {
                Job::Open(path) => {
                    engine = Engine::new(path.as_deref());
                    request = None;
                }
                Job::Layout {
                    version,
                    text,
                    placeholders,
                } => {
                    request = Some((version, text, placeholders));
                }
                Job::Pdf { text, reply } => {
                    let _ = reply.send_blocking(engine.pdf(&text));
                }
                Job::View { pages, scale } => view = (pages, scale),
            }
        }

        if let Some((version, text, placeholders)) = request {
            let answer = match engine.layout_text(&text, placeholders) {
                Ok(layout) => {
                    let layout = Arc::new(layout);
                    current = Some(layout.clone());
                    Answer::Layout { version, layout }
                }
                Err(message) => Answer::Error { version, message },
            };
            if outbox.send_blocking(answer).is_err() {
                return;
            }
        }

        if let Some(layout) = &current {
            let (pages, scale) = &view;
            let keep = pages.start.saturating_sub(1)..pages.end + 1;
            drawn.retain(|page, _| keep.contains(page));
            let mut images = Vec::new();
            for (index, page) in layout
                .document
                .pages()
                .iter()
                .enumerate()
                .take(keep.end)
                .skip(keep.start)
            {
                let key = (typst::utils::hash128(page), *scale);
                if drawn.get(&index) != Some(&key) {
                    images.push((index, render(page, *scale)));
                    drawn.insert(index, key);
                }
            }
            if outbox
                .send_blocking(Answer::Pages { keep, images })
                .is_err()
            {
                return;
            }
        }
    }
}
