//! Background thread that lays out and draws, so that typing never waits.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use scrptor::engine::{Engine, Image, Layout, render};
use scrptor::model::PLACEHOLDER;
use scrptor::quick::{Base, Preview, Quick};

/// Documents that take longer than this also get quick previews.
const SLOW: Duration = Duration::from_millis(40);

/// Requests from the interface.
pub enum Job {
    /// Another file was opened (or the document got a name).
    Open(Option<PathBuf>),
    /// Lay out this version of the text.
    Layout {
        version: u64,
        text: String,
        placeholders: Vec<usize>,
        /// In the document, without the placeholders.
        caret: usize,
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
        /// The error of Typst, if some code was set aside.
        problem: Option<String>,
    },
    Error {
        version: u64,
        message: String,
    },
    /// The paragraph being written, before the layout of this version is ready.
    Quick {
        version: u64,
        preview: Preview,
    },
    /// New drawings of this version; those outside of `keep` can be thrown away.
    Pages {
        version: u64,
        keep: Range<usize>,
        images: Vec<(usize, Image)>,
    },
}

/// Requests for the thread of the previews.
enum QuickJob {
    Open(Option<PathBuf>),
    Base(Box<Base>),
    Text {
        version: u64,
        text: String,
        caret: usize,
    },
}

/// Where to send requests.
pub struct Jobs {
    layout: Sender<Job>,
    quick: Sender<QuickJob>,
    /// Whether the document is slow enough for previews.
    slow: Arc<AtomicBool>,
    /// Pages with a preview in place of their drawing.
    covered: Arc<Mutex<HashSet<usize>>>,
}

impl Jobs {
    pub fn send(&self, job: Job) {
        match &job {
            Job::Open(path) => {
                self.slow.store(false, Ordering::Relaxed);
                let _ = self.quick.send(QuickJob::Open(path.clone()));
            }
            Job::Layout {
                version,
                text,
                placeholders,
                caret,
            } if self.slow.load(Ordering::Relaxed) => {
                let _ = self.quick.send(QuickJob::Text {
                    version: *version,
                    text: document_text(text, placeholders),
                    caret: *caret,
                });
            }
            _ => {}
        }
        let _ = self.layout.send(job);
    }

    /// The page on screen is not the last one drawn: it will be sent again.
    pub fn cover(&self, page: usize) {
        let covered = self.covered.lock();
        covered.unwrap_or_else(PoisonError::into_inner).insert(page);
    }
}

/// The text without the placeholders, given by their places in it.
fn document_text(text: &str, placeholders: &[usize]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (i, place) in placeholders.iter().enumerate() {
        let at = place + i * PLACEHOLDER.len_utf8();
        out.push_str(&text[done..at]);
        done = at + PLACEHOLDER.len_utf8();
    }
    out.push_str(&text[done..]);
    out
}

fn run_quick(inbox: &Receiver<QuickJob>, outbox: &async_channel::Sender<Answer>) {
    let mut quick = Quick::new(None);
    while let Ok(first) = inbox.recv() {
        let mut request = None;
        for job in std::iter::once(first).chain(inbox.try_iter()) {
            match job {
                QuickJob::Open(path) => {
                    quick = Quick::new(path.as_deref());
                    request = None;
                }
                QuickJob::Base(base) => quick.set_base(*base),
                QuickJob::Text {
                    version,
                    text,
                    caret,
                } => request = Some((version, text, caret)),
            }
        }
        if let Some((version, text, caret)) = request
            && let Some(preview) = quick.preview(&text, caret)
            && outbox
                .send_blocking(Answer::Quick { version, preview })
                .is_err()
        {
            return;
        }
    }
}

/// Starts the threads.
pub fn start() -> (Jobs, async_channel::Receiver<Answer>) {
    let (jobs, inbox) = channel();
    let (outbox, answers) = async_channel::unbounded();
    let (quick, quick_inbox) = channel();
    let jobs = Jobs {
        layout: jobs,
        quick: quick.clone(),
        slow: Arc::default(),
        covered: Arc::default(),
    };
    let quick_outbox = outbox.clone();
    let worker = Worker {
        outbox,
        quick,
        slow: jobs.slow.clone(),
        covered: jobs.covered.clone(),
    };
    let start = |name: &str, run: Box<dyn FnOnce() + Send>| {
        thread::Builder::new()
            .name(name.into())
            .stack_size(16 * 1024 * 1024)
            .spawn(run)
            .expect("the system can start a thread");
    };
    start("layout", Box::new(move || worker.run(&inbox)));
    start(
        "preview",
        Box::new(move || run_quick(&quick_inbox, &quick_outbox)),
    );
    (jobs, answers)
}

/// The thread of the complete layouts.
struct Worker {
    outbox: async_channel::Sender<Answer>,
    quick: Sender<QuickJob>,
    slow: Arc<AtomicBool>,
    covered: Arc<Mutex<HashSet<usize>>>,
}

impl Worker {
    fn run(&self, inbox: &Receiver<Job>) {
        let outbox = &self.outbox;
        let mut engine = Engine::new(None);
        let mut current: Option<(u64, String, Arc<Layout>)> = None;
        let mut view = (0..2, 2.0);
        let mut drawn: HashMap<usize, ((u128, f64), Image)> = HashMap::new();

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
                        ..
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
                let start = Instant::now();
                let own = document_text(&text, &placeholders);
                let answer = match engine.layout_anyway(&text, placeholders) {
                    Ok((layout, problem)) => {
                        self.slow.store(start.elapsed() > SLOW, Ordering::Relaxed);
                        let covered = self.covered.lock();
                        for page in covered.unwrap_or_else(PoisonError::into_inner).drain() {
                            drawn.remove(&page);
                        }
                        let layout = Arc::new(layout);
                        current = Some((version, own, layout.clone()));
                        Answer::Layout {
                            version,
                            layout,
                            problem,
                        }
                    }
                    Err(message) => Answer::Error { version, message },
                };
                if outbox.send_blocking(answer).is_err() {
                    return;
                }
            }

            if let Some((version, text, layout)) = &current {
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
                    if drawn.get(&index).map(|(key, _)| key) != Some(&key) {
                        let image = render(page, *scale);
                        drawn.insert(index, (key, image.clone()));
                        images.push((index, image));
                    }
                }
                if self.slow.load(Ordering::Relaxed) {
                    let visible = drawn
                        .iter()
                        .map(|(page, (_, image))| (*page, image.clone()));
                    let _ = self.quick.send(QuickJob::Base(Box::new(Base {
                        text: text.clone(),
                        layout: layout.clone(),
                        images: visible.collect(),
                        scale: *scale,
                    })));
                }
                if outbox
                    .send_blocking(Answer::Pages {
                        version: *version,
                        keep,
                        images,
                    })
                    .is_err()
                {
                    return;
                }
            }
        }
    }
}
