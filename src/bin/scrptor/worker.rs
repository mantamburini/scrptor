//! Background thread that lays out and draws, so that typing never waits.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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
    /// Pages on screen, drawn while a complete layout is on its way: only for those that
    /// have no drawing at all.
    Meanwhile(Vec<(usize, Image)>),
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
    /// These pages are on screen, and the other thread is at work on a layout.
    View {
        pages: Range<usize>,
        scale: f64,
    },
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
    /// The last version sent, and the last one laid out.
    asked: AtomicU64,
    done: Arc<AtomicU64>,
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
            } => {
                self.asked.store(*version, Ordering::Relaxed);
                if !self.slow.load(Ordering::Relaxed) {
                    let _ = self.layout.send(job);
                    return;
                }
                let _ = self.quick.send(QuickJob::Text {
                    version: *version,
                    file: file.clone(),
                    text: without_placeholders(text, placeholders),
                    placeholders: placeholders.clone(),
                    caret: *caret,
                });
            }
            // The other thread would draw them only at the end of its layout.
            Job::View { pages, scale }
                if self.asked.load(Ordering::Relaxed) > self.done.load(Ordering::Relaxed) =>
            {
                let (pages, scale) = (pages.clone(), *scale);
                let _ = self.quick.send(QuickJob::View { pages, scale });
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
    let mut layout: Option<Arc<Layout>> = None;
    while let Ok(first) = inbox.recv() {
        let mut request = None;
        let mut view = None;
        for job in std::iter::once(first).chain(inbox.try_iter()) {
            match job {
                QuickJob::Open(path) => {
                    quick = Quick::new(path.as_deref());
                    main = path;
                    layout = None;
                    request = None;
                    view = None;
                }
                QuickJob::Base(base) => {
                    layout = Some(base.layout.clone());
                    quick.set_base(*base);
                }
                QuickJob::View { pages, scale } => view = Some((pages, scale)),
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
            && quick.turn_to(file.as_deref().or(main.as_deref()))
            && let Some(preview) = quick.preview(&text, caret, &placeholders)
            && outbox
                .send_blocking(Answer::Quick { version, preview })
                .is_err()
        {
            return;
        }
        if let (Some((pages, scale)), Some(layout)) = (view, &layout) {
            let shown = layout.document.pages().iter().enumerate();
            let shown = shown.take(pages.end).skip(pages.start);
            let images = shown.map(|(index, page)| (index, render(page, scale)));
            let images = Answer::Meanwhile(images.collect());
            if outbox.send_blocking(images).is_err() {
                return;
            }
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
        asked: AtomicU64::default(),
        done: Arc::default(),
    };
    let quick_outbox = outbox.clone();
    let worker = Worker {
        outbox,
        quick,
        slow: jobs.slow.clone(),
        covered: jobs.covered.clone(),
        done: jobs.done.clone(),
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
    done: Arc<AtomicU64>,
}

/// Pages that are drawn, with what they were drawn from.
type Drawn = HashMap<usize, ((u128, f64), Image)>;

/// Draws those of these pages that are not as they were.
fn draw(
    layout: &Layout,
    pages: Range<usize>,
    scale: f64,
    drawn: &mut Drawn,
) -> Vec<(usize, Image)> {
    let mut images = Vec::new();
    let all = layout.document.pages().iter().enumerate();
    for (index, page) in all.take(pages.end).skip(pages.start) {
        let key = (typst::utils::hash128(page), scale);
        if drawn.get(&index).map(|(key, _)| key) != Some(&key) {
            let image = render(page, scale);
            drawn.insert(index, (key, image.clone()));
            images.push((index, image));
        }
    }
    images
}

impl Worker {
    fn run(&self, inbox: &Receiver<Job>) {
        let outbox = &self.outbox;
        let mut engine = Engine::new(None);
        let mut main = None;
        let mut current: Option<(u64, String, Arc<Layout>)> = None;
        let mut view = (0..2, 2.0);
        let mut drawn = Drawn::new();
        // Whether `current` is of the document of before.
        let mut left = false;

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
            let mut moved = false;
            for job in std::iter::once(first).chain(inbox.try_iter()) {
                match job {
                    Job::Open { main: path, active } => {
                        engine = Engine::new(path.as_deref());
                        main = path;
                        left = true;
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
                    Job::View { pages, scale } => {
                        view = (pages, scale);
                        moved = true;
                    }
                }
            }

            // The pages that come into view are not left white until the end of a layout.
            if moved
                && !left
                && request.is_some()
                && let Some((version, _, layout)) = &current
            {
                let (pages, scale) = &view;
                let images = draw(layout, pages.clone(), *scale, &mut drawn);
                if !self.send_pages(*version, pages, images) {
                    return;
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
                        // A text that is the same takes no time, however long it is.
                        let slow = start.elapsed() > SLOW;
                        if slow || !engine.is_unchanged() {
                            self.slow.store(slow, Ordering::Relaxed);
                        }
                        let covered = self.covered.lock();
                        for page in covered.unwrap_or_else(PoisonError::into_inner).drain() {
                            drawn.remove(&page);
                        }
                        let layout = Arc::new(layout);
                        current = Some((version, own, layout.clone()));
                        left = false;
                        Answer::Layout {
                            version,
                            layout,
                            problem,
                        }
                    }
                    Err(message) => Answer::Error { version, message },
                };
                self.done.store(version, Ordering::Relaxed);
                if outbox.send_blocking(answer).is_err() {
                    return;
                }
            }

            if let Some((version, text, layout)) = &current {
                let (pages, scale) = &view;
                // First what is seen, then the pages around it.
                let images = draw(layout, pages.clone(), *scale, &mut drawn);
                if !images.is_empty() && !self.send_pages(*version, pages, images) {
                    return;
                }
                let keep = around(pages);
                drawn.retain(|page, _| keep.contains(page));
                let images = draw(layout, keep, *scale, &mut drawn);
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
                if !self.send_pages(*version, pages, images) {
                    return;
                }
            }
        }
    }

    /// Sends drawings, with `pages` on screen. False if nobody listens any more.
    fn send_pages(&self, version: u64, pages: &Range<usize>, images: Vec<(usize, Image)>) -> bool {
        let keep = around(pages);
        let answer = Answer::Pages {
            version,
            keep,
            images,
        };
        self.outbox.send_blocking(answer).is_ok()
    }
}

/// The pages to have ready when these are on screen.
fn around(pages: &Range<usize>) -> Range<usize> {
    pages.start.saturating_sub(1)..pages.end + 1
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

    /// An invented text of about sixty pages, slow enough to have previews.
    fn long_text() -> String {
        let line = "a long path over the mountain at evening ".repeat(18);
        format!("Start.\n\n{}", format!("{}.\n\n", line.trim()).repeat(300))
    }

    fn write(jobs: &Jobs, version: u64, text: &str) {
        jobs.send(Job::Layout {
            version,
            file: None,
            text: text.into(),
            placeholders: Vec::new(),
            caret: 5,
        });
    }

    /// Waits for the last drawing of the first layout: the previews have their base.
    fn drawn(answers: &async_channel::Receiver<Answer>) {
        let last = |images: &[(usize, Image)]| images.iter().any(|(page, _)| *page == 2);
        while !matches!(answers.recv_blocking(), Ok(Answer::Pages { images, .. }) if last(&images))
        {
        }
    }

    #[test]
    fn the_first_letter_after_a_move_has_its_preview() {
        let (jobs, answers) = start();
        let text = long_text();
        write(&jobs, 1, &text);
        layout(&answers, 1);
        // The caret went elsewhere: the same text again, which takes no time.
        for version in 2..4 {
            write(&jobs, version, &text);
            layout(&answers, version);
        }
        // Its drawings, and with them the base of the previews.
        while !matches!(answers.recv_blocking(), Ok(Answer::Pages { .. })) {}
        write(&jobs, 4, &text.replacen("Start", "Starta", 1));
        loop {
            match answers.recv_blocking().expect("an answer") {
                Answer::Quick { version: 4, .. } => break,
                Answer::Layout { version: 4, .. } => panic!("only the complete layout"),
                _ => {}
            }
        }
    }

    #[test]
    fn the_first_letter_in_another_chapter_has_its_preview() {
        let folder = std::env::temp_dir().join(format!("scrptor-turn-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let (main, part) = (folder.join("main.typ"), folder.join("part.typ"));
        let main_text = "= Book\n\n#include \"part.typ\"\n";
        let text = long_text();
        std::fs::write(&main, main_text).unwrap();
        std::fs::write(&part, &text).unwrap();
        let (jobs, answers) = start();
        jobs.send(Job::Open {
            main: Some(main),
            active: None,
        });
        write(&jobs, 1, main_text);
        layout(&answers, 1);
        drawn(&answers);
        // The caret is in the chapter now, which is on the same pages.
        jobs.send(Job::Layout {
            version: 2,
            file: Some(part),
            text: text.replacen("Start", "Starta", 1),
            placeholders: Vec::new(),
            caret: 6,
        });
        loop {
            match answers.recv_blocking().expect("an answer") {
                Answer::Quick { version: 2, .. } => break,
                Answer::Layout { version: 2, .. } => panic!("only the complete layout"),
                _ => {}
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_page_far_away_is_drawn_while_a_layout_is_running() {
        let (jobs, answers) = start();
        let text = long_text();
        write(&jobs, 1, &text);
        layout(&answers, 1);
        drawn(&answers);
        // All of it changes, so that the layout is long; then the end is on screen.
        write(&jobs, 2, &text.replace("path", "way"));
        thread::sleep(Duration::from_millis(5));
        jobs.send(Job::View {
            pages: 40..41,
            scale: 1.0,
        });
        loop {
            let images = match answers.recv_blocking().expect("an answer") {
                Answer::Meanwhile(images) | Answer::Pages { images, .. } => images,
                Answer::Layout { .. } => panic!("white until the layout is ready"),
                _ => continue,
            };
            if images.iter().any(|(page, _)| *page == 40) {
                break;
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
