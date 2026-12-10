//! Looking for player drives from a thread of its own.
//!
//! Every four seconds the window asked the operating system for its volumes,
//! looked in each for a `PIONEER` folder, read the stamps on its history
//! files, and — with keeping drives switched on — walked every file under
//! `PIONEER` for its size and date. All of it on the thread that paints. A
//! stick prepared for a few thousand tracks holds tens of thousands of files
//! under `USBANLZ`, and a volume that has gone to sleep answers its first
//! question when its disk has spun up, so the window stopped for as long as
//! that took, every four seconds, for as long as anything was plugged in.
//!
//! This thread does the asking and hands back what it found. What to do with
//! it — read a history, keep a copy — is still decided by the window, which
//! is the only thing that knows whether a job is running or a drive has been
//! seen before.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How often to look.
pub const EVERY: Duration = Duration::from_secs(4);

/// One player drive, as it was when looked at.
#[derive(Clone, Debug)]
pub struct Found {
    /// Where it is mounted.
    pub root: PathBuf,
    /// What its history files say about when they were last written: see
    /// [`crate::history::stamp`].
    pub stamp: Option<String>,
    /// Every file under its `PIONEER` folder, with size and date: see
    /// [`crate::backup::listing`]. Only read when asked for, since it is the
    /// expensive part.
    pub listing: Option<Vec<String>>,
}

type Wake = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;

pub struct Watch {
    found: mpsc::Receiver<Vec<Found>>,
    /// Whether the next look should walk each drive for its listing.
    listing: Arc<AtomicBool>,
    wake: Wake,
    /// Dropped to stop the thread. Never sent on.
    _stop: mpsc::Sender<()>,
}

impl Watch {
    /// Start looking. The first look is straight away.
    pub fn start() -> Self {
        let (send, found) = mpsc::channel();
        let (stop, stopped) = mpsc::channel::<()>();
        let listing = Arc::new(AtomicBool::new(false));
        let wake: Wake = Arc::default();
        let (wanted, waking) = (listing.clone(), wake.clone());
        let started =
            std::thread::Builder::new().name("looking for drives".into()).spawn(move || loop {
                let drives = look(wanted.load(Ordering::Relaxed));
                if send.send(drives).is_err() {
                    return;
                }
                if let Some(wake) = waking.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                    wake();
                }
                // Waiting on the channel rather than sleeping, so the window
                // closing stops this at once instead of up to four seconds on.
                match stopped.recv_timeout(EVERY) {
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    _ => return,
                }
            });
        if let Err(e) = started {
            crate::error!("could not start looking for drives: {e}");
        }
        Self { found, listing, wake, _stop: stop }
    }

    /// Have `wake` called whenever a look has something to hand back.
    pub fn wake_with(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        *self.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
    }

    /// Say whether the next look should walk each drive for its listing.
    pub fn want_listings(&self, wanted: bool) {
        self.listing.store(wanted, Ordering::Relaxed);
    }

    /// The newest look since this was last asked, if there has been one.
    pub fn newest(&self) -> Option<Vec<Found>> {
        self.found.try_iter().last()
    }
}

/// One look at every volume.
fn look(listings: bool) -> Vec<Found> {
    crate::backup::volumes()
        .into_iter()
        .filter(|root| crate::backup::is_a_player_drive(root))
        .map(|root| Found {
            stamp: crate::history::stamp(&root),
            listing: listings.then(|| crate::backup::listing(&root)),
            root,
        })
        .collect()
}
