//! Which tracks' files are not there, kept up to date from a thread of its own.
//!
//! **Missing** in the sidebar has a count beside it that is true without
//! anybody having asked for it, and that takes a question to the disk for
//! every track in the collection. [`crate::probe`] answers for the rows on
//! screen and [`crate::job::Job::LookForFiles`] for a sheet somebody opened;
//! this is the whole collection, again and again, so it is neither: asking it
//! as a job would put "looking for files" in the dock every half minute for as
//! long as the window was open.
//!
//! The window hands over the paths and draws with the last answer. A drive
//! pulled or plugged in is noticed at the next look, or sooner when a row on
//! screen says so first: see [`Watch::doubt`].

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long after one look the next begins.
const EVERY: Duration = Duration::from_secs(30);

/// How long, when a row on screen disagreed with the last look. As long as a
/// row's own answer is good for, so the two cannot chase each other.
const DOUBTED: Duration = crate::probe::FRESH;

/// A look that took a second is not begun again for ten: a network share that
/// is slow to answer is not kept busy answering.
const REST: u32 = 10;

type Wake = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;

pub struct Watch {
    ask: mpsc::Sender<Vec<PathBuf>>,
    answers: mpsc::Receiver<(HashSet<PathBuf>, Duration)>,
    wake: Wake,
    /// Asked and not yet answered.
    waiting: bool,
    /// When the last answer came and how long it took to get.
    last: Option<(Instant, Duration)>,
    doubted: bool,
}

impl Watch {
    pub fn start() -> Self {
        let (ask, asked) = mpsc::channel::<Vec<PathBuf>>();
        let (answer, answers) = mpsc::channel();
        let wake: Wake = Arc::default();
        let waking = wake.clone();
        let started =
            std::thread::Builder::new().name("looking for missing".into()).spawn(move || {
                while let Ok(paths) = asked.recv() {
                    let began = Instant::now();
                    let gone = paths.into_iter().filter(|path| !path.exists()).collect();
                    if answer.send((gone, began.elapsed())).is_err() {
                        return;
                    }
                    if let Some(wake) = waking.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                        wake();
                    }
                }
            });
        if let Err(e) = started {
            crate::error!("could not start looking for missing files: {e}");
        }
        Self { ask, answers, wake, waiting: false, last: None, doubted: false }
    }

    /// Have `wake` called whenever a look has something to hand back.
    pub fn wake_with(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        *self.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
    }

    /// Say that the last answer looks out of date, so the next look is soon.
    pub fn doubt(&mut self) {
        self.doubted = true;
    }

    /// The paths that are not there, when a look has finished since this was
    /// last called. Begins the next look when it is time for one, and only
    /// then asks for `paths`, which is a copy of every path in the collection.
    pub fn look(&mut self, paths: impl FnOnce() -> Vec<PathBuf>) -> Option<HashSet<PathBuf>> {
        let answer = self.answers.try_iter().last().map(|(gone, took)| {
            self.waiting = false;
            self.last = Some((Instant::now(), took));
            gone
        });
        if !self.waiting && due(self.last, self.doubted) {
            self.doubted = false;
            self.waiting = self.ask.send(paths()).is_ok();
        }
        answer
    }
}

fn due(last: Option<(Instant, Duration)>, doubted: bool) -> bool {
    last.is_none_or(|(at, took)| {
        let wait = if doubted { DOUBTED } else { EVERY };
        at.elapsed() >= wait.max(took * REST)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_hands_back_the_files_that_are_not_there_and_no_others() {
        let here = std::env::temp_dir().join(format!("booth-gone-{}.flac", std::process::id()));
        std::fs::write(&here, b"x").unwrap();
        let gone = PathBuf::from("/nowhere/at/all.flac");
        let mut watch = Watch::start();
        let until = Instant::now() + Duration::from_secs(5);
        let found = loop {
            if let Some(found) = watch.look(|| vec![here.clone(), gone.clone()]) {
                break found;
            }
            assert!(Instant::now() < until, "no answer");
            std::thread::sleep(Duration::from_millis(2));
        };
        std::fs::remove_file(&here).unwrap();
        assert_eq!(found, HashSet::from([gone]));
        // Straight after an answer is too soon for another look, doubted or not.
        watch.doubt();
        assert_eq!(watch.look(|| panic!("looked again at once")), None);
    }

    #[test]
    fn a_doubted_answer_is_checked_sooner_and_a_slow_disk_is_left_alone_longer() {
        let ago = |secs| Instant::now().checked_sub(Duration::from_secs(secs)).unwrap();
        let quick = Duration::from_millis(50);
        assert!(due(None, false));
        assert!(!due(Some((ago(10), quick)), false));
        assert!(due(Some((ago(10), quick)), true));
        assert!(due(Some((ago(31), quick)), false));
        assert!(!due(Some((ago(31), Duration::from_secs(6))), true));
    }
}
