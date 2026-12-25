//! Writing the collection to disk from a thread of its own.
//!
//! `library.json` for a real collection is tens of megabytes of JSON, and
//! turning 8,700 tracks into it took about a tenth of a second — on the thread
//! that paints, every time anything was saved. During an analysis that was
//! every track, so the window stuttered once a file for as long as the run
//! went on.
//!
//! What the window does now is copy the collection, which is a few
//! milliseconds, and hand the copy here. One thread does every write, in the
//! order they were asked for, so two saves can never race each other onto the
//! file; and a save asked for while another is being written replaces any
//! still waiting rather than queueing behind it, because only the newest copy
//! is worth having on disk.
//!
//! The write itself is [`Library::save`], unchanged: a temporary file beside
//! the real one, renamed over it, so a crash part-way leaves the last complete
//! collection rather than half of a new one.
//!
//! Each copy is compared with the one before it on the way, to keep what a
//! grid, a set of cues or the phrases were before it changed: see [`crate::versions`].

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};

use crate::library::Library;
use crate::versions::Seen;

/// How far the writer has got, for [`Saver::flush`] to wait on.
#[derive(Default)]
struct Progress {
    /// The number of the last copy handed over.
    asked: u64,
    /// The number of the last copy written, or given up on.
    done: u64,
}

/// Called when a write finishes, so the window comes round to send the next.
type Wake = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;

pub struct Saver {
    path: PathBuf,
    wake: Wake,
    send: Option<mpsc::Sender<(u64, Box<Library>)>>,
    failures: mpsc::Receiver<String>,
    progress: Arc<(Mutex<Progress>, Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Saver {
    /// A writer for the collection at `path`, which is as `seen` until the
    /// first copy is handed over.
    ///
    /// A failure is held for [`Saver::failures`] rather than shown from here:
    /// the window asks every frame, and a failed save is rare enough that
    /// waiting for the next frame to say so costs nothing.
    pub fn new(path: PathBuf, mut seen: Seen) -> Self {
        let (send, receive) = mpsc::channel::<(u64, Box<Library>)>();
        let (fail, failures) = mpsc::channel();
        let progress: Arc<(Mutex<Progress>, Condvar)> = Arc::default();
        let shared = progress.clone();
        let kept = path.clone();
        let wake: Wake = Arc::default();
        let waking = wake.clone();
        let thread = std::thread::Builder::new()
            .name("saving the collection".into())
            .spawn(move || {
                while let Ok(mut newest) = receive.recv() {
                    // Anything that arrived while the last one was being
                    // written is older than whatever arrived after it.
                    while let Ok(newer) = receive.try_recv() {
                        newest = newer;
                    }
                    let (number, library) = newest;
                    // First, so that what is about to be written over is
                    // already kept if the program goes between the two.
                    let folder = crate::versions::folder(&path);
                    if let Some((count, why)) = seen.keep_changes(&library, &folder) {
                        let _ = fail.send(format!(
                            "could not keep the earlier grid, cues and phrases of {}: {why}",
                            crate::library::plural(count, "track")
                        ));
                    }
                    let started = std::time::Instant::now();
                    match library.save(&path) {
                        Ok(()) => crate::debug!(
                            "saved {} in {} ms",
                            crate::library::plural(library.tracks.len(), "track"),
                            started.elapsed().as_millis()
                        ),
                        Err(e) => {
                            let _ = fail.send(format!("could not save the collection: {e:#}"));
                        }
                    }
                    let (lock, written) = &*shared;
                    lock.lock().unwrap_or_else(|e| e.into_inner()).done = number;
                    written.notify_all();
                    // Dropped here, not on the window's thread: freeing a
                    // collection's worth of strings is a few milliseconds too.
                    drop(library);
                    if let Some(wake) = waking.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                        wake();
                    }
                }
            })
            .expect("a thread to save the collection on");
        Self { path: kept, wake, send: Some(send), failures, progress, thread: Some(thread) }
    }

    /// Where the collection is written.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Have `library` written, soon. Returns at once.
    pub fn save(&self, library: Library) {
        let (lock, _) = &*self.progress;
        let mut progress = lock.lock().unwrap_or_else(|e| e.into_inner());
        progress.asked += 1;
        let number = progress.asked;
        // Sent under the lock, so the numbers arrive in the order they were
        // handed out and the newest one is always the last.
        if let Some(send) = &self.send {
            if send.send((number, Box::new(library))).is_err() {
                // The thread is gone, which only a panic in it does. Written
                // here instead, slowly, rather than not at all.
                progress.done = number;
                drop(progress);
                crate::error!("the thread saving the collection has stopped");
            }
        }
    }

    /// Have `wake` called each time a write finishes.
    pub fn wake_with(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        *self.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
    }

    /// Whether a copy handed over is still being written.
    pub fn busy(&self) -> bool {
        let (lock, _) = &*self.progress;
        let progress = lock.lock().unwrap_or_else(|e| e.into_inner());
        progress.done < progress.asked
    }

    /// How many copies are done with, which moves each time the files change.
    pub fn written(&self) -> u64 {
        let (lock, _) = &*self.progress;
        lock.lock().unwrap_or_else(|e| e.into_inner()).done
    }

    /// Wait until everything handed over so far is on disk.
    pub fn flush(&self) {
        let (lock, written) = &*self.progress;
        let mut progress = lock.lock().unwrap_or_else(|e| e.into_inner());
        while progress.done < progress.asked {
            progress = written.wait(progress).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// What went wrong since this was last asked.
    pub fn failures(&self) -> Vec<String> {
        self.failures.try_iter().collect()
    }
}

impl Drop for Saver {
    /// Whatever was handed over is written before the program goes: the
    /// channel closing lets the thread finish the last copy and stop.
    fn drop(&mut self) {
        self.send = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("booth-saving-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("library.json")
    }

    fn with_tracks(count: u32) -> Library {
        let mut library = Library::new();
        for id in 1..=count {
            library.tracks.push(crate::library::Track::placeholder(id));
        }
        library
    }

    #[test]
    fn what_is_on_disk_after_a_flush_is_the_last_copy_handed_over() {
        let path = temp("last");
        let saver = Saver::new(path.clone(), Seen::default());
        for count in 1..=50 {
            saver.save(with_tracks(count));
        }
        saver.flush();
        assert_eq!(Library::load(&path).unwrap().tracks.len(), 50);
    }

    #[test]
    fn a_copy_handed_over_just_before_closing_is_still_written() {
        let path = temp("closing");
        {
            let saver = Saver::new(path.clone(), Seen::default());
            saver.save(with_tracks(3));
        }
        assert_eq!(Library::load(&path).unwrap().tracks.len(), 3);
    }

    #[test]
    fn a_write_that_fails_is_reported_rather_than_lost() {
        let dir = temp("failing");
        // A folder where the file should be cannot be renamed over.
        std::fs::create_dir_all(&dir).unwrap();
        let saver = Saver::new(dir, Seen::default());
        saver.save(with_tracks(1));
        saver.flush();
        let failures = saver.failures();
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(failures[0].starts_with("could not save the collection"));
    }
}
