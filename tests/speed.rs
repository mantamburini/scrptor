//! Alone in its process: what Typst sets aside is shared by all the engines.

use std::time::{Duration, Instant};

use scrptor::engine::Engine;

#[test]
fn a_letter_after_a_pause_takes_as_long_as_the_others() {
    let line = "a long path over the mountain at evening ".repeat(18);
    let parts = (0..60).map(|n| format!("= Part {n}\n\n{}", format!("{line}\n\n").repeat(5)));
    let text: String = parts.collect();
    let mut engine = Engine::new(None);
    let mut letters = 0;
    let mut time = |changed: bool| {
        letters += usize::from(changed);
        let text = format!("Start{}\n\n{text}", "a".repeat(letters));
        let start = Instant::now();
        engine.layout_text(&text, Vec::new()).expect("compiles");
        start.elapsed()
    };
    time(true);
    let best = |times: &mut dyn Iterator<Item = Duration>| times.min().expect("some");
    let usual = best(&mut (0..4).map(|_| time(true)));
    let after = best(&mut (0..3).map(|_| {
        // The caret goes elsewhere: the same text is laid out again.
        for _ in 0..3 {
            time(false);
        }
        time(true)
    }));
    assert!(after < usual * 3, "{after:?} against {usual:?}");
}
