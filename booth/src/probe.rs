//! Asking whether a file is there, without waiting for the answer.
//!
//! The browser drew every row with a question for the disk — is this file in
//! the library folder, which resolves the path through every link on the way
//! — and the inspector asked twice more, every frame, whether the selected
//! file still exists. On the laptop's own disk each answer is microseconds. On
//! a drive that has gone to sleep, a network share, or a stick that has just
//! been pulled, the first answer is however long the operating system takes to
//! give up, and the window stood still for it.
//!
//! So the questions go to a thread, and the window draws with the last answer
//! it was given. A path never asked about before has no answer for a frame or
//! two; callers say what to assume meanwhile, and the answer that follows
//! wakes the window to be drawn with.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long an answer is taken without asking again. Files do go missing
/// while the window is open — a drive unplugged, a folder tidied — and this
/// is how soon the window notices.
pub const FRESH: Duration = Duration::from_secs(3);

/// What the disk said about one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fact {
    pub exists: bool,
    /// Whether it is inside the library folder, links resolved: see
    /// [`crate::config::Config::holds`].
    pub in_library: bool,
}

#[derive(Default)]
struct Shared {
    known: HashMap<PathBuf, (Fact, Instant)>,
    /// Asked about and not yet answered, so a path is not queued once a frame
    /// while the thread is busy with the disk that is slow to answer.
    asked: HashSet<PathBuf>,
    /// The library folder the answers were given against. A different one
    /// makes every `in_library` wrong, so they are all forgotten.
    library: PathBuf,
}

type Wake = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;

pub struct Probe {
    /// Answer on the asking thread instead: see [`Probe::inline`].
    inline: bool,
    shared: Arc<Mutex<Shared>>,
    ask: Option<mpsc::Sender<(PathBuf, crate::config::Config)>>,
    wake: Wake,
}

impl Default for Probe {
    fn default() -> Self {
        Self::new()
    }
}

impl Probe {
    pub fn new() -> Self {
        let shared: Arc<Mutex<Shared>> = Arc::default();
        let wake: Wake = Arc::default();
        let (ask, asked) = mpsc::channel::<(PathBuf, crate::config::Config)>();
        let (answers, waking) = (shared.clone(), wake.clone());
        let started =
            std::thread::Builder::new().name("looking at files".into()).spawn(move || {
                while let Ok((path, config)) = asked.recv() {
                    let fact = Fact { exists: path.exists(), in_library: config.holds(&path) };
                    {
                        let mut shared = answers.lock().unwrap_or_else(|e| e.into_inner());
                        shared.asked.remove(&path);
                        // An answer about the old library folder is not one.
                        if shared.library == config.library_path {
                            shared.known.insert(path, (fact, Instant::now()));
                        }
                    }
                    if let Some(wake) = waking.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                        wake();
                    }
                }
            });
        let ask = match started {
            Ok(_) => Some(ask),
            Err(e) => {
                crate::error!("could not start looking at files: {e}");
                None
            }
        };
        Self { inline: false, shared, ask, wake }
    }

    /// One that answers at once, on the thread that asks, for the window's
    /// tests: they look at a frame and expect it to know about the files they
    /// made, and an answer that arrives a frame later would make them depend
    /// on how quickly a thread is scheduled.
    pub fn inline() -> Self {
        Self { inline: true, shared: Arc::default(), ask: None, wake: Arc::default() }
    }

    /// Have `wake` called whenever an answer arrives.
    pub fn wake_with(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        *self.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
    }

    /// The last answer about `path`, if there has been one, asking again if
    /// it is older than [`FRESH`]. Returns at once either way.
    pub fn fact(&self, path: &Path, config: &crate::config::Config) -> Option<Fact> {
        let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        if shared.library != config.library_path {
            shared.library = config.library_path.clone();
            shared.known.clear();
        }
        if self.inline {
            return Some(Fact { exists: path.exists(), in_library: config.holds(path) });
        }
        let known = shared.known.get(path).copied();
        let stale = known.is_none_or(|(_, at)| at.elapsed() > FRESH);
        if stale && !shared.asked.contains(path) {
            if let Some(ask) = &self.ask {
                if ask.send((path.to_path_buf(), config.clone())).is_ok() {
                    shared.asked.insert(path.to_path_buf());
                }
            }
        }
        known.map(|(fact, _)| fact)
    }

    /// Forget what was said about `path`, so the next question waits for a
    /// new answer: for after the window itself has moved or written the file.
    pub fn forget(&self, path: &Path) {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).known.remove(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answered(probe: &Probe, path: &Path, config: &crate::config::Config) -> Fact {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(fact) = probe.fact(path, config) {
                return fact;
            }
            assert!(Instant::now() < until, "no answer about {}", path.display());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_file_in_the_library_folder_is_said_to_be_there_and_in_it() {
        let dir = std::env::temp_dir().join(format!("booth-probe-in-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("track.flac");
        std::fs::write(&file, b"x").unwrap();
        let config = crate::config::Config { library_path: dir, ..Default::default() };
        let probe = Probe::new();
        assert_eq!(answered(&probe, &file, &config), Fact { exists: true, in_library: true });
    }

    #[test]
    fn a_file_that_is_not_there_is_said_not_to_be() {
        let config = crate::config::Config {
            library_path: PathBuf::from("/nowhere/library"),
            ..Default::default()
        };
        let probe = Probe::new();
        let fact = answered(&probe, Path::new("/nowhere/else/track.flac"), &config);
        assert!(!fact.exists);
        assert!(!fact.in_library);
    }

    #[test]
    fn the_first_question_about_a_file_returns_before_the_answer_does() {
        // The point of the whole thing: nothing about asking waits on a disk.
        let probe = Probe::new();
        let config = crate::config::Config::default();
        assert_eq!(probe.fact(Path::new("/nowhere/at/all.flac"), &config), None);
    }
}
