//! Reading every tag in a file, without waiting for the answer.
//!
//! The inspector shows the selected file's whole tag block (see
//! `booth_cli::tag::every`), and it is read off the window's thread for the
//! same reason [`crate::probe`] asks its questions off it: on the laptop's own
//! disk a tag block is a millisecond, and on a drive that has gone to sleep it
//! is however long the drive takes to wake, which the window would otherwise
//! stand still for. A FLAC's block is also where its cover lives, which can be
//! megabytes.
//!
//! Answers are kept for [`FRESH`] and then asked for again while the panel is
//! still looking, so a file another program has just retagged shows what it
//! now says rather than what it said when it was first clicked on.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use booth_cli::tag::every::Entry;

/// How long a reading is taken without reading again.
pub const FRESH: Duration = Duration::from_secs(3);

/// What a file's tags read as, or why they could not be read.
pub type Reading = Result<Vec<Entry>, String>;

#[derive(Default)]
struct Shared {
    known: HashMap<PathBuf, (Reading, Instant)>,
    /// Asked about and not yet answered, so a path is not queued once a frame.
    asked: HashSet<PathBuf>,
}

type Wake = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;

pub struct Reader {
    /// Read on the asking thread instead: for the window's tests, which look
    /// at one frame and expect it to show the file they just wrote.
    inline: bool,
    shared: Arc<Mutex<Shared>>,
    ask: Option<mpsc::Sender<PathBuf>>,
    wake: Wake,
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

fn read(path: &Path) -> Reading {
    booth_cli::tag::every::read(path).map_err(|e| format!("{e:#}"))
}

impl Reader {
    pub fn new() -> Self {
        let shared: Arc<Mutex<Shared>> = Arc::default();
        let wake: Wake = Arc::default();
        let (ask, asked) = mpsc::channel::<PathBuf>();
        let (answers, waking) = (shared.clone(), wake.clone());
        let started = std::thread::Builder::new().name("reading tags".into()).spawn(move || {
            while let Ok(path) = asked.recv() {
                let reading = read(&path);
                {
                    let mut shared = answers.lock().unwrap_or_else(|e| e.into_inner());
                    shared.asked.remove(&path);
                    shared.known.insert(path, (reading, Instant::now()));
                }
                if let Some(wake) = waking.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                    wake();
                }
            }
        });
        let ask = match started {
            Ok(_) => Some(ask),
            Err(e) => {
                crate::error!("could not start reading tags: {e}");
                None
            }
        };
        Self { inline: false, shared, ask, wake }
    }

    pub fn inline() -> Self {
        Self { inline: true, shared: Arc::default(), ask: None, wake: Arc::default() }
    }

    pub fn wake_with(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        *self.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
    }

    /// The last reading of `path`, if there has been one, asking again if it
    /// is older than [`FRESH`]. Returns at once either way.
    pub fn tags(&self, path: &Path) -> Option<Reading> {
        if self.inline {
            return Some(read(path));
        }
        let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let known = shared.known.get(path).cloned();
        let stale = known.as_ref().is_none_or(|(_, at)| at.elapsed() > FRESH);
        if stale && !shared.asked.contains(path) {
            if let Some(ask) = &self.ask {
                if ask.send(path.to_path_buf()).is_ok() {
                    shared.asked.insert(path.to_path_buf());
                }
            }
        }
        // Only the one file the panel is showing is worth holding on to.
        if shared.known.len() > 64 {
            shared.known.retain(|_, (_, at)| at.elapsed() <= FRESH);
        }
        known.map(|(reading, _)| reading)
    }

    /// Forget what `path` read as, for after the window itself has written
    /// it: the next question waits for the new answer instead of showing the
    /// old one for up to [`FRESH`].
    pub fn forget(&self, path: &Path) {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).known.remove(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_question_about_a_file_returns_before_the_answer_does() {
        let reader = Reader::new();
        assert!(reader.tags(Path::new("/nowhere/at/all.flac")).is_none());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_answered_with_why() {
        let reader = Reader::new();
        let path = Path::new("/nowhere/at/all.flac");
        let until = Instant::now() + Duration::from_secs(5);
        let reading = loop {
            if let Some(reading) = reader.tags(path) {
                break reading;
            }
            assert!(Instant::now() < until, "no answer");
            std::thread::sleep(Duration::from_millis(2));
        };
        assert!(reading.is_err());
    }
}
