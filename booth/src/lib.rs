//! Booth: a DJ library that prepares tracks and writes the drives a
//! Pioneer/AlphaTheta player reads.
//!
//! The window is one view — a query bar, a browser, the prep editor under it,
//! and a dock that always shows how far the drive has drifted from the
//! playlist. Every byte it writes goes through the same library the
//! command-line tool uses, and is read back off the drive by a parser that
//! shares no code with the writer before the run is called done.
//!
//! This is a library so that the parts that are not the window — the
//! collection, the query language, the sync plan — can be tested as what they
//! are, rather than through a window that would have to be opened to reach
//! them. The binary is [`app::App`] and a `main` that shows it.

pub mod app;
pub mod backup;
// Lives in booth-cli: its own comment refuses a second copy of a
// civil-calendar conversion, and the database writer there needs the same
// arithmetic for a history row's export date.
pub use booth_cli::clock;
pub mod config;
pub mod filetags;
pub mod fuzzy;
pub mod gone;
pub mod grid;
pub mod guess;
pub mod history;
pub mod identify;
pub mod job;
pub mod level;
pub mod library;
pub mod links;
pub mod log;
pub mod measure;
pub mod missing;
pub mod player;
pub mod probe;
pub mod query;
pub mod recorder;
pub mod returned;
pub mod review;
pub mod rows;
pub mod said;
pub mod saving;
pub mod storage;
pub mod swap;
pub mod sync;
pub mod telemetry;
pub mod theme;
pub mod verify;
pub mod versions;
pub mod watch;
pub mod wave;
pub mod window;
