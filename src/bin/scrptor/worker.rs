//! Background thread that lays out and draws, so that typing never waits.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvError, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use scrptor::engine::{Engine, Image, Layout, give_back_memory, render, without_placeholders};
use scrptor::quick::{Base, Preview, Quick};

/// Documents that take longer than this also get quick previews.
const SLOW: Duration = Duration::from_millis(40);

/// After this long without anything to do, the memory that is not used is given back.
const REST: Duration = Duration::from_secs(2);

/// Requests from the interface.
pub enum Job {
    /// Another project was opened, or a document alone (or it got a name).
    Open {
        main: Option<PathBuf>,
        /// The file being written; the main one if there is none.
        active: Option<PathBuf>,
    },
    /// The text of a file of the project that is not being written, if it is open in the
    /// editor; without one it is read from disk again.
    File { path: PathBuf, text: Option<String> },
    /// Lay out this version of the text of the active file. What was sent for another one
    /// stays as its text.
    Layout {
        version: u64,
        /// The active file, if it is not the main one.
        file: Option<PathBuf>,
        text: String,
        placeholders: Vec<usize>,
        /// In the document, without the placeholders.
        caret: usize,
    },
    /// Make the PDF of the project with this text in the active file.
    Pdf {
        file: Option<PathBuf>,
        text: String,
        /// Only the pages of this file.
        only: Option<PathBuf>,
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
    /// The main file.
    Open(Option<PathBuf>),
    Base(Box<Base>),
    Text {
        version: u64,
        file: Option<PathBuf>,
        text: String,
        placeholders: Vec<usize>,
        caret: usize,
    },
}

/// A text to lay out.
struct Request {
    version: u64,
    file: Option<PathBuf>,
    text: String,
    placeholders: Vec<usize>,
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
            Job::Open { main, .. } => {
                self.slow.store(false, Ordering::Relaxed);
                let _ = self.quick.send(QuickJob::Open(main.clone()));
            }
            Job::Layout {
                version,
                file,
                text,
                placeholders,
                caret,
            } if self.slow.load(Ordering::Relaxed) => {
                let _ = self.quick.send(QuickJob::Text {
                    version: *version,
                    file: file.clone(),
                    text: without_placeholders(text, placeholders),
                    placeholders: placeholders.clone(),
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

fn run_quick(inbox: &Receiver<QuickJob>, outbox: &async_channel::Sender<Answer>) {
    let mut quick = Quick::new(None);
    let mut main = None;
    while let Ok(first) = inbox.recv() {
        let mut request = None;
        for job in std::iter::once(first).chain(inbox.try_iter()) {
            match job {
                QuickJob::Open(path) => {
                    quick = Quick::new(path.as_deref());
                    main = path;
                    request = None;
                }
                QuickJob::Base(base) => quick.set_base(*base),
                QuickJob::Text {
                    version,
                    file,
                    text,
                    placeholders,
                    caret,
                } => request = Some((version, file, text, placeholders, caret)),
            }
        }
        if let Some((version, file, text, placeholders, caret)) = request
            && quick.is_of(file.as_deref().or(main.as_deref()))
            && let Some(preview) = quick.preview(&text, caret, &placeholders)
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
        let mut main = None;
        let mut current: Option<(u64, String, Arc<Layout>)> = None;
        let mut view = (0..2, 2.0);
        let mut drawn: HashMap<usize, ((u128, f64), Image)> = HashMap::new();

        let mut used = false;
        loop {
            let first = match inbox.recv_timeout(REST) {
                Err(RecvTimeoutError::Timeout) => {
                    if std::mem::take(&mut used) {
                        give_back_memory();
                    }
                    inbox.recv()
                }
                first => first.map_err(|_| RecvError),
            };
            let Ok(first) = first else {
                return;
            };
            used = true;
            // Only the latest text and the latest view matter.
            let mut request: Option<Request> = None;
            for job in std::iter::once(first).chain(inbox.try_iter()) {
                match job {
                    Job::Open { main: path, active } => {
                        engine = Engine::new(path.as_deref());
                        main = path;
                        activate(&mut engine, active.as_deref(), main.as_deref());
                        request = None;
                    }
                    Job::File { path, text } => {
                        let its =
                            |r: &Request| r.file.as_deref().or(main.as_deref()) == Some(&path);
                        if text.is_none() && request.as_ref().is_some_and(its) {
                            request = None;
                        }
                        engine.set_file(&path, text.as_deref());
                    }
                    Job::Layout {
                        version,
                        file,
                        text,
                        placeholders,
                        ..
                    } => {
                        let next = Request {
                            version,
                            file,
                            text,
                            placeholders,
                        };
                        if let Some(old) = request.replace(next) {
                            keep(&mut engine, &old, main.as_deref());
                        }
                    }
                    Job::Pdf {
                        file,
                        text,
                        only,
                        reply,
                    } => {
                        if let Some(old) = &request {
                            keep(&mut engine, old, main.as_deref());
                        }
                        activate(&mut engine, file.as_deref(), main.as_deref());
                        let pdf = match only {
                            Some(only) => engine.pdf_of(&text, &only),
                            None => engine.pdf(&text),
                        };
                        let _ = reply.send_blocking(pdf);
                    }
                    Job::View { pages, scale } => view = (pages, scale),
                }
            }

            if let Some(Request {
                version,
                file,
                text,
                placeholders,
            }) = request
            {
                let start = Instant::now();
                let own = without_placeholders(&text, &placeholders);
                activate(&mut engine, file.as_deref(), main.as_deref());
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

/// Makes a file the active one: the main one, if there is none.
fn activate(engine: &mut Engine, file: Option<&Path>, main: Option<&Path>) {
    if let Some(file) = file.or(main) {
        engine.set_active(file);
    }
}

/// Keeps the text of a request that is not laid out, because a newer one follows: it can
/// be of another file.
fn keep(engine: &mut Engine, old: &Request, main: Option<&Path>) {
    if let Some(file) = old.file.as_deref().or(main) {
        let text = without_placeholders(&old.text, &old.placeholders);
        engine.set_file(file, Some(&text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first layout of this version.
    fn layout(answers: &async_channel::Receiver<Answer>, wanted: u64) -> Arc<Layout> {
        loop {
            match answers.recv_blocking().expect("an answer") {
                Answer::Layout {
                    version, layout, ..
                } if version == wanted => return layout,
                Answer::Error { message, .. } => panic!("{message}"),
                _ => {}
            }
        }
    }

    #[test]
    fn a_text_is_kept_when_another_file_is_written() {
        let folder = std::env::temp_dir().join(format!("scrptor-worker-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let path = |name: &str| folder.join(name);
        let main_text = "#include \"a.typ\"\n\n#include \"b.typ\"\n";
        for (name, text) in [
            ("main.typ", main_text),
            ("a.typ", "old"),
            ("b.typ", "other"),
        ] {
            std::fs::write(path(name), text).unwrap();
        }
        let (jobs, answers) = start();
        let write = |version, name: &str, text: &str| {
            jobs.send(Job::Layout {
                version,
                file: Some(path(name)),
                text: text.into(),
                placeholders: Vec::new(),
                caret: 0,
            });
        };
        let letters = |layout: &Layout, name: &str| {
            let layout = layout.for_file(&path(name)).unwrap();
            layout.map.cells(0).len()
        };
        jobs.send(Job::Open {
            main: Some(path("main.typ")),
            active: Some(path("a.typ")),
        });
        // Whether or not the first one is laid out before the second arrives.
        write(1, "a.typ", "written now");
        write(2, "b.typ", "also this");
        let last = layout(&answers, 2);
        assert_eq!(last.active(), path("b.typ"));
        assert_eq!((letters(&last, "a.typ"), letters(&last, "b.typ")), (11, 9));

        // The PDF has both, and the file read from disk again the text of there.
        let (reply, pdf) = async_channel::bounded(1);
        jobs.send(Job::Pdf {
            file: Some(path("b.typ")),
            text: "also this".into(),
            only: Some(path("a.typ")),
            reply,
        });
        assert!(pdf.recv_blocking().unwrap().unwrap().starts_with(b"%PDF"));
        jobs.send(Job::File {
            path: path("a.typ"),
            text: None,
        });
        write(3, "b.typ", "also this");
        assert_eq!(letters(&layout(&answers, 3), "a.typ"), 3);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
