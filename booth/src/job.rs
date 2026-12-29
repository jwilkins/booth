//! The work, and the thread it happens on.
//!
//! Nothing here draws, and nothing here holds the collection. A job is handed
//! everything it needs when it starts, and reports back as [`Update`]s that the
//! window folds into the library. That is what keeps a five-minute stem render
//! from freezing the browser, and what lets the browser stay usable while a
//! drive is being written.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

use booth_cli::analysis;
use booth_cli::audio::decode::decode_file;
use booth_cli::cli::{ExportArgs, InputArgs, StemsArgs};
use booth_cli::report::{Event, Reporter};
use booth_cli::stems::{Backend, Stem};

use crate::config::{self, Config};
use crate::library::{energy_from, CueMark, Phrase, StemKit, Track};
use crate::theme::CUE_COLORS;

/// What the window has asked for.
pub enum Job {
    /// Work that lasts until the test holding the other end lets it go, so a
    /// test can have a job running for as long as it needs one to be.
    #[cfg(test)]
    Hold { queue: Queue, until: std::sync::mpsc::Receiver<()>, claims: Claims, width: usize },
    /// Walk the paths and read what each file says about itself. Fast: no
    /// decoding beyond what the tags need.
    Import { paths: Vec<PathBuf>, recursive: bool },
    /// Listen to each track: grid, key, phrases, cues, loudness, waveform —
    /// and the genre, where there is a model to hear it with.
    ///
    /// `drums` is the drum stem of each track that has one, which the main
    /// drop and break are found with as well: see
    /// [`booth_cli::analysis::energy::shape_with_drums`].
    Analyze {
        tracks: Vec<(u32, PathBuf)>,
        drums: std::collections::HashMap<u32, PathBuf>,
        genre: crate::config::Genre,
        /// The genre each track's tempo octave was last put in, for an
        /// analysis that does not hear the genre again.
        octaves: std::collections::HashMap<u32, String>,
    },
    /// Hear each track's genre with the model at `model`, and nothing else.
    GuessGenre { tracks: Vec<(u32, PathBuf)>, model: PathBuf },
    /// Listen again, and keep only the tempo and the beats.
    ///
    /// The same measurement as [`Job::Analyze`] — one decode either way, and
    /// the decode is the slow part — reported through an update that carries
    /// nothing else. The point is what it cannot do: a DJ asking for the grid
    /// to be measured again has not asked for their cues, their phrase names
    /// or their hand-corrected key to be written over, and an update with no
    /// field for them cannot do it by accident.
    Regrid(Vec<(u32, PathBuf)>, std::collections::HashMap<u32, String>),
    /// Take a copy of tracks whose files are outside the library folder.
    Adopt { tracks: Vec<Adoptable>, config: Box<Config> },
    /// Write a track's artist, title and album back into the file's own tags.
    Retag(Vec<Retag>),
    /// Write the changes somebody made to one file's tags in the inspector,
    /// and nothing else: see `booth_cli::tag::every::write`.
    WriteTags { id: u32, path: PathBuf, changes: Vec<booth_cli::tag::every::Change> },
    /// Read what these files' tags say, for **Update tags** to lay beside the
    /// collection. `run` is which opening of the sheet asked.
    ReadTags { run: u64, tracks: Vec<(u32, PathBuf)> },
    /// Re-encode files a player will not open into ones it will.
    Convert(Vec<Convertible>),
    /// Bring tracks and their stems to a level, however the settings say to.
    Normalize { tracks: Vec<crate::level::Levelable>, how: crate::config::Normalize, target: f64 },
    /// Ask the disk whether each of these files is there, for a sheet that
    /// lists the ones that are not. A stat each: a few hundred milliseconds for
    /// ten thousand on a local disk, and however long a drive that has gone to
    /// sleep takes to answer, which is why it is not asked on the window's
    /// thread when the sheet opens.
    LookForFiles { paths: Vec<PathBuf>, wanted_by: Looking },
    /// Weigh missing tracks against the tracks the collection has the files
    /// of. Opens none of them: see [`crate::missing::in_collection`].
    MatchMissing { queue: Vec<crate::missing::Missing>, owned: Vec<crate::missing::Owned> },
    /// Look on this computer for the files of missing tracks.
    SearchMissing { queue: Vec<crate::missing::Missing>, roots: Vec<PathBuf> },
    /// Look in one folder and everything under it for the files of missing
    /// tracks, and, when `others` is set, for any music the collection does
    /// not have. `known` is every track's file and size, which is what tells
    /// new music from a copy of a track the collection has.
    FindMissingIn {
        queue: Vec<crate::missing::Missing>,
        folder: PathBuf,
        known: Vec<crate::missing::OnDisk>,
        others: bool,
    },
    /// Ask the iTunes Store for each of these, as (where it was, artist,
    /// title, length).
    StoreLookup { wanted: Vec<(String, String, String, f64)>, country: String },
    /// Read a rekordbox library and bring across the parts `bring` asks for.
    Rekordbox { path: PathBuf, key: String, bring: crate::library::Bring },
    /// Render stem kits.
    Separate {
        tracks: Vec<(u32, PathBuf)>,
        stems_in: crate::config::StemsLocation,
        backend: Backend,
        /// The program for the RoFormer, where Settings names one.
        program: Option<PathBuf>,
        quality: booth_cli::cli::StemQuality,
    },
    /// Measure one row's waveform, and nothing else.
    ///
    /// Deliberately not [`Job::Analyze`], which is where this used to go. That
    /// re-derives the grid, the key, the cues and the phrases from the audio
    /// and writes them over whatever the collection had — which is a silent
    /// loss of every cue somebody moved by hand, for a row that only wanted a
    /// picture. And for a stem it was the wrong audio: a companion carries its
    /// parent's path, so the acapella was handed the whole mix to draw.
    Draw(Vec<Drawable>),
    /// Read the words off tracks' vocal stems.
    Transcribe { tracks: Vec<Transcribable>, whisper: crate::config::Whisper },
    /// Ask a lyrics server for words, rather than listening for them: the
    /// servers in order, as `crate::config::Lyrics::servers` gives them.
    LookUpWords { tracks: Vec<Askable>, servers: Vec<String> },
    /// Decode one track into memory so it can be auditioned.
    Decode {
        id: u32,
        /// Summed when there is more than one, which is what an instrumental
        /// is: the separator writes parts, never a mix of some of them.
        sources: Vec<PathBuf>,
    },
    /// Measure how loud each stem is across a track, for colouring its
    /// waveform by what is playing rather than by frequency.
    StemEnvelopes { id: u32, kit: StemKit },
    /// Read the collection's files back and say where they and the collection
    /// have come apart. `deep` reads every byte; without it, a stat and a tag
    /// read per file.
    Verify {
        /// The records themselves, because the check is a comparison and the
        /// stored side of it is what is being compared.
        tracks: Vec<Track>,
        deep: bool,
        /// Walked for files no track points at. Empty to skip that half.
        library: PathBuf,
    },
    /// Work out the two hashes for tracks that have none.
    ///
    /// Import does this as it goes, so this is for the tracks that were already
    /// in the collection before it did — without it, a library built before
    /// hashing existed can never be checked for copies at all.
    Hash(Vec<(u32, PathBuf)>),
    /// Listen to files for how good they are, and nothing else. What each came
    /// to is sent as it is known, so one stopped half-way has done half.
    Listen(Vec<(u32, PathBuf)>),
    /// Look for a better file of a recording among these. See [`crate::swap`].
    FindSwaps(Vec<crate::swap::Copy>),
    /// Make each of these extra copies another name for the one kept, writing
    /// what is lost by it into `folder`. See [`crate::links`].
    Link { extras: Vec<crate::links::Extra>, folder: PathBuf },
    /// Put back the files that were at the first of each pair, out of what is
    /// in `folder` and the second, which is the copy that was kept.
    Unlink { pairs: Vec<(PathBuf, PathBuf)>, folder: PathBuf },
    /// Read both databases off a drive and say what each player sees on it.
    /// See `booth_cli::audit`.
    Audit { drive: PathBuf, key: Option<String> },
    /// Fingerprint tracks and ask AcoustID what they are.
    Identify { tracks: Vec<(u32, PathBuf)>, key: String },
    /// Write a drive, reading what the players recorded on it first: the
    /// write leaves both databases with no history in them. `None` for an
    /// image, which no player has had.
    Sync { args: Box<ExportArgs>, files: Vec<PathBuf>, history: Option<DriveHistory> },
    /// Read what the players recorded on a drive. A few milliseconds of
    /// reading two databases, so it runs alongside whatever else is going on
    /// rather than behind it: the history has to be in hand before anything
    /// writes the drive. See [`crate::history`].
    History(DriveHistory),
    /// Read what a drive holds for each track this collection put on it, to
    /// see what has changed since. See [`crate::returned`].
    DriveChanges(Box<crate::returned::Ask>),
    /// Copy what a drive holds somewhere it will outlive the drive.
    Keep {
        /// The drive, mounted.
        root: PathBuf,
        /// What it calls itself, which becomes the folder the copies go in.
        drive: String,
        /// The state it was found in, which is what the copy records having
        /// stored. Decided by whoever asked for the copy, so that what is
        /// stored is what was checked.
        state: String,
        into: PathBuf,
        /// The library's files, for the drive's audio to be linked to rather
        /// than copied.
        known: Vec<crate::backup::Known>,
        /// What to do about music the library does not have.
        foreign: crate::config::OnForeign,
        /// Where music copied in goes, when that is what was asked for.
        library: PathBuf,
    },
}

/// What a [`Job::DriveChanges`] is called. Named because the window says
/// nothing when one ends: what it found is said, and finding nothing is not
/// news every time a stick goes in.
pub const DRIVE_CHANGES: &str = "checking a drive for changes";

/// A drive to read the play history off.
#[derive(Clone, Debug)]
pub struct DriveHistory {
    /// The drive, mounted.
    pub root: PathBuf,
    /// What it calls itself, which names the folder its sessions go in.
    pub drive: String,
    /// The key its OneLibrary database is encrypted with. Without one, only
    /// `export.pdb`'s history is read.
    pub key: Option<String>,
}

/// Which queue a job waits in, and so which workers may run it.
///
/// Four, so that what is in front of somebody never waits behind what they
/// set going, and so that a short answer never waits behind a long one.
///
/// It began as one worker, and nothing could be heard while stems rendered:
/// the decode for the deck sat behind a separation measured in minutes a
/// track. Then two — the deck's own, and everything else — and the same thing
/// happened one level down: a lyrics lookup that takes a second a track, or
/// the genre of the forty tracks just imported, sat behind an analysis of the
/// whole collection that takes all night. So the long work is split by how
/// long each piece takes rather than by what it is for, and the queues run
/// side by side, each with workers of its own:
///
/// - [`Queue::Quick`] has the most workers and the most say over the
///   processor. Its threads keep their normal priority; the long work and the
///   stems run at a lower one (see [`yield_to_quick_work`]), so that when both
///   want every core the quick work gets them.
/// - [`Queue::Long`] has a few, so that a drive being written does not hold
///   up an analysis, and an analysis does not hold up a drive being written.
/// - [`Queue::Stems`] has one, and nothing else runs in it. A separation is
///   the heaviest thing Booth does, minutes a track and a model's worth of
///   memory; two at once would be slower than one after the other, and
///   anything sharing its queue would wait minutes for a free worker.
///
/// Within a queue, jobs start in the order asked for, except that one which
/// would write a file another running job is reading (or the other way
/// round) waits for it, and those behind it go first. See [`Claims`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Queue {
    /// What the window is waiting on to play or show one track: its decode for
    /// the deck, its picture, its stems' loudness, its grid measured again.
    /// Seconds, one at a time, and nothing that writes outside the
    /// collection's caches. Not shown by the queue indicator.
    Foreground,
    /// Work that takes a second or so a track, or that is mostly waiting on a
    /// server: lyrics, tags, the genre, the iTunes Store, reading what files
    /// and drives say about themselves.
    Quick,
    /// Work that takes many seconds a track, or a long time in all: analysis,
    /// conversion, words heard off a stem, a sync, a drive copied.
    Long,
    /// Stem separation, alone.
    Stems,
}

impl Queue {
    /// The queues the indicator reports, quick first: the order free workers
    /// are handed jobs in, so the quick work always gets its pick.
    pub const BACKGROUND: [Queue; 3] = [Queue::Quick, Queue::Long, Queue::Stems];

    /// How many of its jobs may run at once.
    ///
    /// Picked by reasoning, not measured; these are the defaults, and the
    /// quick and long counts can be changed in the Performance window from
    /// what was measured (see [`crate::telemetry`]). Quick work is mostly decoding a
    /// little and asking a server, so it is the server's rate rather than the
    /// processor that holds it back, and three at once costs little. Long
    /// work is the processor's, and every long job already spreads its tracks
    /// across the cores (see [`crate::telemetry::Workers::share`]); two lets a
    /// second one start rather than wait hours.
    ///
    /// An analysis of a few tracks may start past the count while there are
    /// cores nothing long is using: see [`Job::fits`].
    pub fn workers(self) -> usize {
        match self {
            Queue::Foreground | Queue::Stems => 1,
            Queue::Quick => 3,
            Queue::Long => 2,
        }
    }

    /// How many threads each of its jobs spreads its tracks over.
    ///
    /// A job's tracks are worked through in parallel, and every job used to
    /// share one pool of threads for the whole program. That made a second
    /// worker pointless: a pool works through what it already has in hand
    /// before anything that arrives later, so a genre lookup started during
    /// an analysis of the collection waited for the analysis to run out. Each
    /// job now has a pool of its own. This is the most each may have when
    /// every worker is busy; what the window hands a job depends on what else
    /// is running, and is [`crate::telemetry::Workers::share`].
    pub fn threads(self) -> usize {
        crate::telemetry::Workers::default().threads(self)
    }

    /// Whether its threads give way to quick work.
    fn yields(self) -> bool {
        matches!(self, Queue::Long | Queue::Stems)
    }
}

/// Tell the operating system that the calling thread's work can wait.
///
/// On macOS the thread is marked as utility work, which is what the system
/// calls work nobody is waiting on; it keeps running, but quick work and the
/// window go first when every core is busy. On Linux its nice value goes up,
/// which is per-thread there. Elsewhere, nothing: the queues still keep quick
/// work from waiting behind long work for a worker, they just cannot keep it
/// from waiting for a core.
pub fn yield_to_quick_work() {
    #[cfg(target_os = "macos")]
    // SAFETY: changes the calling thread's own scheduling class and nothing
    // else.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
    #[cfg(target_os = "linux")]
    // SAFETY: on Linux the nice value is per-thread and `who` of 0 is the
    // calling thread; nothing else is touched.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
}

/// The files a job reads and writes, so that two jobs that would trip over
/// each other do not run at once.
///
/// With one worker this was never a question: a retag waited for the analysis
/// before it, and a sync never copied a file halfway through being rewritten.
/// With several, a job that writes a file — tags written back, loudness
/// written in, a drive written, stems rendered — waits while another job is
/// reading or writing that file, and so does one that would read a file being
/// written. Two jobs that only read never wait for each other, which is most
/// of them.
///
/// `*_under` are folders, for what a job reads or writes all of: a drive, the
/// folder a copy goes into. Everything else is one file each.
#[derive(Clone, Default, Debug)]
pub struct Claims {
    pub reads: std::collections::HashSet<PathBuf>,
    pub writes: std::collections::HashSet<PathBuf>,
    pub reads_under: Vec<PathBuf>,
    pub writes_under: Vec<PathBuf>,
}

impl Claims {
    fn writes_anything(&self) -> bool {
        !self.writes.is_empty() || !self.writes_under.is_empty()
    }

    /// Whether these and `other` cannot both be held at once.
    pub fn clash(&self, other: &Claims) -> bool {
        // Most jobs only read, and two readers never clash: settled before
        // anything is compared, so a queue of analyses costs nothing to sort.
        if !self.writes_anything() && !other.writes_anything() {
            return false;
        }
        self.writes_into(other) || other.writes_into(self)
    }

    /// Whether anything this writes is something `other` reads or writes.
    fn writes_into(&self, other: &Claims) -> bool {
        let folders = || other.reads_under.iter().chain(&other.writes_under);
        let touched = |path: &Path| {
            other.reads.contains(path)
                || other.writes.contains(path)
                || folders().any(|dir| path.starts_with(dir))
        };
        if self.writes.iter().any(|path| touched(path)) {
            return true;
        }
        self.writes_under.iter().any(|dir| {
            other.reads.iter().chain(&other.writes).any(|path| path.starts_with(dir))
                || folders().any(|d| d.starts_with(dir) || dir.starts_with(d))
        })
    }
}

impl Job {
    /// Which queue it waits in. See [`Queue`].
    ///
    /// A picture is foreground when it is one row's, which is the row
    /// somebody just clicked; a batch of them is what an analysis queues for
    /// a kit's stems, and is work like any other. A check of the collection is
    /// quick when it is a stat and a tag read a file, and long when it reads
    /// every byte.
    pub fn queue(&self) -> Queue {
        match self {
            #[cfg(test)]
            Job::Hold { queue, .. } => *queue,
            Job::Decode { .. } | Job::StemEnvelopes { .. } | Job::Regrid(..) | Job::History(..) => {
                Queue::Foreground
            }
            Job::Draw(rows) if rows.len() <= 1 => Queue::Foreground,
            Job::Separate { .. } => Queue::Stems,
            Job::LookUpWords { .. }
            | Job::GuessGenre { .. }
            | Job::StoreLookup { .. }
            | Job::Identify { .. }
            | Job::Retag(_)
            | Job::WriteTags { .. }
            | Job::ReadTags { .. }
            | Job::Import { .. }
            | Job::Rekordbox { .. }
            | Job::Audit { .. }
            | Job::DriveChanges(_)
            | Job::LookForFiles { .. }
            | Job::MatchMissing { .. }
            | Job::FindSwaps(_)
            | Job::Verify { deep: false, .. } => Queue::Quick,
            Job::Analyze { .. }
            | Job::Draw(_)
            | Job::Adopt { .. }
            | Job::Convert(_)
            | Job::Normalize { .. }
            | Job::Link { .. }
            | Job::Unlink { .. }
            | Job::SearchMissing { .. }
            | Job::FindMissingIn { .. }
            | Job::Verify { deep: true, .. }
            | Job::Hash(_)
            | Job::Listen(_)
            | Job::Transcribe { .. }
            | Job::Sync { .. }
            | Job::Keep { .. } => Queue::Long,
        }
    }

    /// What it reads and writes. See [`Claims`].
    ///
    /// Only what another job could be writing or reading at the same time: a
    /// folder walked for files nobody is writing, a server asked, a cache
    /// beside the collection, are not claimed. The foreground's work is not
    /// held to its claims, which it never was: it reads one track for a few
    /// seconds, and the deck does not wait for a drive to finish writing.
    pub fn claims(&self) -> Claims {
        fn read<'a>(claims: &mut Claims, paths: impl Iterator<Item = &'a PathBuf>) {
            claims.reads.extend(paths.cloned());
        }
        let mut claims = Claims::default();
        match self {
            #[cfg(test)]
            Job::Hold { claims: held, .. } => claims = held.clone(),
            Job::Analyze { tracks, drums, .. } => {
                read(&mut claims, tracks.iter().map(|(_, p)| p));
                read(&mut claims, drums.values());
            }
            Job::GuessGenre { tracks, .. }
            | Job::ReadTags { tracks, .. }
            | Job::Hash(tracks)
            | Job::Listen(tracks)
            | Job::Identify { tracks, .. }
            | Job::Regrid(tracks, _) => read(&mut claims, tracks.iter().map(|(_, p)| p)),
            Job::Adopt { tracks, .. } => read(&mut claims, tracks.iter().map(|t| &t.path)),
            Job::FindSwaps(copies) => read(&mut claims, copies.iter().map(|copy| &copy.path)),
            Job::Convert(tracks) => read(&mut claims, tracks.iter().map(|t| &t.path)),
            Job::Link { extras, .. } => {
                claims.writes.extend(extras.iter().map(|e| e.copy.1.clone()));
                claims.reads.extend(extras.iter().map(|e| e.kept.1.clone()));
            }
            Job::Unlink { pairs, .. } => {
                claims.writes.extend(pairs.iter().map(|(copy, _)| copy.clone()));
                claims.reads.extend(pairs.iter().map(|(_, kept)| kept.clone()));
            }
            // Written in place when it is ReplayGain tags or a copy an earlier
            // run made, and read whole to be measured either way.
            Job::Normalize { tracks, .. } => {
                claims.writes.extend(tracks.iter().flat_map(|t| t.files()).cloned())
            }
            Job::Retag(tracks) => claims.writes.extend(tracks.iter().map(|t| t.path.clone())),
            Job::WriteTags { path, .. } => {
                claims.writes.insert(path.clone());
            }
            Job::Draw(rows) => read(&mut claims, rows.iter().flat_map(|r| &r.sources)),
            Job::Transcribe { tracks, .. } => {
                read(&mut claims, tracks.iter().flat_map(|t| [&t.mix, &t.vocals]))
            }
            Job::Verify { tracks, .. } => read(&mut claims, tracks.iter().map(|t| &t.path)),
            Job::LookForFiles { paths, .. } => read(&mut claims, paths.iter()),
            Job::Import { paths, .. } => claims.reads_under.extend(paths.iter().cloned()),
            Job::Rekordbox { path, .. } => claims.reads_under.push(path.clone()),
            Job::Audit { drive, .. } => claims.reads_under.push(drive.clone()),
            // Every file a separation could write, named the way the separator
            // names them, in the one place it writes them. Worked out from the
            // names alone rather than by looking: this runs on the window's
            // thread, and the files mostly are not there yet.
            Job::Separate { tracks, stems_in, .. } => {
                for (_, source) in tracks {
                    claims.reads.insert(source.clone());
                    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
                    let dir = stems_in.for_source(source);
                    for part in [Stem::Vocals, Stem::Melody, Stem::Drums] {
                        for extension in ["wav", "flac", "mp3"] {
                            let name = format!("{stem}-{}.{extension}", part.name());
                            claims.writes.insert(dir.join(name));
                        }
                    }
                }
            }
            Job::Sync { args, files, .. } => {
                read(&mut claims, files.iter());
                claims.writes_under.extend(args.drive.iter().chain(&args.image).cloned());
            }
            Job::Keep { root, into, .. } => {
                claims.reads_under.push(root.clone());
                claims.writes_under.push(into.clone());
            }
            Job::History(of) => claims.reads_under.push(of.root.clone()),
            Job::DriveChanges(ask) => claims.reads_under.push(ask.drive.path.clone()),
            Job::Decode { .. }
            | Job::StemEnvelopes { .. }
            | Job::MatchMissing { .. }
            | Job::SearchMissing { .. }
            | Job::FindMissingIn { .. }
            | Job::StoreLookup { .. }
            | Job::LookUpWords { .. } => {}
        }
        claims
    }

    /// The most tracks it gets anything out of working through at once, and
    /// so the most threads worth giving it.
    ///
    /// A job that spreads its work some other way, or whose spread is not
    /// known from here, says `usize::MAX`: as many as it is given.
    pub fn width(&self) -> usize {
        let tracks = match self {
            #[cfg(test)]
            Job::Hold { width, .. } => *width,
            Job::Analyze { tracks, .. }
            | Job::GuessGenre { tracks, .. }
            | Job::ReadTags { tracks, .. }
            | Job::Hash(tracks) => tracks.len(),
            Job::Draw(rows) => rows.len(),
            Job::Listen(tracks) => tracks.len(),
            Job::Identify { tracks, .. } => tracks.len().min(LOOKUPS_AT_ONCE),
            Job::LookUpWords { tracks, .. } => tracks.len().min(LOOKUPS_AT_ONCE),
            Job::Retag(tracks) => tracks.len().min(TAGGED_AT_ONCE),
            // One file after another, for the reasons each gives.
            Job::Adopt { .. } | Job::Convert(_) | Job::Normalize { .. } => 1,
            _ => usize::MAX,
        };
        tracks.max(1)
    }

    /// Whether it may start beside a full set of long workers, on `spare`
    /// cores that none of them is using.
    ///
    /// Analyses only, and only one small enough to fit whole. Analyse pressed
    /// on one track after another is a job each, and with two workers that was
    /// two tracks at a time on two cores, however many there were.
    pub fn fits(&self, spare: usize) -> bool {
        let may = match self {
            #[cfg(test)]
            Job::Hold { .. } => true,
            Job::Analyze { .. } => true,
            _ => false,
        };
        may && self.width() <= spare
    }

    /// What the queue indicator calls it.
    pub fn name(&self) -> &'static str {
        match self {
            #[cfg(test)]
            Job::Hold { .. } => "holding",
            Job::Import { .. } => "reading",
            Job::Adopt { .. } => "copying",
            Job::Convert(_) => "converting",
            Job::Rekordbox { .. } => "reading rekordbox",
            Job::SearchMissing { .. } | Job::FindMissingIn { .. } => "looking for missing files",
            Job::StoreLookup { .. } => "asking the iTunes Store",
            Job::Retag(_) => "tagging",
            Job::WriteTags { .. } => "writing tags",
            Job::ReadTags { .. } => "reading tags",
            Job::Decode { .. } => "loading",
            Job::StemEnvelopes { .. } => "measuring stems",
            Job::Identify { .. } => "identifying",
            Job::Hash(_) => HASHING,
            Job::MatchMissing { .. } => MATCHING,
            Job::Listen(_) => LISTENING,
            Job::FindSwaps(_) => FINDING_SWAPS,
            Job::Link { .. } => LINKING,
            Job::Unlink { .. } => UNLINKING,
            Job::Audit { .. } => "checking what each player sees",
            Job::Verify { .. } => "checking the collection",
            Job::Analyze { .. } => "analysing",
            Job::GuessGenre { .. } => "hearing the genre",
            Job::Normalize { .. } => "normalizing volume",
            Job::Regrid(..) => "measuring the grid",
            Job::Separate { .. } => "stems",
            Job::Transcribe { .. } => "reading the words",
            Job::LookUpWords { .. } => "looking up the words",
            Job::Draw { .. } => "drawing",
            Job::Sync { .. } => "writing",
            Job::History(..) => "reading what was played",
            Job::DriveChanges(_) => DRIVE_CHANGES,
            Job::LookForFiles { .. } => "looking for files",
            Job::Keep { .. } => "copying a drive",
        }
    }
}

/// Each companion row a kit yields, with the file it is drawn from.
///
/// Empty for a kit that is not complete: a companion row only exists when all
/// three parts do, so there is nothing to draw a picture for.
fn parts_of(kit: &StemKit) -> Vec<(crate::library::Role, Vec<PathBuf>)> {
    if !kit.is_complete() {
        return Vec::new();
    }
    crate::library::Role::PARTS
        .into_iter()
        .filter_map(|role| {
            let path = match role {
                crate::library::Role::Vocals => kit.vocals.as_ref(),
                crate::library::Role::Drums => kit.drums.as_ref(),
                crate::library::Role::Melody => kit.melody.as_ref(),
                crate::library::Role::Track => None,
            }?;
            Some((role, vec![path.clone()]))
        })
        .collect()
}

/// One row to draw, and the audio to draw it from.
pub struct Drawable {
    pub id: u32,
    /// Summed when there is more than one, which is what an instrumental is. A
    /// companion's own files, so the picture is of what will play.
    pub sources: Vec<PathBuf>,
}

/// A track to read the words off: the record, and the vocal stem that says
/// where on it the singing is.
///
/// Both, because they answer different questions. A recogniser handed a club
/// record whole transcribes the kick drum, which is why this waits on a
/// separation; handed the separated voice it hears the separator's scars as
/// syllables, which is why it is not given that either. The stem's loudness
/// says where the singing is, and those stretches of the record are what it
/// reads — see `booth_cli::transcribe::cut`.
#[derive(Clone, Debug, PartialEq)]
pub struct Transcribable {
    pub id: u32,
    /// The record itself.
    pub mix: PathBuf,
    /// Its vocal stem.
    pub vocals: PathBuf,
}

/// What a lyrics server needs to be asked about one track, and what is
/// already known that can judge the answer.
pub struct Askable {
    pub id: u32,
    pub artist: String,
    pub title: String,
    pub duration_secs: f64,
    /// How sure the fingerprint that named it was, where one did. The server
    /// is asked under those names, so this is most of what decides whether
    /// what comes back is this record's words.
    pub identified_surely: Option<f64>,
    /// What has already been heard off the stem, which may be nothing. A
    /// remix keeps the hook, so even a few lines are evidence.
    pub heard: Vec<crate::library::Lyric>,
    /// What the lookup is part of, which is what happens once it is answered.
    pub then: Then,
}

/// What a lyrics lookup is part of.
///
/// Carried with the request rather than looked up when the answer arrives,
/// because the window cannot tell the three apart afterwards, and each owes
/// something different once the server has answered — hit or miss.
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    /// Asked for on its own. Words that come back are taken and the cues are
    /// left as they are; a miss is counted and nothing more.
    Nothing,
    /// Inside Precise Cues from Words on a track whose stem is still to be
    /// rendered: the separation carries what follows, and cues it.
    Render,
    /// Quick Cues from Lyrics File: the track is cued once the answer is in,
    /// from the server's words where they are taken and from whatever words it
    /// already has where they are not. See docs/cue-rules.md 1.1.
    Cue,
    /// Precise Cues from Words: this stem goes to the recogniser whatever the
    /// server says, because the words' times are what Precise is for. See
    /// docs/cue-rules.md 1.2.
    Read(Transcribable),
}

/// A track whose file should be copied into the library.
pub struct Adoptable {
    pub id: u32,
    pub path: PathBuf,
    /// The artist folder it goes under.
    pub artist: String,
}

/// One track's tags, as the collection now has them.
/// A file to re-encode into something the hardware opens.
pub struct Convertible {
    pub id: u32,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Retag {
    pub id: u32,
    pub path: PathBuf,
    pub artist: String,
    pub title: String,
    pub album: String,
    pub date: Option<String>,
    /// The genre, where there is one to write: the style the model heard, as
    /// the player's genre field shows it.
    pub genre: Option<String>,
    /// What to do about a field the file already has a value for.
    pub on_existing: booth_cli::tag::OnExisting,
}

impl Retag {
    /// Whether this carries a genre and nothing else — the write an analysis
    /// queues, as opposed to the names a lookup or an edit queues.
    pub fn is_genre_only(&self) -> bool {
        self.genre.is_some()
            && self.artist.trim().is_empty()
            && self.title.trim().is_empty()
            && self.album.trim().is_empty()
            && self.date.is_none()
    }
}

/// Write one file's changed tags, and say which of the fields the collection
/// keeps came out different, so the record can follow the file it now
/// describes. Measured by reading the fields before and after, rather than by
/// knowing which key is which field in which format: that mapping already
/// lives in `booth_cli::tag::read_metadata`, and a second copy would drift.
fn write_file_tags(
    path: &Path,
    changes: &[booth_cli::tag::every::Change],
) -> anyhow::Result<Vec<(booth_cli::tag::Field, Option<String>)>> {
    use booth_cli::tag::{read_metadata, Field};
    let before = read_metadata(path)?;
    booth_cli::tag::every::write(path, changes)?;
    let after = read_metadata(path)?;
    Ok([Field::Title, Field::Artist, Field::Album, Field::Date, Field::Genre]
        .into_iter()
        .filter(|field| before.get(*field) != after.get(*field))
        .map(|field| (field, after.get(field)))
        .collect())
}

/// Which sheet asked which files are missing.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Looking {
    /// Missing tracks.
    Missing,
    /// Streamed tracks: the same sheet, on its other list.
    Streamed,
    /// Find missing files.
    Find,
}

/// A job stopped partway through a track, which is neither an answer about the
/// track nor a failure of it.
#[derive(Debug)]
struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stopped")
    }
}

impl std::error::Error for Stopped {}

/// How many tracks a lookup has in hand at once.
///
/// The requests are still spaced out to what each service asks for, however
/// many are waiting to make one: see `booth_cli::tag::http`. What goes on side
/// by side is everything else, which is the decoding, the fingerprint, and
/// waiting for an answer to come back. Four, because MusicBrainz takes one
/// request a second and that is what a long batch comes down to: picked by
/// reasoning, as enough hands that one is always ready when the second is up.
const LOOKUPS_AT_ONCE: usize = 4;

/// How many files are tagged at once. A file whose tags have no room to grow
/// is written out again whole, so this is the disk's limit rather than the
/// processor's. Picked by reasoning, not measured on a slow drive.
const TAGGED_AT_ONCE: usize = 4;

/// Something the worker found out.
pub enum Update {
    /// The job has finished with these files, with more of its others still
    /// to go: they are no longer its to hold (see [`Claims`]).
    LetGo(Vec<PathBuf>),
    /// The inspector's changes to one file's tags were written, with the
    /// collection's own fields that now read differently; or why not.
    TagsWritten {
        id: u32,
        path: PathBuf,
        result: Result<Vec<(booth_cli::tag::Field, Option<String>)>, String>,
    },
    /// One file of a [`Job::ReadTags`], or nothing when it would not be read.
    TagsRead {
        run: u64,
        id: u32,
        path: PathBuf,
        said: Option<Box<crate::said::Said>>,
    },
    /// What a file says now that Booth has written its tags.
    Reread {
        id: u32,
        said: Box<crate::said::Said>,
    },
    /// The files of a [`Job::LookForFiles`] that are not there.
    Absent {
        wanted_by: Looking,
        paths: std::collections::HashSet<PathBuf>,
    },
    /// A rekordbox library, read and ready to be merged in.
    Rekordbox(Box<Imported>),
    /// Tracks the collection has that could be missing ones, each as (where
    /// the missing one was, the file).
    Matched(Vec<(String, crate::missing::Candidate)>),
    /// Files on this computer that could be missing tracks, and how many
    /// audio files were looked at.
    MissingFound {
        candidates: Vec<crate::missing::Candidate>,
        looked_at: usize,
    },
    /// What a search of one folder found: files for missing tracks, and the
    /// other music there when that was asked for.
    FoundIn {
        folder: PathBuf,
        /// Each as (where the track was, the file that may be it).
        finds: Vec<(String, crate::missing::Candidate)>,
        others: Vec<PathBuf>,
        looked_at: usize,
    },
    /// What the iTunes Store said about one missing track, by where it was.
    Offer {
        was: String,
        offer: Option<booth_cli::tag::stores::Offer>,
    },
    /// A file was re-encoded, and the collection should follow it.
    Converted {
        id: u32,
        to: PathBuf,
        /// The new file's rate, which is not the old one's when the old one
        /// was above what a player takes.
        rate: u32,
    },
    /// How good a track's file is. The path, because the track may have been
    /// given another since.
    Heard {
        id: u32,
        path: PathBuf,
        heard: Box<crate::swap::Heard>,
    },
    /// Every swap worth offering. See [`crate::swap`].
    Swaps(Vec<crate::swap::Offer>),
    /// What became of each extra copy: the room it gave back, or why it was
    /// left as it was.
    Linked(Vec<(crate::links::Extra, Result<u64, String>)>),
    /// What became of each copy that was to be put back.
    Unlinked(Vec<((PathBuf, PathBuf), Result<(), String>)>),
    /// A file the import walked to, and the record read out of it.
    Imported(Box<Track>),
    /// One track, listened to.
    Analyzed(Box<Analyzed>),
    /// One track's genre, heard on its own: the style the model is surest of
    /// and how surely, or `None` where it heard nothing, and what the file's
    /// own genre tag says.
    GenreGuessed {
        id: u32,
        heard: Option<(String, f32)>,
        tagged: String,
    },
    /// A track's tempo and beats, measured again and nothing else.
    Regridded {
        id: u32,
        bpm: f64,
        grid_confidence: f32,
        has_grid: bool,
        beats: usize,
        /// Empty unless the grid genuinely bends, the same way an analysis
        /// reports it.
        beat_ms: Vec<u32>,
    },
    /// A track was brought to the level, and its stems with it.
    Levelled {
        id: u32,
        outcome: crate::level::Outcome,
    },
    /// A track was decoded and is ready to play.
    Decoded {
        id: u32,
        sound: Arc<crate::player::Sound>,
    },
    /// One track, read back and compared with what the collection says.
    Verified(Box<crate::verify::Report>),
    /// What the drive's database says after a write: each row and the file it
    /// was made from.
    Wrote(Vec<(PathBuf, booth_cli::export::pdb::Track)>),
    /// Playable files in the library folder that no track points at.
    Orphans(Vec<PathBuf>),
    /// A drive was copied.
    Kept(Box<crate::backup::Backup>),
    /// What a player recorded having played, off a drive that is still mounted.
    Played {
        drive: String,
        root: PathBuf,
        sessions: Vec<crate::history::Session>,
    },
    /// What a drive holds for the tracks on it.
    DriveLooked(Box<crate::returned::Looked>),
    /// What each player sees on a drive, as lines of text, and whether every
    /// player sees the same drive with nothing on it failing.
    Audited {
        drive: PathBuf,
        lines: Vec<String>,
        clean: bool,
    },
    /// The two hashes for one track that had none.
    Hashed {
        id: u32,
        path: PathBuf,
        file: String,
        audio: String,
    },
    /// What a fingerprint said a track is. Empty when nothing matched, which
    /// is itself worth recording so it is not asked again.
    Identified {
        id: u32,
        best: Option<crate::identify::Match>,
    },
    /// Per-stem loudness for one track's waveform.
    Envelopes {
        id: u32,
        envelopes: crate::wave::StemEnvelopes,
    },
    /// A file was copied into the library, and the track now lives there.
    Adopted {
        id: u32,
        to: PathBuf,
    },
    /// A stem kit finished rendering.
    Separated {
        id: u32,
        kit: StemKit,
        /// How long the separation itself took, drawing aside. What the
        /// warning before the next batch of them estimates from.
        took_secs: f32,
    },
    /// A lyrics server was asked about a track and answered.
    ///
    /// The verdict is what to do with the answer, not whether there was one:
    /// see `booth_cli::tag::lyrics::verdict`.
    WordsLookedUp {
        id: u32,
        found: Box<booth_cli::tag::lyrics::Found>,
        verdict: booth_cli::tag::lyrics::Verdict,
        /// Handed back as it was given: see [`Askable::then`].
        then: Then,
    },
    /// A vocal stem has been through the recogniser. Empty lines are a real
    /// answer: it means nothing was sung, or nothing could be made out.
    Transcribed {
        id: u32,
        lyrics: Vec<crate::library::Lyric>,
        /// How sure it was, and what language it decided it was listening to.
        /// `None` from a recogniser that did not say.
        confidence: Option<f32>,
        language: Option<String>,
        /// Where the stem is singing, measured on the way — see
        /// [`crate::library::Track::sounds`]. Empty where no stem was decoded.
        sounds: Vec<(u32, u32)>,
        /// Every word heard, each at its own time, for timing written lines
        /// by — see `booth_cli::transcribe::Transcript::words`. Not kept with
        /// the track: a word per entry is a collection several times the size
        /// for something used once, here, while it is in hand.
        words: Vec<booth_cli::transcribe::Word>,
    },
    /// One row's waveform, measured from its own audio.
    Drawn {
        id: u32,
        /// What it was drawn from, carried back so the cache can record what
        /// the picture is a picture of.
        sources: Vec<PathBuf>,
        /// The three-band picture, as [`Analyzed::bands`] carries it.
        bands: Vec<u8>,
    },
    Progress {
        done: usize,
        total: usize,
    },
    /// How far into the file in hand the running job has got.
    Step {
        percent: u8,
    },
    /// A line for the log, from a command that reports its own.
    Line(String),
    Failed {
        path: PathBuf,
        message: String,
    },
    /// The job ended. `Err` carries the message to show.
    Done(Result<(), String>),
}

/// Everything one pass of the analysers learned, ready to be folded into the
/// record the library already holds.
#[derive(Default)]
pub struct Analyzed {
    pub id: u32,
    /// The file it was listened to, which is what its picture is a picture of.
    pub path: PathBuf,
    pub bpm: f64,
    pub grid_confidence: f32,
    pub has_grid: bool,
    pub beats: usize,
    pub key: String,
    pub key_confidence: f32,
    pub energy: u8,
    /// The measurement the energy meter is a rank of, kept so the inspector can
    /// show it and so a miscalibrated meter is diagnosable rather than just
    /// wrong.
    pub intensity: f32,
    /// What kind of record it is, as the genre model heard it — `Goa Trance`,
    /// `Tech House` — or empty when there was no model to ask, or the track
    /// was too short for it to hear.
    pub genre: String,
    pub genre_confidence: f32,
    /// The genre that said which octave the tempo is in, from the model or
    /// else the file's tag, or empty: see
    /// [`crate::library::Track::tempo_octave`].
    pub tempo_octave: String,
    /// What the file's own genre tag says, trimmed, or empty. Read alongside so
    /// that whoever folds this in can tell a blank to fill from somebody's
    /// answer to ask about, without opening the file again.
    pub tagged_genre: String,
    /// Every beat, when the grid bends. Empty when a tempo says it all.
    pub beat_ms: Vec<u32>,
    pub phrases: Vec<Phrase>,
    pub cues: Vec<CueMark>,
    pub loudness_lufs: Option<f64>,
    pub peak_dbtp: Option<f64>,
    pub duration_secs: f64,
    pub sample_rate: u32,
    pub channels: u16,
    /// The three-band picture: columns of mid, high, low, exactly as the
    /// analysis file stores them. The waveform panel paints straight from this.
    ///
    /// The scrolling resolution rather than the preview one — 150 columns a
    /// second instead of 1,200 for the whole track. The panel takes peaks
    /// across whatever a pixel covers, so at a normal window it draws the same
    /// picture either way; the difference is that zooming in has something to
    /// find. About 135 kB for a five-minute track, against 30 MB for its stems.
    pub bands: Vec<u8>,
    /// How good the file is, since it was decoded anyway.
    pub heard: Option<Box<crate::swap::Heard>>,
}

/// Read what a file says about itself, without decoding it.
///
/// Everything here comes from the container: the tags, the size on disk, and —
/// for a WAV — the header field that says whether the samples are floats, which
/// is the single most common way a file that plays on a laptop refuses to load
/// in a booth.
///
/// `hashes` reads every byte, twice over. Import always wants that, since the
/// file is open anyway and the answer is what makes copies findable later; a
/// check that only wants the size and the tags should not pay for it.
pub fn read_record(id: u32, path: &Path, hashes: bool) -> Track {
    let mut track = Track::placeholder(id);
    track.path = path.to_path_buf();
    track.format = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    track.bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    track.float_samples = is_float_wav(path);
    // One 16-byte read, and only for the containers that can carry DRM. A
    // protected purchase plays in the shop that sold it and nowhere else, and
    // finding that out when it is added beats finding out in a booth.
    track.protected = matches!(track.format.as_str(), "m4a" | "m4b" | "m4p" | "mp4" | "aac")
        && booth_cli::audio::mp4::is_protected(path);

    // From the header, for the list to show until an analysis measures it.
    track.duration_secs = booth_cli::audio::decode::header_secs(path).unwrap_or_default();

    let metadata = booth_cli::tag::read_metadata(path).unwrap_or_default();
    if let Ok(stamp) = crate::said::Stamp::of(path) {
        let said = crate::said::Said::from_metadata(path, stamp, &metadata);
        track.file_said = Some(Box::new(said));
    }
    let tagged_title = metadata.title.filter(|t| !t.trim().is_empty());
    let tagged_artist = metadata.artist.filter(|a| !a.trim().is_empty());
    // Both, not either: a file with an artist and no title has not been tagged
    // in any way worth defending against a fingerprint.
    track.from_tags = tagged_title.is_some() && tagged_artist.is_some();

    track.artist = tagged_artist.unwrap_or_default();
    track.album = metadata.album.unwrap_or_default();
    track.remixer = metadata.remixer.unwrap_or_default();
    track.title = tagged_title
        .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    track.year = metadata.date.as_deref().and_then(|d| d.get(..4)?.parse().ok());
    // The file's genre tag, as its word on what kind of record it is. The
    // confidence stays at zero, which marks it as the tag's answer rather than
    // the model's: a heard genre fills a blank, and asks before replacing this.
    track.genre = metadata.genre.map(|genre| genre.trim().to_string()).unwrap_or_default();

    if !hashes {
        return track;
    }
    // Both hashes at import, because both are a read of the file and the file
    // is open anyway. A failure is not one: an unreadable file has bigger
    // problems, and an empty hash simply never matches another.
    match booth_cli::hash::file_sha256(path) {
        Ok(hash) => track.file_hash = hash,
        Err(e) => crate::debug!("no file hash for {}: {e:#}", path.display()),
    }
    match booth_cli::hash::audio_sha256(path) {
        Ok(hash) => track.audio_hash = hash,
        Err(e) => crate::debug!("no audio hash for {}: {e:#}", path.display()),
    }
    track
}

/// Fill in from the path what the file's own tags did not say.
///
/// Only ever a gap-filler, and deliberately not part of [`read_record`]: that
/// reports what the *file* says, and the collection check compares a fresh one
/// of those against what is stored. A name read off a folder is not something
/// the file said, and treating it as one would turn every track in a tidy
/// folder into a disagreement with itself.
///
/// A file filed as `Peverelist/Tessellations/02 - Roll With The Punches.flac`
/// has already said who made it and what it is called. Reporting "unknown
/// artist" for it because its tags are empty throws away the best evidence on
/// the disk.
///
/// `roots` are the folders the import was pointed at. Those are where somebody
/// keeps music rather than whose it is, so a file directly inside one is not
/// filed under anyone.
pub fn name_from_path(track: &mut Track, roots: &[PathBuf]) {
    if track.from_tags {
        return;
    }
    let from_path = crate::guess::from_path_under(&track.path, roots);
    crate::debug!(
        "{}: no tags worth having; the path says {}",
        track.path.display(),
        from_path.describe()
    );
    if track.artist.trim().is_empty() && !from_path.artist.is_empty() {
        track.artist = from_path.artist;
    }
    if track.album.trim().is_empty() && !from_path.album.is_empty() {
        track.album = from_path.album;
    }
    // The title always, when the path found one: what `read_record` leaves
    // there is the whole file stem, numbering and all.
    if !from_path.title.is_empty() {
        track.title = from_path.title;
    }
}

/// Whether a WAV holds floating-point samples.
///
/// Reads the `fmt ` chunk rather than decoding: format 3 is IEEE float, and
/// format 0xFFFE is extensible, whose sub-format's first two bytes say the same
/// thing. Anything that is not a RIFF/WAVE file is not a float WAV.
fn is_float_wav(path: &Path) -> bool {
    use std::io::Read;

    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")) {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    let mut header = [0u8; 4096];
    let Ok(read) = file.read(&mut header) else { return false };
    let header = &header[..read];
    if header.len() < 44 || &header[..4] != b"RIFF" || &header[8..12] != b"WAVE" {
        return false;
    }

    // Walk the chunks: `fmt ` is normally first, but nothing requires it.
    let mut at = 12;
    while at + 8 <= header.len() {
        let id = &header[at..at + 4];
        let size = u32::from_le_bytes(header[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = at + 8;
        if id == b"fmt " && body + 2 <= header.len() {
            let format = u16::from_le_bytes(header[body..body + 2].try_into().unwrap());
            return match format {
                3 => true,
                0xFFFE if body + 26 <= header.len() => {
                    u16::from_le_bytes(header[body + 24..body + 26].try_into().unwrap()) == 3
                }
                _ => false,
            };
        }
        // Chunks are padded to an even length.
        at = body + size + (size & 1);
    }
    false
}

/// Listen to one track, and with a classifier, hear what kind of record it is.
///
/// `drums` is its drum stem, where it has one, for finding the breaks the mix
/// hides. Drawn here rather than read from the collection's pictures, because
/// an analysis forgets those so that they are drawn again after it. `kept` is
/// the genre that put the tempo in its octave last time, which a pass without
/// the classifier keeps; with one, what it hears now decides.
pub fn analyze_file(
    id: u32,
    path: &Path,
    drums: Option<&Path>,
    genre: Option<&booth_cli::analysis::style::Classifier>,
    kept: Option<booth_cli::analysis::tempo::Genre>,
) -> anyhow::Result<Analyzed> {
    let audio = decode_file(path)?;
    let waveform = booth_cli::export::waveform::analyze(&audio);
    // A stem that will not decode costs the track what it would have added,
    // and nothing else: the mix is read as it always was.
    let drum_bands = drums.and_then(|drums| match decode_file(drums) {
        Ok(stem) => Some(booth_cli::export::waveform::analyze(&stem).band_detail),
        Err(e) => {
            crate::warn!("#{id}: reading the breaks without its drum stem: {e:#}");
            None
        }
    });
    // Heard before the beats are tracked, because the genre says which octave
    // of the tempo is counted. A model that fails on one track costs that
    // track its genre and that, and nothing else: the grid, the cues and the
    // picture are the analysis, and this is on top of it.
    let styles = genre.and_then(|classifier| match classifier.classify(&audio) {
        Ok(styles) => Some(styles),
        Err(e) => {
            crate::warn!("#{id} has no genre: {e:#}");
            None
        }
    });
    // The file's own word on it, for the fold to weigh against what was heard
    // and for the octave where nothing was heard. One tag read against seconds
    // of decoding, so not made conditional on there being a model; a WAV
    // simply has none.
    let tagged_genre = tagged_genre(path);
    let heard_genres = match &styles {
        Some(styles) => booth_cli::analysis::genre_tempo::heard(styles),
        None => kept.into_iter().collect(),
    };
    let tagged_genres = booth_cli::analysis::genre_tempo::tagged(&tagged_genre);
    let analysis = analysis::analyze_with_drums(
        &audio,
        None,
        &waveform.band_detail,
        drum_bands.as_deref(),
        &[heard_genres, tagged_genres],
    );
    if let Some(octave) = analysis.octave {
        if let Some(heard) = octave.moved_from {
            crate::info!(
                "#{id}: tempo heard at {heard:.1}, moved to {:.2}: {} is played from {:.0} to \
                 {:.0} BPM",
                analysis.bpm,
                octave.genre.name,
                octave.genre.from_bpm,
                octave.genre.to_bpm
            );
        }
    }
    // A debug build leaves the working beside the track, for whoever is
    // finding out why it came out as it did. Not a release: a user's music
    // folder is theirs, and a file turning up beside every track in it is not
    // something they asked for.
    if cfg!(debug_assertions) {
        explain_beside(id, path, &analysis, &waveform.band_detail, drum_bands.as_deref());
    }
    let loudness = booth_cli::loudness::measure(&audio).ok();
    let heard = styles.and_then(|styles| styles.into_iter().next());
    let beat_ms: Vec<u32> = analysis.grid.beats.iter().map(|b| b.time_ms).collect();
    // Kept only when a tempo and a downbeat could not put these beats back.
    // The tracker here runs at one tempo, so this is almost always empty; it
    // is here so a track whose grid was bent keeps its shape through a
    // re-analysis rather than being quietly straightened.
    let bent = match analysis.grid.bends() {
        true => analysis.grid.times_from_downbeat(),
        false => Vec::new(),
    };
    let phrases = analysis
        .structure
        .sections
        .iter()
        .map(|section| Phrase {
            start_ms: beat_time(&beat_ms, section.start_beat),
            end_ms: beat_time(&beat_ms, section.end_beat),
            kind: section.kind.label().to_string(),
        })
        .collect();

    let cues = cue_marks(&analysis.cues);

    // The energy meter reads the loudest stretch rather than the average: what
    // decides where a record sits in a crate is how hard it goes at its peak,
    // not how much of it is intro. The raw figure goes to the log because the
    // five bars are a calibration of it, and a calibration is only as good as
    // the numbers somebody looked at.
    let intensity = analysis.intensity;
    crate::debug!("#{id} peak onset density {intensity:.4} -> energy {}", energy_from(intensity));

    Ok(Analyzed {
        id,
        path: path.to_path_buf(),
        bpm: analysis.bpm,
        grid_confidence: analysis.confidence,
        has_grid: analysis.found_beats(),
        beats: analysis.grid.beats.len(),
        key: analysis.camelot(),
        key_confidence: analysis.key.as_ref().map(|k| k.confidence).unwrap_or(0.0),
        energy: energy_from(intensity),
        intensity,
        genre: heard.as_ref().map(|style| style.style.to_string()).unwrap_or_default(),
        genre_confidence: heard.as_ref().map(|style| style.confidence).unwrap_or(0.0),
        tempo_octave: analysis.octave.map(|octave| octave.genre.id.to_string()).unwrap_or_default(),
        tagged_genre,
        beat_ms: bent,
        phrases,
        cues,
        loudness_lufs: loudness.as_ref().map(|l| l.integrated_lufs),
        peak_dbtp: loudness.as_ref().map(|l| 20.0 * l.true_peak.max(1e-9).log10()),
        duration_secs: audio.duration_secs(),
        sample_rate: audio.sample_rate,
        channels: audio.channels() as u16,
        bands: waveform.band_detail,
        // Beside the point of an analysis, so one that fails costs nothing
        // but itself.
        heard: match crate::swap::hear(path, &audio) {
            Ok(heard) => Some(Box::new(heard)),
            Err(e) => {
                crate::warn!("#{id}: could not judge how good its file is: {e:#}");
                None
            }
        },
    })
}

fn beat_time(beats: &[u32], beat_number: u16) -> u32 {
    let index = beat_number.saturating_sub(1) as usize;
    beats.get(index).copied().unwrap_or_else(|| beats.last().copied().unwrap_or(0))
}

/// The engine's cues, as the collection keeps them.
///
/// Shared by the analyser and by the auto-cue pass that runs off a track's
/// words, so that a cue means the same thing and is the same colour whichever
/// of the two placed it.
/// Where a track's analysis is explained: beside it, under its whole name with
/// `.log` after — `Sirens.flac.log` — so that a `Sirens.flac` and a
/// `Sirens.mp3` in one folder do not write over each other's.
pub fn explanation_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".log");
    PathBuf::from(name)
}

/// Write [`analysis::explain`] for a track beside it. A folder that cannot be
/// written to costs the explanation and nothing else.
fn explain_beside(
    id: u32,
    path: &Path,
    analysis: &analysis::TrackAnalysis,
    bands: &[u8],
    drums: Option<&[u8]>,
) {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    let text = analysis::explain::explain(&name, analysis, bands, drums);
    let to = explanation_path(path);
    if let Err(e) = std::fs::write(&to, text) {
        crate::warn!("#{id}: no analysis log at {}: {e}", to.display());
    }
}

pub fn cue_marks(cues: &[booth_cli::export::Cue]) -> Vec<CueMark> {
    cues.iter()
        .map(|cue| CueMark {
            letter: cue.hot_cue,
            time_ms: cue.time_ms,
            label: cue.comment.clone().unwrap_or_default(),
            color: cue
                .color
                .map(|rgb| [rgb.r, rgb.g, rgb.b])
                .unwrap_or_else(|| cue_color(cue.hot_cue)),
            loop_end_ms: loop_end(cue),
            yours: false,
        })
        .collect()
}

/// Where a cue's loop ends, if it is a saved loop.
pub fn loop_end(cue: &booth_cli::export::Cue) -> Option<u32> {
    match cue.kind {
        booth_cli::export::CueKind::Loop { end_ms } => Some(end_ms),
        booth_cli::export::CueKind::Point => None,
    }
}

pub fn cue_color(letter: u8) -> [u8; 3] {
    let color = CUE_COLORS[(letter.saturating_sub(1) as usize) % CUE_COLORS.len()];
    [color.r(), color.g(), color.b()]
}

/// Fingerprint each track and ask what it is.
///
/// Several tracks at a time, and the requests paced across all of them, because
/// both services ask for that: AcoustID wants no more than three a second and
/// MusicBrainz wants one. A library
/// tool that gets someone's IP blocked has done them real harm, so the pacing
/// is the services' own and is not configurable down.
fn identify(tracks: &[(u32, PathBuf)], key: &str, reporter: &Channel) -> anyhow::Result<()> {
    use booth_cli::tag::{acoustid, fingerprint, musicbrainz};

    let acoustid = acoustid::Client::new(key.to_string(), acoustid::DEFAULT_MIN_INTERVAL);
    let brainz = musicbrainz::Client::new(std::time::Duration::from_millis(1_100));
    let reading = Reading::new(tracks.iter().map(|(_, path)| path.as_path()));

    side_by_side(tracks, reporter, |(id, path)| {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();

        let looked_up = (|| -> anyhow::Result<Option<crate::identify::Match>> {
            // The audio is let go of before anything is asked: a decoded track
            // is tens of megabytes, and the wait for an answer can be long.
            let print = fingerprint::fingerprint(&decode_file(path)?)?;
            if reporter.cancelled() {
                return Err(Stopped.into());
            }
            let candidates = acoustid.lookup(&print)?;
            crate::debug!("{name}: {} candidates", candidates.len());

            // The best one only. A list of near-misses is not a question
            // anybody can answer better than the top score can.
            let Some(best) = candidates
                .into_iter()
                .max_by(|a, b| a.score.total_cmp(&b.score))
                .filter(|best| best.score >= crate::identify::FLOOR)
            else {
                return Ok(None);
            };

            let mut found = crate::identify::Match {
                score: best.score,
                artist: best.artist.clone().unwrap_or_default(),
                title: best.title.clone().unwrap_or_default(),
                recording_mbid: best.recording_mbid.clone(),
                acoustid: best.acoustid.clone(),
                ..Default::default()
            };

            // MusicBrainz for the album and the year, which AcoustID does not
            // carry. A failure here is not a failure of the identification.
            match brainz.lookup_recording(&best.recording_mbid) {
                Ok(recording) => {
                    let metadata = booth_cli::tag::Metadata::from_musicbrainz(
                        &recording,
                        Some(&best.acoustid),
                    );
                    if let Some(artist) = metadata.artist {
                        found.artist = artist;
                    }
                    if let Some(title) = metadata.title {
                        found.title = title;
                    }
                    found.album = metadata.album.unwrap_or_default();
                    found.year =
                        metadata.date.as_deref().and_then(|date| date.get(..4)?.parse().ok());
                }
                Err(e) => crate::warn!("{name}: musicbrainz lookup failed: {e:#}"),
            }
            Ok(Some(found))
        })();

        match looked_up {
            Ok(best) => {
                match &best {
                    Some(found) => crate::info!(
                        "{name}: {} ({:.0}% confident)",
                        found.describe(),
                        found.score * 100.0
                    ),
                    None => crate::info!("{name}: no match"),
                }
                let _ = reporter.tx.send(Update::Identified { id: *id, best });
            }
            // Stopped between the decode and the question. Not an answer, and
            // not a failure of the track's either.
            Err(e) if e.is::<Stopped>() => {}
            Err(e) => {
                let _ = reporter
                    .tx
                    .send(Update::Failed { path: path.clone(), message: format!("{e:#}") });
            }
        }
        reading.finished(std::iter::once(path.as_path()), reporter);
    });
    Ok(())
}

/// How loud each stem is, column by column, on the same grid as the waveform.
///
/// Measured from the rendered files rather than inferred from the mix, which is
/// the whole point: a band split can say where the bass is, and only a
/// separation can say where the voice is.
pub fn stem_envelopes(kit: &StemKit) -> anyhow::Result<crate::wave::StemEnvelopes> {
    let measure = |path: Option<&PathBuf>| -> anyhow::Result<Vec<u8>> {
        let Some(path) = path else { return Ok(Vec::new()) };
        let audio = decode_file(path)?;
        let waveform = booth_cli::export::waveform::analyze(&audio);
        // The three band bytes of each column, collapsed to how much is there:
        // for colouring, what matters is which stem is loudest, not what it is
        // made of.
        Ok(waveform
            .band_preview
            .chunks(3)
            .map(|column| column.iter().copied().max().unwrap_or(0))
            .collect())
    };

    Ok(crate::wave::StemEnvelopes {
        vocals: measure(kit.vocals.as_ref())?,
        melody: measure(kit.melody.as_ref())?,
        drums: measure(kit.drums.as_ref())?,
    })
}

/// The record this file is a stem of, when its name says it is one and that
/// record is beside it.
///
/// The mirror of [`find_stems`], which builds the name; this reads it back. The
/// rule is the separator's: `<record>-<part>` beside `<record>`. Both halves
/// have to hold — a record legitimately called "Midnight-Drums" is a record, and
/// the thing that tells it from a kit's drum part is whether there is a
/// "Midnight" next to it.
///
/// Asked when music arrives from somewhere this program did not put it, because
/// a stem that becomes a track of its own is three junk rows per record in the
/// browser and three rows the player will show as separate music.
pub fn cut_from(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_str()?;
    let (record, part) = stem.rsplit_once('-')?;
    if !Stem::ALL.iter().any(|known| known.name() == part) {
        return None;
    }
    let folder = path.parent()?;
    ["wav", "flac", "mp3", "m4a", "aac", "aiff", "aif"]
        .iter()
        .map(|extension| folder.join(format!("{record}.{extension}")))
        .find(|beside| beside.is_file())
}

/// Which stems were written for a track, by looking for them.
///
/// The separator names its outputs `<stem-name>` beside the track's file stem,
/// so the kit is a fact about the disk rather than something to remember. A
/// library that believes it has stems it does not have is a library that
/// promises an acapella at the wrong moment.
pub fn find_stems(stems_in: &crate::config::StemsLocation, source: &Path) -> StemKit {
    find_stems_as(stems_in, source, ["wav", "flac", "mp3"])
}

/// [`find_stems`], preferring the formats in the order given.
fn find_stems_as(
    stems_in: &crate::config::StemsLocation,
    source: &Path,
    formats: [&str; 3],
) -> StemKit {
    let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let places = stems_in.search(source);
    let find = |name: &str| -> Option<PathBuf> {
        places
            .iter()
            .flat_map(|dir| {
                formats.iter().map(|extension| dir.join(format!("{stem}-{name}.{extension}")))
            })
            .find(|path| path.exists())
    };
    StemKit {
        vocals: find(Stem::Vocals.name()),
        melody: find(Stem::Melody.name()),
        drums: find(Stem::Drums.name()),
    }
}

/// The kit a separation has just written, in the format it wrote.
///
/// That format first, because a kit normalized since it was last cut has flac
/// copies under the same names, and those are of the separation this replaces.
fn just_rendered(
    stems_in: &crate::config::StemsLocation,
    source: &Path,
    written: &'static str,
) -> StemKit {
    let mut formats = ["wav", "flac", "mp3"];
    formats.sort_by_key(|format| *format != written);
    find_stems_as(stems_in, source, formats)
}

// -- running ---------------------------------------------------------------

/// Decode one file, or sum several into one sound.
///
/// Summed at unity and then brought back under full scale together, rather than
/// halved on the way in: two stems of the same record are already the right
/// balance against each other, and scaling them apart is a mix decision this
/// has no business making. Only the total needs to fit.
/// Draw one row and report it, saying so rather than failing if it will not
/// decode.
///
/// A kit with one corrupt stem should still get the other two drawn, and a
/// separation that rendered fine should not be reported as having failed
/// because the picture of it could not be made.
fn draw_one(row: &Drawable, reporter: &Channel) {
    match decode_sum(&row.sources) {
        Ok(audio) => {
            let bands = booth_cli::export::waveform::analyze(&audio).band_detail;
            crate::debug!(
                "drew #{} from {}",
                row.id,
                crate::library::plural(row.sources.len(), "file")
            );
            let _ =
                reporter.tx.send(Update::Drawn { id: row.id, sources: row.sources.clone(), bands });
        }
        Err(e) => crate::warn!("could not draw #{}: {e:#}", row.id),
    }
}

/// Draw each row from its own audio.
///
/// A row that will not decode does not take the rest with it: a kit with one corrupt stem should still get the other two drawn.
fn draw(rows: &[Drawable], reporter: &Channel) -> anyhow::Result<()> {
    side_by_side(rows, reporter, |row| draw_one(row, reporter));
    Ok(())
}

/// The audio a row is made of, summed when it is made of several.
///
/// The deck's own summing goes through [`crate::player::Sound`], which is
/// interleaved and rate-matched for playback; the waveform wants an [`Audio`]
/// to measure. Same rule either way: an instrumental is its melody and its
/// drums added together, and nothing else is more than one file.
fn decode_sum(sources: &[PathBuf]) -> anyhow::Result<booth_cli::audio::Audio> {
    let first = sources.first().ok_or_else(|| anyhow::anyhow!("nothing to draw"))?;
    let mut audio = decode_file(first)?;
    for path in &sources[1..] {
        audio
            .add_assign(&decode_file(path)?)
            .map_err(|e| anyhow::anyhow!("mixing {} into the picture: {e}", path.display()))?;
    }
    Ok(audio)
}

fn decode_sources(sources: &[PathBuf]) -> anyhow::Result<crate::player::Sound> {
    let first = sources.first().ok_or_else(|| anyhow::anyhow!("nothing to play"))?;
    let mut sound = crate::player::Sound::from_audio(&decode_file(first)?);
    for path in &sources[1..] {
        let next = crate::player::Sound::from_audio(&decode_file(path)?);
        anyhow::ensure!(
            next.rate == sound.rate && next.channels == sound.channels,
            "{} does not match the stem beside it",
            path.display()
        );
        if next.samples.len() > sound.samples.len() {
            sound.samples.resize(next.samples.len(), 0.0);
        }
        for (into, from) in sound.samples.iter_mut().zip(&next.samples) {
            *into += from;
        }
    }
    if sources.len() > 1 {
        let peak = sound.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        if peak > 1.0 {
            let gain = 1.0 / peak;
            for sample in &mut sound.samples {
                *sample *= gain;
            }
        }
    }
    Ok(sound)
}

/// Read what the players recorded on a drive, and hand it to the window.
///
/// From both databases, because which one a player writes to is a matter of
/// its generation, and one drive can have been played on both. Neither
/// failing stops the other being read.
fn read_history(of: &DriveHistory, reporter: &Channel) {
    let DriveHistory { root, drive, key } = of;
    let mut sessions = Vec::new();
    if let Some(key) = key {
        match crate::history::read(root, key) {
            Ok(found) => sessions.extend(found),
            Err(e) => crate::debug!("no OneLibrary history off {drive}: {e:#}"),
        }
    }
    match crate::history::read_legacy(root) {
        Ok(found) => sessions.extend(found),
        Err(e) => crate::warn!("could not read the history in {drive}'s export.pdb: {e:#}"),
    }
    if sessions.is_empty() {
        return;
    }
    let played = sessions.iter().map(|s| s.played.len()).sum::<usize>();
    crate::info!(
        "{} read off {drive}, {}",
        crate::library::plural(sessions.len(), "session"),
        crate::library::plural(played, "track")
    );
    let _ = reporter.tx.send(Update::Played { drive: drive.clone(), root: root.clone(), sessions });
    (reporter.wake)();
}

/// Work through `items` side by side, as many at once as the job has threads,
/// counting each as it ends and starting no more once the job is stopped.
fn side_by_side<T: Sync>(items: &[T], reporter: &Channel, each: impl Fn(&T) + Sync) {
    use rayon::prelude::*;

    let done = std::sync::atomic::AtomicUsize::new(0);
    // One item to a piece of work. Left to itself rayon hands a thread a run
    // of them that nobody can take over, and a job of a hundred tracks ends
    // with one thread going through the last dozen and the rest idle.
    items.par_iter().with_max_len(1).for_each(|item| {
        if reporter.cancelled() {
            return;
        }
        each(item);
        let done = done.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = reporter.tx.send(Update::Progress { done, total: items.len() });
        (reporter.wake)();
    });
}

/// The files a job has still to read, so that each can be given up as soon as
/// the job is through with it.
///
/// A job used to hold every file it was given until it ended. An analysis of
/// the collection queues each track's genre to be written as it goes, and not
/// one of them could be until the last track had been heard.
///
/// Counted, because one file can be in a job twice, and is only finished with
/// when the last of them is.
struct Reading<'a> {
    left: std::sync::Mutex<HashMap<&'a Path, usize>>,
}

impl<'a> Reading<'a> {
    fn new(paths: impl Iterator<Item = &'a Path>) -> Self {
        let mut left = HashMap::new();
        for path in paths {
            *left.entry(path).or_default() += 1;
        }
        Self { left: std::sync::Mutex::new(left) }
    }

    /// One reading of each of these is over. Sent after what the reading came
    /// to, so the window has that before anything else touches the file.
    fn finished<'b>(&self, paths: impl Iterator<Item = &'b Path>, reporter: &Channel) {
        let mut left = self.left.lock().unwrap_or_else(|e| e.into_inner());
        let over: Vec<PathBuf> = paths
            .filter(|path| match left.get_mut::<Path>(path) {
                Some(times) => {
                    *times -= 1;
                    *times == 0
                }
                None => false,
            })
            .map(Path::to_path_buf)
            .collect();
        drop(left);
        if !over.is_empty() {
            let _ = reporter.tx.send(Update::LetGo(over));
        }
    }
}

/// A reporter that forwards a command's own progress to the window.
struct Channel {
    tx: Sender<Update>,
    cancel: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Reporter for Channel {
    fn event(&self, event: Event) {
        let update = match event {
            // Straight to the log rather than through the window: this is the
            // step-by-step account of a job, it belongs at the log's most
            // detailed level, and going the direct way keeps it in order with
            // the rest of what this thread has to say.
            Event::Detail(text) => {
                crate::debug!("{text}");
                return;
            }
            Event::Progress { done, total } => Update::Progress { done, total },
            Event::Started { total } => Update::Progress { done: 0, total },
            Event::Step { percent } => Update::Step { percent },
            Event::Line(text) | Event::Heading(text) | Event::Summary(text) => Update::Line(text),
            Event::Failed { path, message } => Update::Failed { path, message },
            // The window keeps its own count of what finished; a command's
            // summary of its own run would be a second, disagreeing one.
            Event::Stage { .. } | Event::Finished { .. } => return,
        };
        let _ = self.tx.send(update);
        (self.wake)();
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Owns the worker thread and the channel back from it.
pub struct Runner {
    rx: Receiver<Update>,
    cancel: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    /// What is running, for the queue indicator.
    pub name: &'static str,
    pub queue: Queue,
}

impl Runner {
    pub fn start(job: Job, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let threads = job.queue().threads().min(job.width());
        Self::start_with(job, wake, threads)
    }

    /// Start a job whose tracks are spread over `threads`: what the window
    /// uses, having worked out the job's share of the cores (see
    /// [`crate::telemetry::Workers::share`]).
    pub fn start_with(job: Job, wake: Arc<dyn Fn() + Send + Sync>, threads: usize) -> Self {
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let name = job.name();
        let queue = job.queue();
        let reporter = Channel { tx: tx.clone(), cancel: Arc::clone(&cancel), wake };

        let handle = std::thread::spawn(move || {
            if queue.yields() {
                yield_to_quick_work();
            }
            // A pool of the job's own, for the reason given at
            // `Queue::threads`; its threads give way as this one does.
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads.max(1))
                .thread_name(move |n| format!("booth {name} {n}"))
                .start_handler(move |_| {
                    if queue.yields() {
                        yield_to_quick_work();
                    }
                })
                .build();
            let result = match pool {
                Ok(pool) => pool.install(|| run(job, &reporter)),
                // Not a reason to refuse the work: the shared pool still runs
                // it, only without its own threads.
                Err(e) => {
                    crate::warn!("no threads of its own for {name}: {e}");
                    run(job, &reporter)
                }
            };
            let _ = tx.send(Update::Done(result.map_err(|e| format!("{e:#}"))));
            (reporter.wake)();
        });

        Self { rx, cancel, handle: Some(handle), name, queue }
    }

    /// Everything that has arrived since the last look.
    pub fn drain(&self) -> Vec<Update> {
        let mut updates = Vec::new();
        while let Ok(update) = self.rx.try_recv() {
            updates.push(update);
        }
        updates
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn join(&mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        // Closing the window mid-render should not leave a thread writing files
        // into a directory nobody is watching.
        self.cancel();
    }
}

fn run(job: Job, reporter: &Channel) -> anyhow::Result<()> {
    match job {
        #[cfg(test)]
        Job::Hold { until, claims, .. } => {
            // Told something rather than let go of, it is through with the
            // files it was reading and has others to go, as an analysis is.
            while until.recv().is_ok() {
                let _ = reporter.tx.send(Update::LetGo(claims.reads.iter().cloned().collect()));
            }
            Ok(())
        }
        Job::Import { paths, recursive } => import(&paths, recursive, reporter),
        Job::Analyze { tracks, drums, genre, octaves } => {
            analyze_all(&tracks, &drums, &genre, &octaves, reporter)
        }
        Job::GuessGenre { tracks, model } => guess_genres(&tracks, &model, reporter),
        Job::Regrid(tracks, octaves) => regrid_all(&tracks, &octaves, reporter),
        Job::Adopt { tracks, config } => adopt(&tracks, &config, reporter),
        Job::Convert(tracks) => convert(&tracks, reporter),
        Job::Normalize { tracks, how, target } => normalize(&tracks, how, target, reporter),
        Job::LookForFiles { paths, wanted_by } => {
            let paths = paths
                .into_iter()
                .take_while(|_| !reporter.cancelled())
                .filter(|path| !path.exists())
                .collect();
            let _ = reporter.tx.send(Update::Absent { wanted_by, paths });
            (reporter.wake)();
            Ok(())
        }
        Job::MatchMissing { queue, owned } => {
            let looked_at = owned.len();
            let stop = || reporter.cancelled();
            let there = |path: &Path| path.exists();
            let Some(found) = crate::missing::in_collection(&queue, owned, there, &stop) else {
                return Ok(());
            };
            let found = log_finds(&queue, found);
            crate::info!(
                "{} of {} missing are like one of the {} tracks in the collection",
                found.len(),
                queue.len(),
                looked_at
            );
            let _ = reporter.tx.send(Update::Matched(by_place(&queue, found)));
            (reporter.wake)();
            Ok(())
        }
        Job::SearchMissing { queue, roots } => {
            let files = crate::missing::walk(&roots, &|| reporter.cancelled());
            crate::info!(
                "looked through {} audio files under {} folders for {} missing",
                files.len(),
                roots.len(),
                queue.len()
            );
            let Some(candidates) = find_missing(&queue, &files, reporter) else { return Ok(()) };
            let _ = reporter.tx.send(Update::MissingFound { candidates, looked_at: files.len() });
            (reporter.wake)();
            Ok(())
        }
        Job::FindMissingIn { queue, folder, known, others } => {
            let files =
                crate::missing::walk(std::slice::from_ref(&folder), &|| reporter.cancelled());
            if reporter.cancelled() {
                return Ok(());
            }
            let Some(candidates) = find_missing(&queue, &files, reporter) else { return Ok(()) };
            let others = match others {
                true => crate::missing::others(&known, &files, &candidates),
                false => Vec::new(),
            };
            crate::info!(
                "looked through {} under {} for {} missing: {} found, {} other",
                crate::library::plural(files.len(), "audio file"),
                folder.display(),
                queue.len(),
                candidates.len(),
                others.len()
            );
            // By where each track was rather than by its place in the queue,
            // which a wanted record settled meanwhile would have moved.
            let finds = by_place(&queue, candidates);
            let _ =
                reporter.tx.send(Update::FoundIn { folder, finds, others, looked_at: files.len() });
            (reporter.wake)();
            Ok(())
        }
        Job::StoreLookup { wanted, country } => {
            let mut http = booth_cli::tag::stores::itunes_client();
            let total = wanted.len();
            for (done, (was, artist, title, length)) in wanted.into_iter().enumerate() {
                if reporter.cancelled() {
                    break;
                }
                let length = (length > 0.0).then_some(length);
                let offer = match booth_cli::tag::stores::itunes(
                    &mut http, &artist, &title, length, &country,
                ) {
                    Ok(offer) => offer,
                    Err(e) => {
                        crate::warn!("iTunes Store, {artist} - {title}: {e:#}");
                        None
                    }
                };
                let _ = reporter.tx.send(Update::Offer { was, offer });
                let _ = reporter.tx.send(Update::Progress { done: done + 1, total });
                (reporter.wake)();
            }
            Ok(())
        }
        Job::Rekordbox { path, key, bring } => {
            let installation = booth_cli::rekordbox::master::Installation::at(&path);
            let connection = booth_cli::rekordbox::open(&installation.db, &key)?;
            let collection = booth_cli::rekordbox::master::read(&connection)?;
            crate::info!(
                "rekordbox: {} tracks, {} playlists",
                collection.tracks.len(),
                collection.playlists.len()
            );
            let analyses = match bring.reads_analysis() {
                true => read_rekordbox_analysis(&installation, &collection, bring, reporter),
                false => HashMap::new(),
            };
            let imported = Imported { collection, analyses, bring };
            let _ = reporter.tx.send(Update::Rekordbox(Box::new(imported)));
            (reporter.wake)();
            Ok(())
        }
        Job::Retag(tracks) => retag(&tracks, reporter),
        Job::WriteTags { id, path, changes } => {
            let result = write_file_tags(&path, &changes).map_err(|e| format!("{e:#}"));
            say_what_it_says(id, &path, reporter);
            let _ = reporter.tx.send(Update::TagsWritten { id, path, result });
            (reporter.wake)();
            Ok(())
        }
        Job::ReadTags { run, tracks } => {
            read_tags(run, &tracks, reporter);
            Ok(())
        }
        Job::Identify { tracks, key } => identify(&tracks, &key, reporter),
        Job::Hash(tracks) => hash_all(&tracks, reporter),
        Job::Listen(tracks) => listen_all(&tracks, reporter),
        Job::FindSwaps(copies) => {
            if let Some(offers) = crate::swap::find(copies, &|| reporter.cancelled()) {
                let _ = reporter.tx.send(Update::Swaps(offers));
                (reporter.wake)();
            }
            Ok(())
        }
        Job::Link { extras, folder } => {
            let came = each_file(&extras, reporter, |extra| {
                crate::links::replace(&folder, &extra.copy.1, &extra.kept.1)
            });
            let _ = reporter.tx.send(Update::Linked(came));
            (reporter.wake)();
            Ok(())
        }
        Job::Unlink { pairs, folder } => {
            let came = each_file(&pairs, reporter, |(copy, kept)| {
                crate::links::restore(&folder, copy, kept)
            });
            let _ = reporter.tx.send(Update::Unlinked(came));
            (reporter.wake)();
            Ok(())
        }
        Job::Audit { drive, key } => {
            let audit = booth_cli::audit::audit(&drive, key.as_deref());
            let _ = reporter.tx.send(Update::Audited {
                drive,
                lines: audit.lines(),
                clean: audit.is_clean(),
            });
            (reporter.wake)();
            Ok(())
        }
        Job::Verify { tracks, deep, library } => verify_all(&tracks, deep, &library, reporter),
        Job::Keep { root, drive, state, into, known, foreign, library } => {
            let kept = match crate::backup::keep(
                &root, &into, &drive, &state, &known, foreign, &library,
            ) {
                Ok(kept) => kept,
                Err(e) => {
                    // Said here as well as returned, because a copy is minutes
                    // of work and the log is where somebody looks to find out
                    // how far it got before it stopped.
                    crate::error!("copying {drive} failed: {e:#}");
                    return Err(e);
                }
            };
            let _ = reporter.tx.send(Update::Kept(Box::new(kept)));
            (reporter.wake)();
            Ok(())
        }
        Job::History(of) => {
            read_history(&of, reporter);
            Ok(())
        }
        Job::DriveChanges(ask) => {
            let looked = crate::returned::look(&ask, &reporter.cancel);
            let _ = reporter.tx.send(Update::DriveLooked(Box::new(looked)));
            (reporter.wake)();
            Ok(())
        }
        Job::StemEnvelopes { id, kit } => {
            let envelopes = stem_envelopes(&kit)?;
            let _ = reporter.tx.send(Update::Envelopes { id, envelopes });
            (reporter.wake)();
            Ok(())
        }
        Job::Decode { id, sources } => {
            // Decoded whole rather than streamed: a track is tens of megabytes
            // as f32, auditioning wants instant seeking anywhere in it, and the
            // analysers already decode the same way.
            let sound = Arc::new(decode_sources(&sources)?);
            let _ = reporter.tx.send(Update::Decoded { id, sound });
            (reporter.wake)();
            Ok(())
        }
        Job::Separate { tracks, stems_in, backend, program, quality } => {
            let args = stems_args(backend, program, quality);
            separate(&tracks, &stems_in, args, reporter)
        }
        Job::Transcribe { tracks, whisper } => transcribe(&tracks, &whisper, reporter),
        Job::LookUpWords { tracks, servers } => look_up_words(&tracks, &servers, reporter),
        Job::Draw(rows) => draw(&rows, reporter),
        Job::Sync { args, files, history } => {
            // The file list was settled when the plan was drawn up, so the
            // command is told exactly what to write rather than walking a
            // folder again and possibly finding something else.
            let mut args = *args;
            let at = args
                .drive
                .as_ref()
                .or(args.image.as_ref())
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let bytes: u64 =
                files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
            crate::info!("writing {} files ({}) to {at}", files.len(), crate::sync::bytes(bytes));
            crate::debug!(
                "labelled {:?}, {} playlists, {} rows carried, {} companion pairs, {}",
                args.label,
                args.playlists.len(),
                args.already.len(),
                args.companions.len(),
                match args.dry_run {
                    true => "a dry run",
                    false => "for real",
                }
            );
            // The tree the player will show, list by list, because it is what
            // is being written and the easiest thing to get wrong without
            // noticing until the drive is in a booth.
            for spec in &args.playlists {
                crate::debug!(
                    "  playlist {}{} — {} entries",
                    match spec.folder.is_empty() {
                        true => String::new(),
                        false => format!("{}/", spec.folder),
                    },
                    spec.name,
                    spec.tracks.len()
                );
            }
            for file in &files {
                crate::debug!("  to prepare: {}", file.display());
            }
            for (path, _) in &args.already {
                crate::debug!("  carried: {}", path.display());
            }
            args.input = InputArgs { inputs: files, recursive: false };
            // Asked to take off what something else put on this drive. The
            // lists that go exist nowhere else that this program knows of, so
            // a copy of them stays here.
            if let (Some(root), None) = (&args.drive, &args.keep) {
                if let Some(kept) = booth_cli::commands::keep_databases_of(root)? {
                    crate::info!("the databases as they were are kept in {}", kept.display());
                }
            }
            // Whatever the players left on the drive, before the write takes
            // it away. Read when the drive turned up too, but a sync can start
            // before the next look at the mounted drives finds it, and a drive
            // mounted somewhere those looks do not go is never found by them.
            if let Some(of) = history.filter(|_| !args.dry_run) {
                read_history(&of, reporter);
            }
            // The rows the drive ended up with, so the next write can carry
            // them rather than preparing everything again.
            let began = std::time::Instant::now();
            let outcome = booth_cli::commands::export(&args, reporter);
            let rows = match outcome {
                Ok(rows) => {
                    crate::info!(
                        "wrote {at} in {:.1}s — {} rows on the drive",
                        began.elapsed().as_secs_f64(),
                        rows.len()
                    );
                    rows
                }
                Err(e) => {
                    crate::error!(
                        "writing {at} failed after {:.1}s: {e:#}",
                        began.elapsed().as_secs_f64()
                    );
                    // A file that failed is still a failure, and the sheet
                    // says so. But the rest of the drive was written and
                    // verified, and its rows are what the next write carries
                    // — without them every track that did land is prepared
                    // again, and a record that never heard of them would
                    // leave them off the database the write after that.
                    let Some(partial) = e.downcast_ref::<booth_cli::commands::PartialWrite>()
                    else {
                        return Err(e);
                    };
                    let _ = reporter.tx.send(Update::Wrote(partial.rows.clone()));
                    (reporter.wake)();
                    return Err(e);
                }
            };
            let _ = reporter.tx.send(Update::Wrote(rows));
            (reporter.wake)();
            Ok(())
        }
    }
}

/// Read a found file's tags and headers, unless reading it would download it.
pub(crate) fn open_found(path: &Path) -> Option<crate::missing::Opened> {
    (!crate::missing::only_online(path)).then(|| crate::missing::Opened {
        tags: booth_cli::tag::read_metadata(path).ok(),
        secs: booth_cli::audio::decode::header_secs(path),
        audio_bytes: booth_cli::hash::audio_bytes(path),
    })
}

/// Find the likeliest file for each missing track, reading what it has to, and
/// log what each find was weighed on. `None` if cancelled.
fn find_missing(
    queue: &[crate::missing::Missing],
    files: &[crate::missing::OnDisk],
    reporter: &Channel,
) -> Option<Vec<crate::missing::Candidate>> {
    let reader = crate::missing::Reader {
        open: &open_found,
        hash: &|path| booth_cli::hash::audio_sha256(path).ok(),
        stop: &|| reporter.cancelled(),
        progress: &|done, total| reporter.event(Event::Progress { done, total }),
    };
    Some(log_finds(queue, crate::missing::search(queue, files, &reader)?))
}

/// Each find with where its track was.
fn by_place(
    queue: &[crate::missing::Missing],
    found: Vec<crate::missing::Candidate>,
) -> Vec<(String, crate::missing::Candidate)> {
    let was: HashMap<_, _> = queue.iter().map(|m| (m.gap, &m.was)).collect();
    found.into_iter().filter_map(|c| Some((was.get(&c.gap)?.to_string(), c))).collect()
}

fn log_finds(
    queue: &[crate::missing::Missing],
    mut found: Vec<(crate::missing::Candidate, crate::missing::Seen)>,
) -> Vec<crate::missing::Candidate> {
    // Every find goes in the log, surest first like the results, with all it
    // was weighed on: here, where the tags just read are still to hand, and
    // on this thread rather than the window's.
    found.sort_by(|(a, _), (b, _)| b.confidence.total_cmp(&a.confidence));
    let entries: std::collections::HashMap<_, _> = queue.iter().map(|m| (m.gap, m)).collect();
    for (candidate, seen) in &found {
        crate::info!("{}", crate::missing::report(entries[&candidate.gap], candidate, seen));
    }
    found.into_iter().map(|(candidate, _)| candidate).collect()
}

fn import(paths: &[PathBuf], recursive: bool, reporter: &Channel) -> anyhow::Result<()> {
    // Every format the library takes, including the ones no player opens: an
    // Ogg or a WMA left out of an import is a record nobody is told about,
    // where one taken in is asked about and offered a conversion.
    let files = booth_cli::discover::collect_library(paths, recursive)?;
    let total = files.len();
    crate::info!(
        "walked {} and found {}",
        crate::library::plural(paths.len(), "path"),
        crate::library::plural(total, "playable file")
    );
    // A file handed over on its own says nothing about where its library
    // starts; a folder handed over does.
    let roots: Vec<PathBuf> = paths.iter().filter(|path| path.is_dir()).cloned().collect();
    for (done, path) in files.iter().enumerate() {
        if reporter.cancelled() {
            break;
        }
        // The id is filled in by the window, which owns the counter; zero here
        // means "not yet placed".
        let mut record = read_record(0, path, true);
        name_from_path(&mut record, &roots);
        crate::debug!(
            "imported {} ({}, {})",
            record.path.display(),
            record.format,
            crate::sync::bytes(record.bytes)
        );
        let _ = reporter.tx.send(Update::Imported(Box::new(record)));
        let _ = reporter.tx.send(Update::Progress { done: done + 1, total });
        (reporter.wake)();
    }
    Ok(())
}

/// Read the collection's files back and report where they disagree with it.
///
/// In parallel, like the other passes that only read: each file is a stat, a
/// tag read, and — when the check is thorough — every byte of it. The walk for
/// files nobody knows about comes last, because it is one pass over the folder
/// rather than one per track and there is no reason to make the per-file
/// answers wait for it.
fn verify_all(
    tracks: &[Track],
    deep: bool,
    library: &Path,
    reporter: &Channel,
) -> anyhow::Result<()> {
    use rayon::prelude::*;
    use std::sync::atomic::AtomicUsize;

    let total = tracks.len();
    let done = AtomicUsize::new(0);

    tracks.par_iter().for_each(|track| {
        if reporter.cancelled() {
            return;
        }
        let report = crate::verify::check(track, deep);
        // Only what has something to say. A collection that is entirely in
        // order should send nothing at all rather than one message per file
        // saying so.
        if !report.troubles.is_empty() {
            let _ = reporter.tx.send(Update::Verified(Box::new(report)));
        }
        let now = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let _ = reporter.tx.send(Update::Progress { done: now, total });
        (reporter.wake)();
    });

    if !reporter.cancelled() && !library.as_os_str().is_empty() {
        let known: Vec<PathBuf> = tracks.iter().map(|track| track.path.clone()).collect();
        let strays = crate::verify::orphans(library, &known);
        if !strays.is_empty() {
            let _ = reporter.tx.send(Update::Orphans(strays));
            (reporter.wake)();
        }
    }
    Ok(())
}

/// Tell the window what a file Booth has written now says, so that its own
/// writing is not later taken for somebody else's.
fn say_what_it_says(id: u32, path: &Path, reporter: &Channel) {
    match crate::said::Said::read(path) {
        Ok(said) => {
            let _ = reporter.tx.send(Update::Reread { id, said: Box::new(said) });
        }
        Err(e) => crate::warn!("reading {} back: {e:#}", path.display()),
    }
}

fn read_tags(run: u64, tracks: &[(u32, PathBuf)], reporter: &Channel) {
    use rayon::prelude::*;

    let done = std::sync::atomic::AtomicUsize::new(0);
    tracks.par_iter().for_each(|(id, path)| {
        if reporter.cancelled() {
            return;
        }
        let said = match crate::said::Said::read(path) {
            Ok(said) => Some(Box::new(said)),
            Err(e) => {
                crate::warn!("reading the tags of {}: {e:#}", path.display());
                None
            }
        };
        let _ = reporter.tx.send(Update::TagsRead { run, id: *id, path: path.clone(), said });
        let done = done.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = reporter.tx.send(Update::Progress { done, total: tracks.len() });
        (reporter.wake)();
    });
}

/// Hash tracks that have none, so they can be compared with the rest.
///
/// In parallel like analysis, and for the same reason: it is a read of every
/// byte of every file and nothing else, so the only limit worth having is the
/// disk's. Unlike analysis it does not decode, so a whole library is minutes
/// rather than hours.
fn hash_all(tracks: &[(u32, PathBuf)], reporter: &Channel) -> anyhow::Result<()> {
    let reading = Reading::new(tracks.iter().map(|(_, path)| path.as_path()));
    side_by_side(tracks, reporter, |(id, path)| {
        // Reading it would download it, which nobody asked for.
        if crate::missing::only_online(path) {
            reading.finished([path.as_path()].into_iter(), reporter);
            return;
        }
        // A file that will not open is not a failure worth stopping for — it
        // has bigger problems than being a copy, and an empty hash simply
        // never matches another. Both are sent even so, so that a track is
        // marked as looked at rather than asked about again every time.
        let file = booth_cli::hash::file_sha256(path).unwrap_or_else(|e| {
            crate::debug!("no file hash for {}: {e:#}", path.display());
            String::new()
        });
        let audio = booth_cli::hash::audio_sha256(path).unwrap_or_else(|e| {
            crate::debug!("no audio hash for {}: {e:#}", path.display());
            String::new()
        });
        let _ = reporter.tx.send(Update::Hashed { id: *id, path: path.clone(), file, audio });
        reading.finished([path.as_path()].into_iter(), reporter);
    });
    Ok(())
}

/// What a [`Job::Hash`] and a [`Job::MatchMissing`] are called while they run.
pub const HASHING: &str = "checking for copies";
pub const MATCHING: &str = "comparing missing tracks";
/// What a [`Job::Listen`] is called while it runs, and how the window knows
/// that one has ended.
pub const LISTENING: &str = "listening for quality";
/// The same for a [`Job::FindSwaps`].
pub const FINDING_SWAPS: &str = "looking for better files";
/// The same for a [`Job::Link`] and a [`Job::Unlink`].
pub const LINKING: &str = "replacing copies with links";
pub const UNLINKING: &str = "putting copies back";

/// Do something to each of these, and send what each came to in the order they
/// were given. One the job was stopped before is not among them.
///
/// Together at the end, because what they came to is written into the
/// collection and its undo list, and that is one write rather than one each.
fn each_file<T: Sync + Clone, R: Send>(
    items: &[T],
    reporter: &Channel,
    act: impl Fn(&T) -> anyhow::Result<R> + Sync,
) -> Vec<(T, Result<R, String>)> {
    let came = std::sync::Mutex::new(Vec::new());
    let numbered: Vec<(usize, &T)> = items.iter().enumerate().collect();
    side_by_side(&numbered, reporter, |(n, item)| {
        let one = act(item).map_err(|e| format!("{e:#}"));
        came.lock().unwrap_or_else(|e| e.into_inner()).push((*n, one));
    });
    let mut came = came.into_inner().unwrap_or_else(|e| e.into_inner());
    came.sort_by_key(|(n, _)| *n);
    came.into_iter().map(|(n, one)| (items[n].clone(), one)).collect()
}

/// Listen to how good each file is. A second or so a track, nearly all of it
/// decoding.
fn listen_all(tracks: &[(u32, PathBuf)], reporter: &Channel) -> anyhow::Result<()> {
    let reading = Reading::new(tracks.iter().map(|(_, path)| path.as_path()));
    side_by_side(tracks, reporter, |(id, path)| {
        match decode_file(path).and_then(|audio| crate::swap::hear(path, &audio)) {
            Ok(heard) => {
                crate::debug!("{}: {:?}", path.display(), heard.quality);
                let (path, heard) = (path.clone(), Box::new(heard));
                let _ = reporter.tx.send(Update::Heard { id: *id, path, heard });
            }
            Err(e) => {
                let _ = reporter
                    .tx
                    .send(Update::Failed { path: path.clone(), message: format!("{e:#}") });
            }
        }
        reading.finished(std::iter::once(path.as_path()), reporter);
    });
    Ok(())
}

/// The genre model, where it is wanted and there is one to load.
///
/// Switched off is not a failure — the genre is optional, and a collection
/// without it gets every other measurement — so that case is silent, and the
/// model is not even looked for. Switched on and coming to nothing is said
/// once, as a note on the job rather than once per track or not at all: a
/// switch that is on and does nothing is the kind of quiet that gets a
/// feature reported broken.
fn genre_classifier(
    genre: &config::Genre,
    reporter: &Channel,
) -> Option<booth_cli::analysis::style::Classifier> {
    if !genre.enabled {
        return None;
    }
    load_genre_model(genre.model(), reporter)
}

/// Load the model the switch asked for, from wherever it was found — or say
/// why there is none this time. Apart from the switch and the lookup so that
/// both ways of coming to nothing can be tested without a model on the
/// machine, or the environment's say in where one would be.
fn load_genre_model(
    path: Option<PathBuf>,
    reporter: &Channel,
) -> Option<booth_cli::analysis::style::Classifier> {
    let Some(path) = path else {
        crate::warn!("genre is on, but there is no model to hear it with");
        let _ = reporter.tx.send(Update::Line(
            "Genre is on, but no model was found, so these tracks have no genre: fetch \
             discogs-effnet-bsdynamic-1.onnx and point at it under Genre in Settings."
                .to_string(),
        ));
        return None;
    };
    let started = std::time::Instant::now();
    match booth_cli::analysis::style::Classifier::load(&path) {
        Ok(classifier) => {
            crate::debug!(
                "genre model {} loaded in {:.2}s",
                path.display(),
                started.elapsed().as_secs_f32()
            );
            Some(classifier)
        }
        Err(e) => {
            crate::warn!("no genre this time: {e:#}");
            let _ = reporter.tx.send(Update::Line(format!(
                "The genre model could not be loaded, so these tracks have no genre: {e:#}"
            )));
            None
        }
    }
}

/// A rekordbox library as read, with the analysis files that go with it.
#[derive(Debug)]
pub struct Imported {
    pub collection: booth_cli::rekordbox::master::Collection,
    /// Each track's analysis file, by rekordbox's own id, for the tracks that
    /// have one that would read.
    pub analyses: HashMap<String, booth_cli::rekordbox::anlz::Analysis>,
    pub bring: crate::library::Bring,
}

/// Read the analysis file of every track that has one, off the window's
/// thread: a library of eight thousand tracks is eight thousand small files,
/// and sixteen thousand where the phrases are wanted too.
///
/// The `.EXT` only where the phrases are wanted, because it is where they are
/// and it is twenty times the size of the `.DAT` — most of it the colour
/// waveform, which this program draws for itself.
///
/// A file that will not read is left out and the track comes across without
/// it, rather than failing everything else.
fn read_rekordbox_analysis(
    installation: &booth_cli::rekordbox::master::Installation,
    collection: &booth_cli::rekordbox::master::Collection,
    bring: crate::library::Bring,
    reporter: &Channel,
) -> HashMap<String, booth_cli::rekordbox::anlz::Analysis> {
    use booth_cli::rekordbox::master::Source;
    use rayon::prelude::*;
    use std::sync::atomic::AtomicUsize;

    let wanted: Vec<_> = collection
        .tracks
        .iter()
        .filter(|track| {
            track.source == Source::File || crate::missing::cloud_original(track).is_some()
        })
        .collect();
    let total = wanted.len();
    let done = AtomicUsize::new(0);
    let unreadable = AtomicUsize::new(0);
    let found: HashMap<String, booth_cli::rekordbox::anlz::Analysis> = wanted
        .par_iter()
        .filter_map(|track| {
            if reporter.cancelled() {
                return None;
            }
            let read = installation.analysis_files(track).and_then(|(dat, ext)| {
                let dat = std::fs::read(dat).ok()?;
                let ext = bring.phrases.then(|| std::fs::read(ext).ok()).flatten();
                match booth_cli::rekordbox::anlz::read_files(&dat, ext.as_deref()) {
                    Ok(analysis) => Some(analysis),
                    Err(e) => {
                        crate::debug!("rekordbox analysis for {}: {e:#}", track.path.display());
                        unreadable.fetch_add(1, Ordering::Relaxed);
                        None
                    }
                }
            });
            let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
            if finished.is_multiple_of(64) || finished == total {
                let _ = reporter.tx.send(Update::Progress { done: finished, total });
                (reporter.wake)();
            }
            read.map(|analysis| (track.id.clone(), analysis))
        })
        .collect();
    crate::info!(
        "rekordbox: read {} analysis files, {} would not read",
        found.len(),
        unreadable.load(Ordering::Relaxed)
    );
    found
}

/// What a file's own genre tag says, trimmed, or empty.
fn tagged_genre(path: &Path) -> String {
    booth_cli::tag::read_metadata(path)
        .ok()
        .and_then(|metadata| metadata.genre)
        .map(|genre| genre.trim().to_string())
        .unwrap_or_default()
}

/// Hear the genre of each track and nothing else, for **Guess genre**.
///
/// The model at `model` whatever the switch in Settings says: the switch is
/// whether an analysis listens for a genre, and this is somebody asking for
/// one. A decode and the model and nothing else measured or changed: 19.6 s
/// for a five-minute record here, the model's loading included.
fn guess_genres(tracks: &[(u32, PathBuf)], model: &Path, reporter: &Channel) -> anyhow::Result<()> {
    let Some(classifier) = load_genre_model(Some(model.to_path_buf()), reporter) else {
        return Ok(());
    };
    let reading = Reading::new(tracks.iter().map(|(_, path)| path.as_path()));
    side_by_side(tracks, reporter, |(id, path)| {
        let heard = decode_file(path).and_then(|audio| classifier.classify(&audio));
        match heard {
            Ok(styles) => {
                let heard = styles.into_iter().next().map(|s| (s.style.to_string(), s.confidence));
                let tagged = tagged_genre(path);
                let _ = reporter.tx.send(Update::GenreGuessed { id: *id, heard, tagged });
            }
            Err(e) => {
                let _ = reporter
                    .tx
                    .send(Update::Failed { path: path.clone(), message: format!("{e:#}") });
            }
        }
        reading.finished(std::iter::once(path.as_path()), reporter);
    });
    Ok(())
}

fn analyze_all(
    tracks: &[(u32, PathBuf)],
    drums: &std::collections::HashMap<u32, PathBuf>,
    genre: &config::Genre,
    octaves: &std::collections::HashMap<u32, String>,
    reporter: &Channel,
) -> anyhow::Result<()> {
    let drums_of = |id: &u32| drums.get(id).map(PathBuf::as_path);
    let reading = Reading::new(
        tracks.iter().flat_map(|(id, path)| std::iter::once(path.as_path()).chain(drums_of(id))),
    );
    // Once for the job rather than once per track: it is the same model for
    // every track, and a classifier can be asked from several threads at once.
    let classifier = genre_classifier(genre, reporter);

    // In parallel, because analysis is the slow part of adding a crate and it
    // is pure measurement — nothing here writes anything.
    side_by_side(tracks, reporter, |(id, path)| {
        let started = std::time::Instant::now();
        let kept = octaves.get(id).and_then(|kept| booth_cli::analysis::genre_tempo::called(kept));
        match analyze_file(
            *id,
            path,
            drums.get(id).map(PathBuf::as_path),
            classifier.as_ref(),
            kept,
        ) {
            Ok(analyzed) => {
                crate::debug!(
                    "listened to {} in {:.1}s",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    started.elapsed().as_secs_f32()
                );
                let _ = reporter.tx.send(Update::Analyzed(Box::new(analyzed)));
            }
            Err(e) => {
                let _ = reporter
                    .tx
                    .send(Update::Failed { path: path.clone(), message: format!("{e:#}") });
            }
        }
        reading.finished(std::iter::once(path.as_path()).chain(drums_of(id)), reporter);
    });
    Ok(())
}

/// Copy files into the library folder, one at a time.
///
/// The originals are left alone. Nothing here deletes or moves anything: a
/// person who pointed at a folder of borrowed music should get their music
/// back exactly as they lent it.
fn adopt(tracks: &[Adoptable], config: &Config, reporter: &Channel) -> anyhow::Result<()> {
    let total = tracks.len();
    for (done, track) in tracks.iter().enumerate() {
        if reporter.cancelled() {
            break;
        }
        crate::debug!("copying {} in", track.path.display());
        match config::copy_in(config, &track.artist, &track.path) {
            // The window logs this one with where it landed, so there is no
            // line here: two records of one copy is one too many.
            Ok(to) => {
                let _ = reporter.tx.send(Update::Adopted { id: track.id, to });
            }
            Err(e) => {
                let _ = reporter
                    .tx
                    .send(Update::Failed { path: track.path.clone(), message: format!("{e:#}") });
            }
        }
        let _ = reporter.tx.send(Update::Progress { done: done + 1, total });
        (reporter.wake)();
    }
    Ok(())
}

/// Bring each track to the level. See [`crate::level`].
///
/// Serially rather than in parallel: this decodes and re-encodes whole tracks,
/// so the disk is the limit rather than the cores, and a batch that saturates
/// both leaves nothing for the window to stay responsive with.
fn normalize(
    tracks: &[crate::level::Levelable],
    how: crate::config::Normalize,
    target: f64,
    reporter: &Channel,
) -> anyhow::Result<()> {
    let total = tracks.len();
    let mut short = 0;
    for (done, track) in tracks.iter().enumerate() {
        if reporter.cancelled() {
            break;
        }
        match crate::level::level(track, how, target) {
            Ok((outcome, short_db)) => {
                // Half a dB, because less than that is not a track anybody
                // would notice was quieter than the rest.
                short += usize::from(short_db >= 0.5);
                // Drawn here for the reason a separation's are: the files are
                // new, and a row should not lose its picture over it.
                if let crate::level::Outcome::Written(copies) = &outcome {
                    let rows = std::iter::once((track.id, vec![copies.path.clone()])).chain(
                        parts_of(&copies.stems).into_iter().map(|(role, sources)| {
                            (crate::library::companion_id(track.id, role), sources)
                        }),
                    );
                    for (id, sources) in rows {
                        draw_one(&Drawable { id, sources }, reporter);
                    }
                }
                let _ = reporter.tx.send(Update::Levelled { id: track.id, outcome });
            }
            Err(e) => {
                let _ = reporter
                    .tx
                    .send(Update::Failed { path: track.path.clone(), message: format!("{e:#}") });
            }
        }
        let _ = reporter.tx.send(Update::Progress { done: done + 1, total });
        (reporter.wake)();
    }
    // Said, because a track left quieter than the one beside it otherwise
    // reads as the button not having worked.
    if short > 0 {
        let _ = reporter.tx.send(Update::Line(format!(
            "{} stayed quieter than {}: the peaks leave no more room",
            crate::library::plural(short, "track"),
            crate::config::level_text(target)
        )));
    }
    Ok(())
}

/// Re-encode a file into something the hardware opens, beside the original.
///
/// FLAC, always. The sources worth converting are a lossless format nothing
/// opens or a float WAV, and both deserve a lossless destination — re-encoding
/// somebody's master to MP3 to get it onto a stick is a decision they should
/// make deliberately rather than have made for them by a warning dialog.
///
/// The original is never touched. What comes back is a second file, and the
/// collection is repointed at it; if the conversion turns out to be wrong, the
/// thing it was made from is still there.
fn convert(tracks: &[Convertible], reporter: &Channel) -> anyhow::Result<()> {
    use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};

    let total = tracks.len();
    for (done, track) in tracks.iter().enumerate() {
        if reporter.cancelled() {
            break;
        }
        let result = (|| -> anyhow::Result<(PathBuf, u32)> {
            let audio = decode_file(&track.path)?;
            // Above every player's ceiling, brought down to half or a quarter
            // of its rate. Through rubato, and into a new file: the original
            // stays where it was.
            let audio = match booth_cli::compat::library_rate(audio.sample_rate) {
                Some(rate) => {
                    crate::info!(
                        "resampling {} from {} Hz to {rate} Hz",
                        track.path.display(),
                        audio.sample_rate
                    );
                    booth_cli::audio::resample::for_library(&audio, rate)?
                }
                None => audio,
            };
            let to = unused_path(&track.path.with_extension("flac"));
            crate::info!("converting {} to {}", track.path.display(), to.display());
            let options =
                EncodeOptions { bit_depth: flac_depth(&track.path), ..Default::default() };
            write_file(&to, &audio, Codec::Flac, &options)?;

            // The names come with it. A converted file that arrives untitled
            // would look like a different record sitting next to the original.
            let metadata = booth_cli::tag::read_metadata(&track.path).unwrap_or_default();
            let _ = booth_cli::tag::write_tags(
                &to,
                &metadata,
                booth_cli::tag::OnExisting::Overwrite,
                None,
            );
            Ok((to, audio.sample_rate))
        })();

        match result {
            Ok((to, rate)) => {
                let _ = reporter.tx.send(Update::Converted { id: track.id, to, rate });
            }
            Err(e) => {
                let _ = reporter
                    .tx
                    .send(Update::Failed { path: track.path.clone(), message: format!("{e:#}") });
            }
        }
        let _ = reporter.tx.send(Update::Progress { done: done + 1, total });
        (reporter.wake)();
    }
    Ok(())
}

/// How many bits a conversion keeps.
///
/// 24 from anything that was not lossy: a float WAV, whose fix has always
/// said 24-bit FLAC, and a hi-res file brought down to a rate a player takes.
/// Both were written at 16 until now. 16 from a lossy file, with dither, whose
/// decode has nothing below its own noise for the other eight to hold, and
/// whose FLAC would otherwise be half as large again for it.
fn flac_depth(source: &Path) -> u16 {
    let extension = source.extension().and_then(|e| e.to_str()).unwrap_or_default();
    match extension.to_ascii_lowercase().as_str() {
        "ogg" | "oga" | "opus" | "wma" | "mp3" => 16,
        _ => 24,
    }
}

/// A path nothing is using yet, so a conversion never lands on top of a file
/// that is already there.
pub(crate) fn unused_path(wanted: &Path) -> PathBuf {
    if !wanted.exists() {
        return wanted.to_path_buf();
    }
    let stem = wanted.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let extension =
        wanted.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let parent = wanted.parent().unwrap_or(Path::new("."));
    for n in 2..1_000 {
        let candidate = parent.join(format!("{stem} ({n}).{extension}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    wanted.to_path_buf()
}

/// Write the collection's names back into the files' own tags.
///
/// Whether an existing value is replaced or left alone is decided by the caller
/// and carried on each job: pressing the button in the inspector is an explicit
/// instruction and overwrites, while the automatic write-back behind a
/// fingerprint lookup only fills in blanks.
///
/// Several files at a time, and never one file twice at once: a track's names
/// and its genre are asked for separately and can be in the same batch, and
/// two writes to one file would leave whichever finished last, or neither.
fn retag(tracks: &[Retag], reporter: &Channel) -> anyhow::Result<()> {
    let mut files: Vec<Vec<&Retag>> = Vec::new();
    let mut at: HashMap<&Path, usize> = HashMap::new();
    for track in tracks {
        let at = *at.entry(track.path.as_path()).or_insert(files.len());
        match files.get_mut(at) {
            Some(file) => file.push(track),
            None => files.push(vec![track]),
        }
    }
    side_by_side(&files, reporter, |file| {
        for track in file {
            retag_one(track, reporter);
        }
    });
    Ok(())
}

fn retag_one(track: &Retag, reporter: &Channel) {
    let metadata = booth_cli::tag::Metadata {
        title: non_empty(&track.title),
        artist: non_empty(&track.artist),
        album: non_empty(&track.album),
        date: track.date.clone(),
        genre: track.genre.clone(),
        ..Default::default()
    };
    match booth_cli::tag::write_tags(&track.path, &metadata, track.on_existing, None) {
        Ok(outcome) => {
            say_what_it_says(track.id, &track.path, reporter);
            let fields: Vec<&str> = outcome.written.iter().map(|field| field.label()).collect();
            let _ = reporter.tx.send(Update::Line(format!(
                "{}: {}",
                track.path.file_name().unwrap_or_default().to_string_lossy(),
                match fields.is_empty() {
                    true => "already tagged that way".to_string(),
                    false => format!("wrote {}", fields.join(", ")),
                }
            )));
        }
        Err(e) => {
            let _ = reporter
                .tx
                .send(Update::Failed { path: track.path.clone(), message: format!("{e:#}") });
        }
    }
}

fn non_empty(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// A reporter that counts the batch itself, over a command that only knows
/// about the one file it was given.
///
/// Stem separation runs a track at a time so that a finished kit is usable
/// immediately, which means the command underneath is started once per track
/// and reports `1/1` every time. That is worse than no count at all: it looks
/// like the work restarts. So its own batch events are dropped and the count
/// comes from out here, where the length of the run is known.
struct Batch<'a> {
    inner: &'a Channel,
    done: std::sync::atomic::AtomicUsize,
    total: usize,
}

impl Batch<'_> {
    /// Show the count before the track begins, rather than after it ends: on a
    /// job of minutes a track, a counter that only moves on completion spends
    /// most of its life a track behind.
    fn starting(&self) {
        let done = self.done.load(Ordering::Relaxed);
        let _ = self.inner.tx.send(Update::Progress { done, total: self.total });
        (self.inner.wake)();
    }

    fn finished_one(&self) {
        self.done.fetch_add(1, Ordering::Relaxed);
    }
}

impl Reporter for Batch<'_> {
    fn event(&self, event: Event) {
        match event {
            // The command's own idea of the batch, which is one file long.
            Event::Started { .. } | Event::Progress { .. } | Event::Finished { .. } => {}
            other => self.inner.event(other),
        }
    }

    fn cancelled(&self) -> bool {
        self.inner.cancelled()
    }
}

/// The engine's stem settings as the window asks for them.
///
/// Overwrites what is already there, which is what a window asking for this
/// means. The engine refuses by default and tells a command-line caller to
/// pass `--force`, which is right for a script that might be about to spend an
/// afternoon re-making files somebody wanted kept — but here the button says
/// "Render stems again", and the track it is pressed on is one the window has
/// already decided needs them. Refusing at that point is a button that does
/// nothing and an error naming a flag there is nowhere to pass.
fn stems_args(
    backend: Backend,
    program: Option<PathBuf>,
    quality: booth_cli::cli::StemQuality,
) -> StemsArgs {
    let mut args = StemsArgs::defaults();
    args.backend = backend;
    args.roformer.roformer_bin = program;
    args.quality = quality;
    args.force = true;
    args
}

fn separate(
    tracks: &[(u32, PathBuf)],
    stems_in: &crate::config::StemsLocation,
    mut args: StemsArgs,
    reporter: &Channel,
) -> anyhow::Result<()> {
    crate::info!(
        "separating with {}, writing {}{}",
        args.separator(),
        args.format.name(),
        match args.vbr() {
            Some(quality) => format!(" V{quality}"),
            None => format!(" {} kbps", args.bitrate),
        }
    );

    // One file at a time, so that a kit becomes available as soon as it is
    // rendered rather than at the end of the batch: a DJ waiting on stems for
    // one record should get that record back, not a progress bar.
    //
    // The count is kept here rather than left to the command, which is handed
    // one file at a time and would report 1/1 over and over. `Batch` hides the
    // command's own counting for the same reason, and lets its per-file
    // percentage through, which is the part worth seeing on a job this long.
    let batch = Batch {
        inner: reporter,
        done: std::sync::atomic::AtomicUsize::new(0),
        total: tracks.len(),
    };
    for (id, path) in tracks {
        if reporter.cancelled() {
            break;
        }
        batch.starting();
        args.input = InputArgs { inputs: vec![path.clone()], recursive: false };
        args.out_dir = stems_in.for_source(path);
        crate::info!(
            "separating {} into {}",
            path.file_name().unwrap_or_default().to_string_lossy(),
            args.out_dir.display()
        );
        if let Err(e) = std::fs::create_dir_all(&args.out_dir) {
            let _ = reporter.tx.send(Update::Failed {
                path: path.clone(),
                message: format!("cannot write to {}: {e}", args.out_dir.display()),
            });
            continue;
        }
        let began = std::time::Instant::now();
        match booth_cli::commands::stems_files(&args, std::slice::from_ref(path), &batch) {
            Ok(()) => {
                // Read before the drawing below, so what is reported is the
                // separation and not the separation plus three decodes.
                let took_secs = began.elapsed().as_secs_f32();
                let kit = just_rendered(stems_in, path, args.format.codec().extension());
                crate::debug!(
                    "stems for #{id}: vocals {}, melody {}, drums {}",
                    kit.vocals.is_some(),
                    kit.melody.is_some(),
                    kit.drums.is_some()
                );
                // The pictures, here, while this track's stems are the most
                // recent thing that happened — not as a job queued behind the
                // rest of the batch.
                //
                // A kit rendered first in a queue of ten used to wait for the
                // other nine to separate before anything could draw it, which
                // is tens of minutes of a stem row that plays and shows
                // nothing. Drawn here it costs a decode of three files that
                // were written a second ago, against the minutes of separation
                // that just produced them.
                for (role, sources) in parts_of(&kit) {
                    draw_one(
                        &Drawable { id: crate::library::companion_id(*id, role), sources },
                        reporter,
                    );
                }
                let _ = reporter.tx.send(Update::Separated { id: *id, kit, took_secs });
            }
            Err(e) => {
                let _ = reporter
                    .tx
                    .send(Update::Failed { path: path.clone(), message: format!("{e:#}") });
            }
        }
        batch.finished_one();
        (reporter.wake)();
    }
    Ok(())
}

/// Ask a lyrics server about each track, and say what its answer is worth.
///
/// Several tracks at a time, with the requests spaced out across all of them
/// like those to the other services this talks to, so a server that takes ten
/// seconds to answer holds up one track rather than the batch. LRCLIB costs
/// nothing and asks only that clients identify themselves, which is the
/// kind of service it is worth being careful with.
///
/// A miss is not a failure. Most of a crate of white labels will not be in any
/// lyrics database, so a track nothing is known about reports a verdict of
/// `No` and the ordinary path — separate, listen — carries on from there.
///
/// Every track asked about is answered for, including the misses and the ones
/// the service could not be reached about. The window holds a track's
/// recogniser pass back while this is outstanding, so a track that went
/// unanswered would be one whose words were never read at all.
///
/// `servers` are asked in order, each lookup going on to the next only when
/// one fails, and a server that fails [`lyrics::GIVE_UP_AFTER`] lookups in a
/// row is not asked again in this batch. Once none is left, the rest of the
/// tracks are answered at once with nothing, which is what a failure would
/// have answered them with after a dozen requests each.
fn look_up_words(tracks: &[Askable], servers: &[String], reporter: &Channel) -> anyhow::Result<()> {
    use booth_cli::tag::lyrics;
    use rayon::prelude::*;

    /// Nothing came back for this track, which is an answer like any other.
    fn nothing(track: &Askable, batch: &Batch, reporter: &Channel) {
        let _ = reporter.tx.send(Update::WordsLookedUp {
            id: track.id,
            found: Box::default(),
            verdict: lyrics::Verdict::No,
            then: track.then.clone(),
        });
        batch.finished_one();
        (reporter.wake)();
    }

    let client = lyrics::Client::asking(servers, lyrics::DEFAULT_MIN_INTERVAL);
    // How many servers have been said to be given up on.
    let given_up = std::sync::Mutex::new(0);
    let batch = Batch {
        inner: reporter,
        done: std::sync::atomic::AtomicUsize::new(0),
        total: tracks.len(),
    };
    tracks.par_iter().with_max_len(1).for_each(|track| {
        if reporter.cancelled() {
            return;
        }
        batch.starting();
        if client.given_up() {
            nothing(track, &batch, reporter);
            return;
        }
        let looked = client.lookup(&track.artist, &track.title, Some(track.duration_secs));
        // Said once, when it happens, rather than as a warning for every
        // track after it.
        let mut said = given_up.lock().unwrap_or_else(|e| e.into_inner());
        let gone = client.given_up_on();
        for server in gone.iter().skip(*said) {
            let still = servers.iter().find(|s| !gone.contains(&s.as_str()));
            match still {
                Some(next) => crate::warn!(
                    "{server} failed {} lookups in a row; asking {next} for the rest of this batch",
                    lyrics::GIVE_UP_AFTER
                ),
                None => crate::warn!(
                    "{server} failed {} lookups in a row, so the rest of this batch is not being \
                     asked about: try again later",
                    lyrics::GIVE_UP_AFTER
                ),
            }
        }
        // Never back down: a lookup already under way can still be answered
        // after the server was given up on, and it is not news twice.
        *said = gone.len().max(*said);
        drop(said);
        let found = match looked {
            Ok(Some(found)) => found,
            Ok(None) => {
                crate::debug!("#{}: no lyrics for {} — {}", track.id, track.artist, track.title);
                nothing(track, &batch, reporter);
                return;
            }
            // A service being down is not a reason to stop: every track after
            // this one still has a stem that can be listened to.
            Err(e) => {
                crate::warn!("#{}: could not look up the words: {e:#}", track.id);
                nothing(track, &batch, reporter);
                return;
            }
        };
        let heard = crate::library::transcript(&track.heard);
        let verdict = lyrics::verdict(&found, &heard, track.identified_surely, track.duration_secs);
        crate::info!(
            "#{}: {} — {} says {:?}{}",
            track.id,
            track.artist,
            track.title,
            verdict,
            match found.instrumental {
                true => " (an instrumental)",
                false => "",
            }
        );
        let _ = reporter.tx.send(Update::WordsLookedUp {
            id: track.id,
            found: Box::new(found),
            verdict,
            then: track.then.clone(),
        });
        batch.finished_one();
        (reporter.wake)();
    });
    Ok(())
}

/// Read the words off each track's vocal stem.
///
/// One at a time, with a scratch directory each that is cleaned up either way:
/// the recogniser writes a converted copy of the audio next to its transcript,
/// and a job that leaves a wav per track behind in the temp directory is a job
/// that fills a disk over a library.
fn transcribe(
    tracks: &[Transcribable],
    whisper: &crate::config::Whisper,
    reporter: &Channel,
) -> anyhow::Result<()> {
    let batch = Batch {
        inner: reporter,
        done: std::sync::atomic::AtomicUsize::new(0),
        total: tracks.len(),
    };
    for track in tracks {
        if reporter.cancelled() {
            break;
        }
        batch.starting();

        let work = std::env::temp_dir().join(format!("booth-words-{}", track.id));
        let _ = std::fs::remove_dir_all(&work);
        let config = whisper.to_cli(work.clone());
        crate::info!(
            "reading the words off {}",
            track.mix.file_name().unwrap_or_default().to_string_lossy()
        );

        let outcome = hear(track, &config, &|percent| {
            let _ = reporter.tx.send(Update::Step { percent });
            (reporter.wake)();
        });
        let _ = std::fs::remove_dir_all(&work);

        match outcome {
            Ok((transcript, sounds)) => {
                crate::debug!(
                    "#{}: {}, hook {:?}",
                    track.id,
                    crate::library::plural(transcript.lines.len(), "line"),
                    transcript.hook().map(|refrain| refrain.text)
                );
                let lyrics = crate::library::lyrics_from(&transcript);
                let _ = reporter.tx.send(Update::Transcribed {
                    id: track.id,
                    lyrics,
                    confidence: transcript.confidence,
                    language: transcript.language.clone(),
                    sounds,
                    words: transcript.words,
                });
            }
            Err(e) => {
                let _ = reporter
                    .tx
                    .send(Update::Failed { path: track.mix.clone(), message: format!("{e:#}") });
            }
        }
        batch.finished_one();
        (reporter.wake)();
    }
    Ok(())
}

/// How far a stem's length may be from its record's and still be its stem.
///
/// The stem is the record with the band taken out, so it is the record's
/// length to within an encoder's padding — an mp3's delay and padding come to
/// about fifty milliseconds. Seconds off is another file: a kit rendered from
/// an earlier edit, a file renamed over another's. Stretches measured on that
/// would cut the record in the wrong places, so the stem is read on its own
/// instead, as it used to be.
const STEM_SLACK_SECS: f64 = 2.0;

/// Read the words off one track: the record where its stem is singing, or the
/// stem on its own where the record cannot be read or is not the stem's.
///
/// With where the stem is singing, measured while it is decoded: the words
/// are placed against that measurement, and so — see
/// [`crate::library::Track::sounds`] — are the cues.
fn hear(
    track: &Transcribable,
    config: &booth_cli::transcribe::whisper::Config,
    on_progress: &dyn Fn(u8),
) -> anyhow::Result<(booth_cli::transcribe::Transcript, Vec<(u32, u32)>)> {
    use anyhow::Context as _;
    use booth_cli::audio::decode::decode_file;
    use booth_cli::transcribe::whisper::{self, Handed};

    let stem = decode_file(&track.vocals)
        .with_context(|| format!("reading {}", track.vocals.display()))?;
    let sounds = booth_cli::transcribe::align::sounds(&stem);
    let mix = match decode_file(&track.mix) {
        Ok(mix) => mix,
        Err(e) => {
            crate::warn!(
                "#{}: the record could not be read ({e:#}), so the words are read off the stem",
                track.id
            );
            let transcript = whisper::transcribe_audio(&stem, config, on_progress)?;
            return Ok((transcript, sounds));
        }
    };
    let apart = (mix.duration_secs() - stem.duration_secs()).abs();
    if apart > STEM_SLACK_SECS {
        crate::warn!(
            "#{}: the stem is {apart:.1} s off the record's length, so it is not this record's \
             to cut by; the words are read off the stem",
            track.id
        );
        let transcript = whisper::transcribe_audio(&stem, config, on_progress)?;
        return Ok((transcript, sounds));
    }
    let heard = whisper::transcribe_mix(&mix, &stem, config, on_progress)?;
    match &heard.handed {
        Handed::Nothing => crate::debug!("#{}: nothing is sung on the stem", track.id),
        Handed::WholeStem => crate::info!(
            "#{}: the stem has singing nowhere the detector could place, so it was read whole",
            track.id
        ),
        Handed::Stretches { stretches, share } => crate::info!(
            "#{}: read {:.0}% of the record, in {}",
            track.id,
            share * 100.0,
            crate::library::plural(stretches.len(), "stretch")
        ),
    }
    Ok((heard.transcript, sounds))
}

/// Measure each track's grid again, and report only that.
///
/// Serially rather than in parallel like [`analyze_all`]: this is reached by a
/// press on one track that is being looked at, not by adding a crate, so there
/// is nothing to spread across cores and a decode per core of nothing is worse
/// than a decode of one.
fn regrid_all(
    tracks: &[(u32, PathBuf)],
    octaves: &std::collections::HashMap<u32, String>,
    reporter: &Channel,
) -> anyhow::Result<()> {
    let total = tracks.len();
    for (done, (id, path)) in tracks.iter().enumerate() {
        if reporter.cancelled() {
            break;
        }
        // Without the genre: this keeps only the tempo and the beats, so
        // hearing what kind of record it is would be thirteen seconds for
        // nothing. The octave the genre gave them last time is kept.
        let kept = octaves.get(id).and_then(|kept| booth_cli::analysis::genre_tempo::called(kept));
        match analyze_file(*id, path, None, None, kept) {
            Ok(measured) => {
                crate::debug!(
                    "re-measured #{id}: {:.2} BPM, {} beats",
                    measured.bpm,
                    measured.beats
                );
                let _ = reporter.tx.send(Update::Regridded {
                    id: *id,
                    bpm: measured.bpm,
                    grid_confidence: measured.grid_confidence,
                    has_grid: measured.has_grid,
                    beats: measured.beats,
                    beat_ms: measured.beat_ms,
                });
            }
            Err(e) => {
                let _ = reporter
                    .tx
                    .send(Update::Failed { path: path.clone(), message: format!("{e:#}") });
            }
        }
        let _ = reporter.tx.send(Update::Progress { done: done + 1, total });
        (reporter.wake)();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Outcome;
    use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
    use booth_cli::audio::Audio;

    #[test]
    fn rendering_stems_again_overwrites_the_kit_that_is_already_there() {
        // The button says "Render stems again". Before this it ran, found the
        // files it was about to write, and failed with "already exists; pass
        // --force to overwrite" — a flag with nowhere to pass it from a
        // window, so re-rendering a kit was not possible at all.
        let args = stems_args(Backend::Demucs, None, booth_cli::cli::StemQuality::High);
        assert!(args.force, "a re-render would refuse itself");
    }

    #[test]
    fn the_separator_named_in_settings_is_the_one_a_job_runs() {
        let named = Some(PathBuf::from("/opt/mlx-audio-separator"));
        let args =
            stems_args(Backend::Roformer, named.clone(), booth_cli::cli::StemQuality::Standard);
        assert_eq!(args.roformer.roformer_bin, named);
    }

    #[test]
    fn the_command_line_keeps_refusing_by_default() {
        // The guard is still right where it is: a script told to separate a
        // directory should not quietly spend an afternoon replacing stems
        // somebody wanted kept.
        assert!(!StemsArgs::defaults().force);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("booth-job-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A file with kicks on the beat, which is the least the analysers can work
    /// with: a bare tone has no onsets, and the tempo detector is right to
    /// refuse it rather than invent a grid.
    fn write_beats(path: &Path, bpm: f64, bars: usize) {
        let rate = 44_100usize;
        let period = 60.0 / bpm;
        let beats = bars * 4;
        let lead_in = rate / 2;
        let frames = lead_in + (rate as f64 * period * beats as f64) as usize + rate;
        let mut plane = vec![0.0f32; frames];
        for beat in 0..beats {
            let start = lead_in + (rate as f64 * period * beat as f64) as usize;
            let (hz, gain) = if beat % 4 == 0 { (55.0, 1.0) } else { (150.0, 0.5) };
            for i in 0..rate / 8 {
                let Some(sample) = plane.get_mut(start + i) else { break };
                let t = i as f32 / rate as f32;
                *sample += gain * (-30.0 * t).exp() * (std::f32::consts::TAU * hz * t).sin();
            }
        }
        let audio = Audio::new(rate as u32, vec![plane.clone(), plane]).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_file(path, &audio, Codec::Wav, &EncodeOptions::default()).unwrap();
    }

    /// A tone, for when what matters is which file the audio came from rather
    /// than what is in it.
    fn write_tone(path: &Path, hz: f32, gain: f32) {
        write_tone_as(path, hz, gain, Codec::Wav);
    }

    /// The same tone in a chosen format, for the tests that are about what a
    /// format can carry rather than about the audio.
    fn write_tone_as(path: &Path, hz: f32, gain: f32, codec: Codec) {
        let rate = 44_100usize;
        let plane: Vec<f32> = (0..rate)
            .map(|i| gain * (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin())
            .collect();
        let audio = Audio::new(rate as u32, vec![plane.clone(), plane]).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_file(path, &audio, codec, &EncodeOptions::default()).unwrap();
    }

    #[test]
    fn a_picture_is_of_the_files_it_was_given_and_not_of_a_track() {
        // What a stem companion needs: it carries its parent's path, so
        // anything that drew from that drew the whole mix under the acapella's
        // name.
        let dir = scratch("drawing");
        let bass = dir.join("bass.wav");
        let top = dir.join("top.wav");
        write_tone(&bass, 60.0, 0.8);
        write_tone(&top, 8_000.0, 0.8);

        let low = decode_sum(std::slice::from_ref(&bass)).unwrap();
        let high = decode_sum(std::slice::from_ref(&top)).unwrap();
        let both = decode_sum(&[bass.clone(), top.clone()]).unwrap();

        let bands = |audio: &Audio| {
            let drawn = booth_cli::export::waveform::analyze(audio).band_detail;
            // Three bytes a column — low, mid, high, as the format stores them.
            let at = drawn.len() / 2 / 3 * 3;
            (drawn[at], drawn[at + 1], drawn[at + 2])
        };

        let (only_bass, _, _) = bands(&low);
        let (_, _, top_high) = bands(&high);
        assert!(only_bass > 0, "a bass tone should have a low band");
        assert!(top_high > 0, "a treble tone should have a high band");

        // Summed, the picture has both in it — which is what an instrumental
        // is, and is not what either file alone looks like.
        let (mixed_low, _, mixed_high) = bands(&both);
        assert!(mixed_low > 0 && mixed_high > 0, "the sum lost a band: {:?}", bands(&both));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_finished_kit_names_a_picture_for_each_of_its_parts() {
        // Drawn as the kit lands, not queued behind the rest of the batch: a
        // kit rendered first in a queue of ten used to wait for the other nine
        // to separate before anything could draw it, which is tens of minutes
        // of a stem row that plays and shows nothing.
        let dir = scratch("parts");
        let kit = StemKit {
            vocals: Some(dir.join("v.mp3")),
            drums: Some(dir.join("d.mp3")),
            melody: Some(dir.join("m.mp3")),
        };

        let parts = parts_of(&kit);
        let roles: Vec<crate::library::Role> = parts.iter().map(|(role, _)| *role).collect();
        assert_eq!(roles, crate::library::Role::PARTS.to_vec());
        // Each from its own single file — a companion is one stem, never a sum.
        assert!(parts.iter().all(|(_, sources)| sources.len() == 1));
        assert_eq!(parts[0].1, vec![dir.join("v.mp3")]);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_half_rendered_kit_has_no_rows_to_draw() {
        // A companion row only exists once all three parts do, so there is
        // nothing for a picture to belong to.
        let kit = StemKit { vocals: Some(PathBuf::from("v.mp3")), ..StemKit::default() };
        assert!(parts_of(&kit).is_empty());
        assert!(parts_of(&StemKit::default()).is_empty());
    }

    #[test]
    fn drawing_nothing_is_an_error_rather_than_an_empty_picture() {
        // A companion whose kit has no such part has no sources, and a blank
        // picture would look exactly like a quiet one.
        assert!(decode_sum(&[]).is_err());
    }

    #[test]
    fn a_record_is_read_without_decoding_the_audio() {
        let dir = scratch("record");
        let path = dir.join("track.wav");
        write_beats(&path, 128.0, 4);

        let track = read_record(7, &path, true);
        assert_eq!(track.id, 7);
        assert_eq!(track.format, "wav");
        assert_eq!(track.title, "track", "the file name, until a tag says otherwise");
        assert!(track.bytes > 0);
        assert!(!track.analyzed, "reading a record is not analysing it");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_files_genre_tag_is_read_in_as_its_own_answer() {
        use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
        let dir = scratch("record-genre");
        let path = dir.join("tagged.flac");
        let plane: Vec<f32> = (0..44_100)
            .map(|i| 0.3 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 44_100.0).sin())
            .collect();
        let audio = booth_cli::audio::Audio::new(44_100, vec![plane.clone(), plane]).unwrap();
        write_file(&path, &audio, Codec::Flac, &EncodeOptions::default()).unwrap();
        booth_cli::tag::write_tags(
            &path,
            &booth_cli::tag::Metadata { genre: Some(" Tech House ".into()), ..Default::default() },
            booth_cli::tag::OnExisting::Overwrite,
            None,
        )
        .unwrap();

        // At import: the tag's word, marked as the tag's by a confidence of
        // zero, which is what tells the fold it is somebody's answer.
        let track = read_record(3, &path, false);
        assert_eq!(track.genre, "Tech House");
        assert_eq!(track.genre_confidence, 0.0, "a tag is not a measurement");

        // And alongside an analysis, so the fold need not open the file again.
        let analyzed = analyze_file(3, &path, None, None, None).unwrap();
        assert_eq!(analyzed.tagged_genre, "Tech House");
        assert!(analyzed.genre.is_empty(), "nothing was heard without a model");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A click on every beat at 174 for 24 seconds, as a FLAC at `path`.
    fn clicks_at_174(path: &Path) {
        use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
        let rate = 44_100usize;
        let mut plane = vec![0.0f32; rate * 24];
        let period = rate as f64 * 60.0 / 174.0;
        let mut at = rate as f64 / 2.0;
        while (at as usize) + rate / 8 < plane.len() {
            for i in 0..rate / 8 {
                let t = i as f32 / rate as f32;
                plane[at as usize + i] +=
                    0.8 * (-30.0 * t).exp() * (2.0 * std::f32::consts::PI * 150.0 * t).sin();
            }
            at += period;
        }
        let audio = booth_cli::audio::Audio::new(rate as u32, vec![plane.clone(), plane]).unwrap();
        write_file(path, &audio, Codec::Flac, &EncodeOptions::default()).unwrap();
    }

    #[test]
    fn a_files_genre_tag_puts_the_tempo_in_its_octave_without_the_model() {
        let dir = scratch("tagged-octave");
        let path = dir.join("clicks.flac");
        clicks_at_174(&path);
        booth_cli::tag::write_tags(
            &path,
            &booth_cli::tag::Metadata {
                genre: Some("Instrumental Hip-Hop".into()),
                ..Default::default()
            },
            booth_cli::tag::OnExisting::Overwrite,
            None,
        )
        .unwrap();
        let analyzed = analyze_file(3, &path, None, None, None).unwrap();
        assert!((analyzed.bpm - 87.0).abs() < 1.0, "found {:.2}", analyzed.bpm);
        assert_eq!(analyzed.tempo_octave, "hip-hop");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_measurement_without_the_model_keeps_the_octave_the_genre_gave() {
        let dir = scratch("kept-octave");
        let path = dir.join("clicks.flac");
        clicks_at_174(&path);

        let unheard = analyze_file(3, &path, None, None, None).unwrap();
        assert!((unheard.bpm - 174.0).abs() < 1.0, "found {:.2}", unheard.bpm);
        assert!(unheard.tempo_octave.is_empty());
        let hip_hop = booth_cli::analysis::genre_tempo::called("hip-hop");
        let kept = analyze_file(3, &path, None, None, hip_hop).unwrap();
        assert!((kept.bpm - 87.0).abs() < 1.0, "found {:.2}", kept.bpm);
        assert_eq!(kept.tempo_octave, "hip-hop", "and it is kept for the next time");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_float_wav_is_spotted_from_its_header() {
        let dir = scratch("float");
        let integer = dir.join("integer.wav");
        write_beats(&integer, 128.0, 1);
        assert!(!is_float_wav(&integer));

        // Hand-built, because the encoder here does not write float files —
        // they arrive from other people's exports, which is the whole problem.
        let float = dir.join("float.wav");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&40u32.to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&44_100u32.to_le_bytes());
        bytes.extend_from_slice(&352_800u32.to_le_bytes());
        bytes.extend_from_slice(&8u16.to_le_bytes());
        bytes.extend_from_slice(&32u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&[0; 4]);
        std::fs::write(&float, &bytes).unwrap();

        assert!(is_float_wav(&float));
        assert!(read_record(1, &float, false).float_samples);
        // And it is exactly the kind of thing the sidebar counts.
        assert!(read_record(1, &float, false).needs_attention().is_some());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_flac_is_never_a_float_wav() {
        let dir = scratch("not-wav");
        let path = dir.join("track.flac");
        write_beats(&dir.join("source.wav"), 128.0, 1);
        std::fs::copy(dir.join("source.wav"), &path).unwrap();
        // A .flac extension short-circuits before the header is even read.
        assert!(!is_float_wav(&path));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn analysis_produces_everything_a_row_needs() {
        let dir = scratch("analyze");
        let path = dir.join("track.wav");
        write_beats(&path, 128.0, 8);

        let analyzed = analyze_file(3, &path, None, None, None).unwrap();
        assert_eq!(analyzed.id, 3);
        assert!(analyzed.has_grid);
        assert!((analyzed.bpm - 128.0).abs() < 1.0, "{} BPM", analyzed.bpm);
        assert!(analyzed.beats > 0);
        assert!(analyzed.energy >= 1 && analyzed.energy <= 5);
        assert!(analyzed.loudness_lufs.is_some());
        assert_eq!(analyzed.sample_rate, 44_100);
        assert_eq!(analyzed.channels, 2);
        // The waveform is kept at the scrolling resolution rather than the
        // preview's fixed 1,200 columns, so that zooming in has something to
        // find: 150 columns a second, three bytes each.
        assert_eq!(analyzed.bands.len() % 3, 0);
        let columns = analyzed.bands.len() / 3;
        let expected = (analyzed.duration_secs * 150.0).round() as usize;
        assert!(
            columns.abs_diff(expected) <= 2,
            "{columns} columns for {:.2}s, expected about {expected}",
            analyzed.duration_secs
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[cfg(debug_assertions)]
    fn a_debug_build_explains_the_analysis_in_a_log_beside_the_track() {
        let dir = scratch("explained");
        let path = dir.join("track.wav");
        write_beats(&path, 128.0, 16);

        analyze_file(1, &path, None, None, None).unwrap();
        let log = std::fs::read_to_string(dir.join("track.wav.log"))
            .expect("no analysis log beside the track");
        assert!(log.starts_with("Analysis of track.wav\n"), "{log}");
        assert!(log.contains("<- the one"), "the downbeat is not explained:\n{log}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_track_with_the_same_name_in_another_format_has_its_own_log() {
        assert_eq!(
            explanation_path(Path::new("/music/Sirens.flac")),
            PathBuf::from("/music/Sirens.flac.log")
        );
        assert_ne!(
            explanation_path(Path::new("/music/Sirens.flac")),
            explanation_path(Path::new("/music/Sirens.mp3"))
        );
    }

    #[test]
    fn a_folder_that_cannot_be_written_to_costs_the_log_and_nothing_else() {
        let dir = scratch("unwritable");
        let path = dir.join("track.wav");
        write_beats(&path, 128.0, 8);
        let analysis = analysis::analyze(&decode_file(&path).unwrap());
        // A folder that is not there stands in for one that cannot be written:
        // either way the write fails, and the analysis is already done.
        let gone = dir.join("gone").join("track.wav");
        explain_beside(1, &gone, &analysis, &[], None);
        assert!(!explanation_path(&gone).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn phrases_are_placed_in_milliseconds_rather_than_beats() {
        let dir = scratch("phrases");
        let path = dir.join("track.wav");
        write_beats(&path, 128.0, 16);

        let analyzed = analyze_file(1, &path, None, None, None).unwrap();
        for phrase in &analyzed.phrases {
            assert!(phrase.end_ms >= phrase.start_ms, "{phrase:?}");
            assert!(
                (phrase.end_ms as f64) <= analyzed.duration_secs * 1000.0 + 1_000.0,
                "a phrase ran past the end of the track: {phrase:?}"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_drum_stem_that_will_not_decode_leaves_the_track_read_from_its_mix() {
        let dir = scratch("drums-unreadable");
        let path = dir.join("track.wav");
        write_beats(&path, 128.0, 16);
        let drums = dir.join("track (drums).mp3");
        std::fs::write(&drums, b"not really an mp3").unwrap();

        let with =
            analyze_file(1, &path, Some(&drums), None, None).expect("the stem failed the track");
        let without = analyze_file(1, &path, None, None, None).unwrap();
        assert_eq!(with.cues, without.cues);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_track_with_no_beat_reports_that_rather_than_guessing() {
        let dir = scratch("drone");
        let path = dir.join("drone.wav");
        let rate = 44_100;
        let samples: Vec<f32> = (0..rate * 8)
            .map(|i| 0.2 * (std::f32::consts::TAU * 220.0 * i as f32 / rate as f32).sin())
            .collect();
        let audio = Audio::new(rate as u32, vec![samples.clone(), samples]).unwrap();
        write_file(&path, &audio, Codec::Wav, &EncodeOptions::default()).unwrap();

        let analyzed = analyze_file(1, &path, None, None, None).unwrap();
        assert!(!analyzed.has_grid);
        assert_eq!(analyzed.beats, 0);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_stem_kit_is_found_by_looking_rather_than_by_remembering() {
        use crate::config::{StemsIn, StemsLocation};
        let dir = scratch("stems");
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let source = dir.join("Roll With The Punches.flac");
        let folder = StemsLocation { in_: StemsIn::Folder, folder: out.clone() };

        assert!(find_stems(&folder, &source).is_empty());

        for stem in ["vocals", "melody"] {
            std::fs::write(out.join(format!("Roll With The Punches-{stem}.wav")), b"").unwrap();
        }
        let kit = find_stems(&folder, &source);
        assert!(kit.vocals.is_some() && kit.melody.is_some());
        assert!(!kit.is_complete(), "two of three is not a kit");

        std::fs::write(out.join("Roll With The Punches-drums.wav"), b"").unwrap();
        assert!(find_stems(&folder, &source).is_complete());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn changing_where_stems_go_does_not_lose_the_ones_already_rendered() {
        use crate::config::{StemsIn, StemsLocation};
        let dir = scratch("stems-moved");
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let source = dir.join("Sirens.flac");
        for stem in ["vocals", "melody", "drums"] {
            std::fs::write(out.join(format!("Sirens-{stem}.mp3")), b"").unwrap();
        }

        // Rendered into the folder, then the setting changed to beside. A kit
        // is minutes of work; switching a preference must not appear to delete
        // one.
        let beside = StemsLocation { in_: StemsIn::Beside, folder: out.clone() };
        assert!(find_stems(&beside, &source).is_complete());

        // And the other way round: rendered beside a track, then the setting
        // changed to a folder that has never had anything put in it.
        let beside_source = dir.join("Vessel.flac");
        for stem in ["vocals", "melody", "drums"] {
            std::fs::write(dir.join(format!("Vessel-{stem}.mp3")), b"").unwrap();
        }
        let elsewhere = dir.join("far-away");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let folder = StemsLocation { in_: StemsIn::Folder, folder: elsewhere };
        assert!(find_stems(&folder, &beside_source).is_complete());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_import_reports_every_file_it_walked_to() {
        let dir = scratch("import");
        write_beats(&dir.join("a.wav"), 128.0, 1);
        write_beats(&dir.join("nested").join("b.wav"), 128.0, 1);

        let mut runner = Runner::start(
            Job::Import { paths: vec![dir.clone()], recursive: true },
            Arc::new(|| {}),
        );
        runner.join();

        let updates = runner.drain();
        let names: Vec<String> = updates
            .iter()
            .filter_map(|u| match u {
                Update::Imported(track) => {
                    Some(track.path.file_name()?.to_string_lossy().into_owned())
                }
                _ => None,
            })
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(matches!(updates.last(), Some(Update::Done(Ok(())))));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn files_picked_one_by_one_are_imported_without_the_rest_of_their_folder() {
        let dir = scratch("import-files");
        write_beats(&dir.join("picked.wav"), 128.0, 1);
        write_beats(&dir.join("also-picked.wav"), 128.0, 1);
        write_beats(&dir.join("left-alone.wav"), 128.0, 1);

        let mut runner = Runner::start(
            Job::Import {
                paths: vec![dir.join("picked.wav"), dir.join("also-picked.wav")],
                recursive: true,
            },
            Arc::new(|| {}),
        );
        runner.join();

        let mut names: Vec<String> = runner
            .drain()
            .iter()
            .filter_map(|u| match u {
                Update::Imported(track) => {
                    Some(track.path.file_name()?.to_string_lossy().into_owned())
                }
                _ => None,
            })
            .collect();
        names.sort();
        assert_eq!(names, ["also-picked.wav", "picked.wav"]);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_folder_an_import_was_pointed_at_is_nobodys_name() {
        // `scratch` hands back a folder with an ordinary name; a file directly
        // in it would otherwise be filed under it, as every untagged file in
        // a library folder called Booth was.
        let dir = scratch("import-root").join("Crates");
        write_beats(&dir.join("Marius.wav"), 128.0, 1);
        write_beats(&dir.join("Batu").join("Lithe.wav"), 128.0, 1);

        let mut runner = Runner::start(
            Job::Import { paths: vec![dir.clone()], recursive: true },
            Arc::new(|| {}),
        );
        runner.join();

        let artists: Vec<(String, String)> = runner
            .drain()
            .into_iter()
            .filter_map(|u| match u {
                Update::Imported(track) => Some((track.title.clone(), track.artist.clone())),
                _ => None,
            })
            .collect();
        assert!(artists.contains(&("Marius".into(), String::new())), "{artists:?}");
        assert!(artists.contains(&("Lithe".into(), "Batu".into())), "{artists:?}");

        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    /// A genre setting that is switched on and names a file that is not there.
    ///
    /// Not the default, and not merely switched on: with the setting empty,
    /// the environment and then the cache are looked in, and a developer's
    /// machine has the model in the cache — this repository's own hook puts
    /// it there — where CI does not. A test that ran the network here and not
    /// there would be timed by the machine it was on; one that names a
    /// missing file is the same everywhere, and exercises the note the job
    /// makes about a model it cannot load.
    fn no_genre_model() -> config::Genre {
        config::Genre { enabled: true, model: "/nowhere/no-such-model.onnx".into() }
    }

    /// The updates that are the job talking about the genre, as opposed to
    /// reporting a track.
    fn genre_notes(updates: &[Update]) -> Vec<String> {
        updates
            .iter()
            .filter_map(|u| match u {
                Update::Line(text) if text.to_lowercase().contains("genre") => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_genre_that_is_switched_off_is_not_looked_for() {
        // The same missing file as `no_genre_model`, with the switch off: the
        // note it would earn is not made, because the model was never asked
        // after. Off has to mean off, not "on, and quietly failing".
        let dir = scratch("analyze-genre-off");
        let a = dir.join("a.wav");
        write_beats(&a, 128.0, 4);

        let mut runner = Runner::start(
            Job::Analyze {
                tracks: vec![(1, a)],
                drums: Default::default(),
                genre: config::Genre { enabled: false, ..no_genre_model() },
                octaves: Default::default(),
            },
            Arc::new(|| {}),
        );
        runner.join();

        let updates = runner.drain();
        let notes = genre_notes(&updates);
        assert!(notes.is_empty(), "{notes:?}");
        assert!(updates.iter().any(|u| matches!(u, Update::Analyzed(a) if a.id == 1)));
        assert!(matches!(updates.last(), Some(Update::Done(Ok(())))));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Guess genre against the real model and a real record. Needs the
    /// model, and a record to hear:
    ///
    /// ```sh
    /// BOOTH_GENRE_MODEL=…/discogs-effnet-bsdynamic-1.onnx BOOTH_GENRE_SAMPLE=…/record.mp3 \
    ///     cargo test -p booth --lib guessing_a_real_record -- --ignored --nocapture
    /// ```
    #[test]
    fn a_drive_a_cdj_3000_played_hands_its_history_to_the_window_without_a_key() {
        use booth_cli::export::pdb::{Database, HistoryPlaylist, Track};
        let dir = std::env::temp_dir().join(format!("booth-job-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tracks = (1..=2)
            .map(|id| Track {
                id,
                title: format!("Track {id}"),
                file_path: format!("/Contents/track{id}.flac"),
                file_size: 100 + id,
                ..Track::default()
            })
            .collect();
        let history =
            vec![HistoryPlaylist { id: 1, name: "HISTORY 001".into(), track_ids: vec![2, 1] }];
        let at = dir.join(booth_cli::audit::LEGACY_PATH);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, Database { tracks, history, ..Default::default() }.to_bytes().unwrap())
            .unwrap();

        let (tx, rx) = channel();
        let reporter =
            Channel { tx, cancel: Arc::new(AtomicBool::new(false)), wake: Arc::new(|| {}) };
        read_history(
            &DriveHistory { root: dir.clone(), drive: "STICK".into(), key: None },
            &reporter,
        );
        drop(reporter);
        let _ = std::fs::remove_dir_all(&dir);

        let sessions: Vec<_> = rx
            .iter()
            .filter_map(|update| match update {
                Update::Played { drive, sessions, .. } => Some((drive, sessions)),
                _ => None,
            })
            .collect();
        assert_eq!(sessions.len(), 1, "one hand-off for the drive");
        let (drive, sessions) = &sessions[0];
        assert_eq!(drive, "STICK");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].numbered.as_deref(), Some("HISTORY 001"));
        let played: Vec<&str> = sessions[0].played.iter().map(|p| p.file_name.as_str()).collect();
        assert_eq!(played, ["track2.flac", "track1.flac"]);
    }

    #[test]
    fn finding_missing_files_looks_under_the_one_folder_and_nowhere_beside_it() {
        let dir = std::env::temp_dir().join(format!("booth-find-in-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (inside, beside) = (dir.join("drive/Music/Peverelist"), dir.join("elsewhere"));
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&beside).unwrap();
        std::fs::write(inside.join("Sirens.flac"), b"0123456789").unwrap();
        std::fs::write(inside.join("Somebody - New One.mp3"), b"new").unwrap();
        std::fs::write(beside.join("Other.flac"), b"other").unwrap();

        let mut library = crate::library::Library::new();
        let gone = library.add(Path::new("/old/Peverelist/Sirens.flac"));
        library.get_mut(gone).unwrap().bytes = 10;
        let queue = crate::missing::queue(
            &library,
            Path::new(""),
            &crate::missing::Here::default(),
            |_| false,
        );
        let (tx, rx) = channel();
        let reporter =
            Channel { tx, cancel: Arc::new(AtomicBool::new(false)), wake: Arc::new(|| {}) };
        run(
            Job::FindMissingIn {
                queue,
                folder: dir.join("drive"),
                known: crate::missing::known(&library),
                others: true,
            },
            &reporter,
        )
        .unwrap();
        drop(reporter);
        let _ = std::fs::remove_dir_all(&dir);

        let found = rx.iter().find_map(|update| match update {
            Update::FoundIn { finds, others, looked_at, .. } => Some((finds, others, looked_at)),
            _ => None,
        });
        let (finds, others, looked_at) = found.expect("a search says what it found");
        assert_eq!(looked_at, 2, "the folder beside it is not looked in");
        assert_eq!(finds.len(), 1);
        assert_eq!(finds[0].0, "/old/Peverelist/Sirens.flac");
        assert!(finds[0].1.sure, "the same name and size");
        assert_eq!(others, [inside.join("Somebody - New One.mp3")]);
    }

    #[test]
    fn a_retagged_and_renamed_copy_is_found_by_its_audio_and_weighed_over_ninety_nine_percent() {
        use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
        let dir = std::env::temp_dir().join(format!("booth-find-audio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("drive")).unwrap();
        let original = dir.join("Peverelist - Sirens.flac");
        let samples: Vec<f32> = (0..44_100)
            .map(|i| 0.4 * (std::f32::consts::TAU * 440.0 * i as f32 / 44_100.0).sin())
            .collect();
        let tone = booth_cli::audio::Audio::new(44_100, vec![samples.clone(), samples]).unwrap();
        write_file(&original, &tone, Codec::Flac, &EncodeOptions::default()).unwrap();
        let read = read_record(0, &original, true);

        // The copy that turns up: renamed by somebody's tagger, with the artist
        // and title written into it, so neither the name nor the size match.
        let copy = dir.join("drive/01 Peverelist - Sirens.flac");
        std::fs::copy(&original, &copy).unwrap();
        let tags = booth_cli::tag::Metadata {
            artist: Some("Peverelist".into()),
            title: Some("Sirens".into()),
            album: Some("Jarvik Mindstate, a much longer album name than before".into()),
            ..Default::default()
        };
        booth_cli::tag::write_tags(&copy, &tags, booth_cli::tag::OnExisting::Overwrite, None)
            .unwrap();
        std::fs::remove_file(&original).unwrap();

        let mut library = crate::library::Library::new();
        let id = library.add(&original);
        let track = library.get_mut(id).unwrap();
        (track.bytes, track.audio_hash) = (read.bytes, read.audio_hash.clone());
        (track.artist, track.title) = ("Peverelist".into(), "Sirens".into());
        let queue =
            crate::missing::queue(&library, Path::new(""), &crate::missing::Here::default(), |p| {
                p.exists()
            });
        let (tx, rx) = channel();
        let reporter =
            Channel { tx, cancel: Arc::new(AtomicBool::new(false)), wake: Arc::new(|| {}) };
        run(
            Job::FindMissingIn {
                queue,
                folder: dir.join("drive"),
                known: Vec::new(),
                others: false,
            },
            &reporter,
        )
        .unwrap();
        drop(reporter);
        let copied_bytes = std::fs::metadata(&copy).map(|m| m.len()).unwrap_or(0);
        let _ = std::fs::remove_dir_all(&dir);

        let finds = rx
            .iter()
            .find_map(|update| match update {
                Update::FoundIn { finds, .. } => Some(finds),
                _ => None,
            })
            .unwrap();
        assert_eq!(finds.len(), 1, "found by the artist and title in its name");
        let found = &finds[0].1;
        assert_ne!(copied_bytes, read.bytes, "the tags really did change the size");
        assert!(found.why.contains("the same audio"), "{}", found.why);
        assert!(found.confidence > 0.99, "{}", found.describe());
    }

    #[test]
    #[ignore = "needs the genre model and a record: BOOTH_GENRE_MODEL, BOOTH_GENRE_SAMPLE"]
    fn guessing_a_real_record_hears_a_genre_and_reads_the_files_tag() {
        let model = PathBuf::from(std::env::var("BOOTH_GENRE_MODEL").unwrap());
        let sample = PathBuf::from(std::env::var("BOOTH_GENRE_SAMPLE").unwrap());
        let (tx, rx) = channel();
        let reporter =
            Channel { tx, cancel: Arc::new(AtomicBool::new(false)), wake: Arc::new(|| {}) };
        let started = std::time::Instant::now();
        guess_genres(&[(7, sample.clone())], &model, &reporter).unwrap();
        drop(reporter);
        let took = started.elapsed();

        let guessed: Vec<_> = rx
            .iter()
            .filter_map(|update| match update {
                Update::GenreGuessed { id, heard, tagged } => Some((id, heard, tagged)),
                _ => None,
            })
            .collect();
        eprintln!("{} in {took:.1?}: {guessed:?}", sample.display());
        assert_eq!(guessed.len(), 1, "{guessed:?}");
        let (id, heard, tagged) = &guessed[0];
        assert_eq!(*id, 7);
        let (style, confidence) = heard.as_ref().expect("the model heard nothing");
        assert!(!style.is_empty() && *confidence > 0.0, "{style} {confidence}");
        assert_eq!(*tagged, tagged_genre(&sample));
    }

    /// A FLAC's rate and bit depth, out of its STREAMINFO block.
    fn flac_format(path: &Path) -> (u32, u32) {
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(&bytes[0..4], b"fLaC");
        let packed = u64::from_be_bytes(bytes[18..26].try_into().unwrap());
        ((packed >> 44) as u32, ((packed >> 36) & 0x1f) as u32 + 1)
    }

    #[test]
    fn a_conversion_lands_at_a_rate_and_depth_a_player_takes_with_its_names() {
        let scratch = std::env::temp_dir().join(format!("booth-convert-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch).unwrap();
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../proto/musicai/tests/fixtures/formats");
        let ogg = scratch.join("tones.ogg");
        std::fs::copy(fixtures.join("tones.ogg"), &ogg).unwrap();
        // Two seconds of a tone at 192 kHz, which no player loads.
        let hires = scratch.join("hires.wav");
        let tone: Vec<f32> = (0..384_000)
            .map(|i| 0.25 * (2.0 * std::f32::consts::PI * 1_000.0 * i as f32 / 192_000.0).sin())
            .collect();
        let audio = Audio::new(192_000, vec![tone.clone(), tone]).unwrap();
        write_file(
            &hires,
            &audio,
            Codec::Wav,
            &EncodeOptions { bit_depth: 24, ..Default::default() },
        )
        .unwrap();

        let (tx, rx) = channel();
        let reporter =
            Channel { tx, cancel: Arc::new(AtomicBool::new(false)), wake: Arc::new(|| {}) };
        let tracks = [Convertible { id: 1, path: ogg.clone() }, Convertible { id: 2, path: hires }];
        convert(&tracks, &reporter).unwrap();
        drop(reporter);
        let converted: Vec<(u32, PathBuf, u32)> = rx
            .iter()
            .filter_map(|update| match update {
                Update::Converted { id, to, rate } => Some((id, to, rate)),
                Update::Failed { message, .. } => panic!("{message}"),
                _ => None,
            })
            .collect();
        assert_eq!(converted.len(), 2, "{converted:?}");

        // The Ogg at its own rate, 16 bits being more than its decode holds,
        // and with the names it came with.
        let (_, from_ogg, rate) = &converted[0];
        assert_eq!(*rate, 44_100);
        assert_eq!(flac_format(from_ogg), (44_100, 16));
        let tags = booth_cli::tag::read_metadata(from_ogg).unwrap();
        assert_eq!(tags.title.as_deref(), Some("Two Tones"));
        assert_eq!(tags.artist.as_deref(), Some("Booth Test"));
        assert!(ogg.exists(), "the original stays where it was");

        // The 192 kHz file at half its rate, in 24 bits, and the same length.
        let (_, from_hires, rate) = &converted[1];
        assert_eq!(*rate, 96_000);
        assert_eq!(flac_format(from_hires), (96_000, 24));
        let back = booth_cli::audio::decode::decode_file(from_hires).unwrap();
        assert_eq!(back.frames(), 192_000);
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn a_float_wav_is_converted_to_the_24_bits_its_fix_promises() {
        assert_eq!(flac_depth(Path::new("/music/set.wav")), 24);
        assert_eq!(flac_depth(Path::new("/music/a.OGG")), 16);
        assert_eq!(flac_depth(Path::new("/music/a.wma")), 16);
    }

    #[test]
    fn the_work_in_front_of_somebody_has_a_queue_of_its_own() {
        let one = || Drawable { id: 1, sources: vec![PathBuf::from("/a.flac")] };
        let foreground = [
            Job::Decode { id: 1, sources: Vec::new() },
            Job::StemEnvelopes { id: 1, kit: StemKit::default() },
            Job::Regrid(vec![(1, PathBuf::from("/a.flac"))], Default::default()),
            Job::Draw(vec![one()]),
        ];
        for job in &foreground {
            assert_eq!(job.queue(), Queue::Foreground, "{}", job.name());
        }
        let long = [Job::Draw(vec![one(), one(), one()]), Job::Hash(Vec::new())];
        for job in &long {
            assert_eq!(job.queue(), Queue::Long, "{}", job.name());
        }
    }

    #[test]
    fn lyrics_and_genre_are_quick_work_and_stems_are_alone() {
        let quick = [
            Job::LookUpWords { tracks: Vec::new(), servers: Vec::new() },
            Job::GuessGenre { tracks: Vec::new(), model: PathBuf::new() },
            Job::StoreLookup { wanted: Vec::new(), country: String::new() },
            Job::Import { paths: Vec::new(), recursive: false },
            Job::Verify { tracks: Vec::new(), deep: false, library: PathBuf::new() },
        ];
        for job in &quick {
            assert_eq!(job.queue(), Queue::Quick, "{}", job.name());
        }
        let deep = Job::Verify { tracks: Vec::new(), deep: true, library: PathBuf::new() };
        assert_eq!(deep.queue(), Queue::Long, "reading every byte is long work");
        assert_eq!(separation("/music/a.flac").queue(), Queue::Stems);
        assert_eq!(Queue::Stems.workers(), 1);
        assert!(Queue::Quick.workers() > 1 && Queue::Long.workers() > 1);
        assert_eq!(Queue::BACKGROUND[0], Queue::Quick, "quick work is handed workers first");
    }

    fn separation(path: &str) -> Job {
        Job::Separate {
            tracks: vec![(1, PathBuf::from(path))],
            stems_in: crate::config::StemsLocation {
                in_: crate::config::StemsIn::Beside,
                folder: PathBuf::from("/stems"),
            },
            backend: Backend::Demucs,
            program: None,
            quality: booth_cli::cli::StemQuality::Standard,
        }
    }

    fn reading(path: &str) -> Job {
        Job::Hash(vec![(1, PathBuf::from(path))])
    }

    fn retagging(path: &str) -> Job {
        Job::Retag(vec![Retag {
            id: 1,
            path: PathBuf::from(path),
            artist: "Peverelist".into(),
            title: "Sirens".into(),
            album: String::new(),
            date: None,
            genre: None,
            on_existing: booth_cli::tag::OnExisting::Overwrite,
        }])
    }

    #[test]
    fn two_jobs_that_only_read_a_file_never_wait_for_each_other() {
        assert!(!reading("/music/a.flac").claims().clash(&reading("/music/a.flac").claims()));
    }

    #[test]
    fn tags_are_not_written_into_a_file_another_job_is_reading() {
        let retag = retagging("/music/a.flac").claims();
        assert!(retag.clash(&reading("/music/a.flac").claims()));
        assert!(reading("/music/a.flac").claims().clash(&retag), "either way round");
        assert!(!retag.clash(&reading("/music/b.flac").claims()), "another file is no matter");
    }

    #[test]
    fn a_drive_being_written_is_not_read_and_its_files_are_not_rewritten_meanwhile() {
        let sync = Job::Sync {
            args: Box::new(ExportArgs {
                drive: Some(PathBuf::from("/Volumes/USB")),
                ..ExportArgs::defaults()
            }),
            files: vec![PathBuf::from("/music/a.flac")],
            history: None,
        }
        .claims();
        let audit = Job::Audit { drive: PathBuf::from("/Volumes/USB"), key: None }.claims();
        assert!(sync.clash(&audit), "the drive is being written");
        assert!(sync.clash(&retagging("/music/a.flac").claims()), "a file it is copying");
        assert!(!sync.clash(&reading("/music/a.flac").claims()), "reading what it reads is fine");
        let other = Job::Audit { drive: PathBuf::from("/Volumes/USB2"), key: None }.claims();
        assert!(!sync.clash(&other), "another drive");
    }

    #[test]
    fn a_stem_being_rendered_is_not_read_by_an_analysis_that_listens_to_the_drums() {
        let analysis = Job::Analyze {
            tracks: vec![(1, PathBuf::from("/music/a.flac"))],
            drums: [(1, PathBuf::from("/music/a-drums.wav"))].into(),
            genre: Default::default(),
            octaves: Default::default(),
        };
        let render = separation("/music/a.flac").claims();
        assert!(render.clash(&analysis.claims()));
        assert!(!render.clash(&separation("/music/b.flac").claims()), "another track's kit");
    }

    /// The measurement behind a pool of threads per job, kept so it can be
    /// asked again: a quick job's parallel work, started while a long job's
    /// keeps every core busy, through the one pool every job used to share
    /// and through a pool each, the long one's threads giving way.
    ///
    /// On a 4-core container (2026-12-11), forty 50 ms tasks a core for the
    /// long job and one 5 ms task a core for the quick one: through the shared
    /// pool the quick job took 1.80 s, which is the long job running out
    /// first; through a pool each, 14–21 ms; with the long pool's threads
    /// niced as well, 9–11 ms.
    #[test]
    #[ignore = "a measurement: run on purpose with --nocapture"]
    fn quick_work_does_not_wait_for_long_work_to_run_out_of_tracks() {
        use rayon::prelude::*;
        use std::time::{Duration, Instant};
        fn spin(d: Duration) {
            let t = Instant::now();
            while t.elapsed() < d {
                std::hint::black_box(0);
            }
        }
        let cores = Queue::Quick.threads();
        let quick = |own: bool| {
            let long = std::thread::spawn(move || {
                let work = || {
                    (0..cores * 40).into_par_iter().for_each(|_| spin(Duration::from_millis(50)))
                };
                match own {
                    true => rayon::ThreadPoolBuilder::new()
                        .num_threads(cores)
                        .start_handler(|_| yield_to_quick_work())
                        .build()
                        .unwrap()
                        .install(work),
                    false => work(),
                }
            });
            std::thread::sleep(Duration::from_millis(200));
            let began = Instant::now();
            let work = || (0..cores).into_par_iter().for_each(|_| spin(Duration::from_millis(5)));
            match own {
                true => rayon::ThreadPoolBuilder::new()
                    .num_threads(cores)
                    .build()
                    .unwrap()
                    .install(work),
                false => work(),
            }
            let took = began.elapsed();
            long.join().unwrap();
            took
        };
        let shared = quick(false);
        let own = quick(true);
        println!(
            "{cores} cores: through one shared pool {shared:.1?}, through a pool each {own:.1?}"
        );
        assert!(own * 10 < shared);
    }

    #[test]
    fn a_genre_switched_on_with_nothing_to_hear_it_with_says_so_once() {
        // Both ways of coming to nothing: no model anywhere, and a model that
        // is named and will not load. Each is one note on the job, and neither
        // is a classifier.
        let (tx, rx) = channel();
        let reporter =
            Channel { tx, cancel: Arc::new(AtomicBool::new(false)), wake: Arc::new(|| {}) };

        assert!(load_genre_model(None, &reporter).is_none());
        assert!(load_genre_model(Some("/nowhere/no-such-model.onnx".into()), &reporter).is_none());
        drop(reporter);

        let notes = genre_notes(&rx.iter().collect::<Vec<_>>());
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(notes[0].contains("no model was found"), "{}", notes[0]);
        assert!(notes[0].contains("Settings"), "{}", notes[0]);
        assert!(notes[1].contains("could not be loaded"), "{}", notes[1]);
    }

    #[test]
    fn an_analysis_job_reports_one_result_per_track_and_finishes() {
        let dir = scratch("analyze-job");
        let a = dir.join("a.wav");
        let b = dir.join("b.wav");
        write_beats(&a, 128.0, 4);
        write_beats(&b, 140.0, 4);

        let mut runner = Runner::start(
            Job::Analyze {
                tracks: vec![(1, a), (2, b)],
                drums: Default::default(),
                genre: no_genre_model(),
                octaves: Default::default(),
            },
            Arc::new(|| {}),
        );
        runner.join();

        let updates = runner.drain();
        let mut ids: Vec<u32> = updates
            .iter()
            .filter_map(|u| match u {
                Update::Analyzed(analyzed) => Some(analyzed.id),
                _ => None,
            })
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, vec![1, 2]);
        assert!(matches!(updates.last(), Some(Update::Done(Ok(())))));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A reporter whose news can be read once the work under test is over.
    fn listening() -> (Channel, Receiver<Update>) {
        let (tx, rx) = channel();
        (Channel { tx, cancel: Arc::new(AtomicBool::new(false)), wake: Arc::new(|| {}) }, rx)
    }

    #[test]
    fn a_jobs_tracks_are_in_hand_together_and_each_is_counted_once() {
        let (reporter, rx) = listening();
        // Nobody gets past this until all four are there, so one at a time
        // would never finish.
        let all_here = std::sync::Barrier::new(4);
        let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
        pool.install(|| {
            side_by_side(&[1, 2, 3, 4], &reporter, |_| {
                all_here.wait();
            })
        });
        drop(reporter);
        let mut counts: Vec<usize> = rx
            .iter()
            .filter_map(|update| match update {
                Update::Progress { done, total: 4 } => Some(done),
                _ => None,
            })
            .collect();
        counts.sort_unstable();
        assert_eq!(counts, [1, 2, 3, 4]);
    }

    #[test]
    fn an_analysis_lets_go_of_each_track_and_its_drums_once_that_track_is_heard() {
        let dir = scratch("analyze-lets-go");
        let (a, b, drums) = (dir.join("a.wav"), dir.join("b.wav"), dir.join("a-drums.wav"));
        for path in [&a, &b, &drums] {
            write_beats(path, 128.0, 4);
        }
        let (reporter, rx) = listening();
        let tracks = [(1, a.clone()), (2, b.clone())];
        let stems = [(1, drums.clone())].into();
        analyze_all(&tracks, &stems, &no_genre_model(), &Default::default(), &reporter).unwrap();
        drop(reporter);

        let mut heard = Vec::new();
        let mut gone = Vec::new();
        for update in rx {
            match update {
                Update::Analyzed(analyzed) => heard.push(analyzed.path),
                Update::LetGo(paths) => {
                    assert!(heard.contains(&paths[0]), "let go of before the window was told");
                    gone.push(paths);
                }
                _ => {}
            }
        }
        gone.sort();
        assert_eq!(gone, [vec![a, drums], vec![b]]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_in_a_job_twice_is_held_until_the_second_reading_is_over() {
        let (reporter, rx) = listening();
        let path = Path::new("/music/a.flac");
        let reading = Reading::new([path, path].into_iter());
        reading.finished([path].into_iter(), &reporter);
        assert!(rx.try_recv().is_err(), "let go of while it was still to be read again");
        reading.finished([path].into_iter(), &reporter);
        assert!(matches!(rx.try_recv(), Ok(Update::LetGo(paths)) if paths == [path]));
    }

    #[test]
    fn names_and_a_genre_for_one_file_in_one_batch_both_land() {
        let dir = scratch("retag-twice");
        let audio = Audio { sample_rate: 44_100, planes: vec![vec![0.1; 44_100]; 2] };
        let mut tracks = Vec::new();
        for id in 0..8 {
            let path = dir.join(format!("{id}.flac"));
            write_file(&path, &audio, Codec::Flac, &EncodeOptions::default()).unwrap();
            let names = Retag {
                id,
                path: path.clone(),
                artist: "Overmono".into(),
                title: format!("Track {id}"),
                album: String::new(),
                date: None,
                genre: None,
                on_existing: booth_cli::tag::OnExisting::Overwrite,
            };
            let genre = Retag {
                artist: String::new(),
                title: String::new(),
                genre: Some("Breakbeat".into()),
                ..names.clone()
            };
            tracks.extend([names, genre]);
        }
        let mut runner = Runner::start(Job::Retag(tracks), Arc::new(|| {}));
        runner.join();
        assert!(!runner.drain().iter().any(|u| matches!(u, Update::Failed { .. })));
        for id in 0..8 {
            let said = booth_cli::tag::read_metadata(&dir.join(format!("{id}.flac"))).unwrap();
            assert_eq!(said.title, Some(format!("Track {id}")));
            assert_eq!(said.genre.as_deref(), Some("Breakbeat"));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Lyrics lookups against a server that takes three seconds an answer,
    /// which is what a busy one does: kept so it can be asked again. The
    /// requests start a second apart however many are waiting.
    #[test]
    #[ignore = "a measurement: run on purpose with --nocapture"]
    fn a_slow_lyrics_server_holds_up_a_track_and_not_the_batch() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut stream = stream;
                    let _ = stream.read(&mut [0u8; 4096]);
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    let _ = write!(
                        stream,
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                    );
                });
            }
        });
        let took = |threads: usize| {
            let tracks = (0..8)
                .map(|id| Askable {
                    id,
                    artist: "Nobody".into(),
                    title: format!("Track {id}"),
                    duration_secs: 0.0,
                    identified_surely: None,
                    heard: Vec::new(),
                    then: Then::Nothing,
                })
                .collect();
            let began = std::time::Instant::now();
            let job = Job::LookUpWords { tracks, servers: vec![base.clone()] };
            let mut runner = Runner::start_with(job, Arc::new(|| {}), threads);
            runner.join();
            let answered =
                runner.drain().iter().filter(|u| matches!(u, Update::WordsLookedUp { .. })).count();
            assert_eq!(answered, 8);
            began.elapsed()
        };
        let (one, four) = (took(1), took(LOOKUPS_AT_ONCE));
        println!("8 lookups, one at a time {one:.1?}, {LOOKUPS_AT_ONCE} at a time {four:.1?}");
        assert!(four * 2 < one);
    }

    #[test]
    fn a_kit_cut_again_is_the_new_one_and_not_the_normalized_copy_of_the_old() {
        // Both are there under one name: the mp3 the separator just wrote,
        // and the flac an earlier Normalize volume left. Looked for in the
        // usual order, the flac hides the stems somebody just waited for.
        let dir = scratch("cut-again");
        let track = dir.join("Sirens.flac");
        for name in ["Sirens-vocals.flac", "Sirens-vocals.mp3"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let stems_in = crate::config::StemsLocation {
            in_: crate::config::StemsIn::Beside,
            folder: dir.clone(),
        };
        let kit = just_rendered(&stems_in, &track, "mp3");
        assert_eq!(kit.vocals, Some(dir.join("Sirens-vocals.mp3")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn levelable(path: &Path) -> crate::level::Levelable {
        crate::level::Levelable {
            id: 1,
            path: path.to_path_buf(),
            stems: Default::default(),
            ours: None,
        }
    }

    #[test]
    fn levelling_off_touches_nothing_and_still_reports_the_track() {
        // Reachable only by a stale press, so what matters is that it is inert
        // rather than that it never runs: the same bytes, and an update that
        // says no file was written.
        let dir = scratch("level-off-job");
        let quiet = dir.join("quiet.wav");
        write_tone(&quiet, 440.0, 0.02);
        let was = std::fs::read(&quiet).unwrap();

        let mut runner = Runner::start(
            Job::Normalize {
                tracks: vec![levelable(&quiet)],
                how: crate::config::Normalize::Off,
                target: -18.0,
            },
            Arc::new(|| {}),
        );
        runner.join();

        let updates = runner.drain();
        assert!(updates
            .iter()
            .any(|u| matches!(u, Update::Levelled { id: 1, outcome: Outcome::Already })));
        assert!(!updates.iter().any(|u| matches!(u, Update::Failed { .. })));
        assert_eq!(std::fs::read(&quiet).unwrap(), was, "it rewrote the file anyway");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tagging_leaves_the_audio_alone_and_writes_the_gain_it_measured() {
        // The tag is read back out of the file's own bytes rather than from
        // the figure the job logged, because the figure being right and the
        // file carrying it are two different claims.
        let dir = scratch("level-tags-job");
        let quiet = dir.join("quiet.flac");
        write_tone_as(&quiet, 440.0, 0.02, Codec::Flac);
        let before = decode_file(&quiet).unwrap();

        let mut runner = Runner::start(
            Job::Normalize {
                tracks: vec![levelable(&quiet)],
                how: crate::config::Normalize::Tags,
                target: -18.0,
            },
            Arc::new(|| {}),
        );
        runner.join();

        let updates = runner.drain();
        assert!(
            updates
                .iter()
                .any(|u| matches!(u, Update::Levelled { id: 1, outcome: Outcome::Tagged })),
            "it reported a new file for a job that only writes tags"
        );
        assert!(!updates.iter().any(|u| matches!(u, Update::Failed { .. })), "it failed");

        let after = decode_file(&quiet).unwrap();
        assert_eq!(after.planes[0].len(), before.planes[0].len(), "the audio was re-encoded");

        // Vorbis comments are stored as plain `KEY=value`, so the written tag
        // is findable in the bytes without a tag reader.
        let bytes = std::fs::read(&quiet).unwrap();
        let key = b"REPLAYGAIN_TRACK_GAIN=";
        let at = bytes
            .windows(key.len())
            .position(|w| w == key)
            .unwrap_or_else(|| panic!("no track gain was written"));
        let value = String::from_utf8_lossy(&bytes[at + key.len()..at + key.len() + 8]);
        let gain: f64 = value
            .split_whitespace()
            .next()
            .and_then(|db| db.parse().ok())
            .unwrap_or_else(|| panic!("the gain is not a number: {value}"));
        // Measured, not reasoned: this tone comes out at +16.66 dB against the
        // -18 LUFS reference. The window is wide because the figure is the
        // measurer's and would move if it changed; the sign is the claim.
        assert!(gain > 10.0, "a tone this quiet should be lifted well clear of 0: {gain}");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tagging_a_wav_says_so_rather_than_reporting_a_track_it_did_not_tag() {
        // There is no standard ReplayGain tag for wav, and a library full of
        // them is the normal case. Asked anyway, the job fails that file with
        // the reason — which is how the window comes to show it.
        let dir = scratch("level-tags-wav");
        let quiet = dir.join("quiet.wav");
        write_tone(&quiet, 440.0, 0.02);

        let mut runner = Runner::start(
            Job::Normalize {
                tracks: vec![levelable(&quiet)],
                how: crate::config::Normalize::Tags,
                target: -18.0,
            },
            Arc::new(|| {}),
        );
        runner.join();

        let updates = runner.drain();
        assert!(!updates.iter().any(|u| matches!(u, Update::Levelled { .. })), "it claimed a tag");
        let said = updates
            .iter()
            .find_map(|u| match u {
                Update::Failed { message, .. } => Some(message.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("it neither tagged the file nor said why not"));
        assert!(said.contains("wav"), "the reason does not name the format: {said}");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn re_encoding_writes_a_new_file_at_the_target_and_leaves_the_old_one() {
        // The target is what a player hears, so the measurement has to land on
        // it.
        let dir = scratch("level-reencode-job");
        let quiet = dir.join("quiet.wav");
        write_tone(&quiet, 440.0, 0.02);

        let mut runner = Runner::start(
            Job::Normalize {
                tracks: vec![levelable(&quiet)],
                how: crate::config::Normalize::Reencode,
                target: -18.0,
            },
            Arc::new(|| {}),
        );
        runner.join();

        let updates = runner.drain();
        let to = updates
            .iter()
            .find_map(|u| match u {
                Update::Levelled { id: 1, outcome: Outcome::Written(copies) } => {
                    Some(copies.path.clone())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no levelled file was reported"));
        assert!(to.exists(), "the reported file is not there");
        assert!(quiet.exists(), "the file it was made from was not left behind");

        let levelled = booth_cli::loudness::measure(&decode_file(&to).unwrap()).unwrap();
        assert!(
            (levelled.integrated_lufs - -18.0).abs() < 0.2,
            "levelled to {:.2} LUFS, not the target",
            levelled.integrated_lufs
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_will_not_decode_fails_alone() {
        let dir = scratch("bad");
        let good = dir.join("good.wav");
        let bad = dir.join("bad.wav");
        write_beats(&good, 128.0, 4);
        std::fs::write(&bad, b"not a wav").unwrap();

        let mut runner = Runner::start(
            Job::Analyze {
                tracks: vec![(1, good), (2, bad)],
                drums: Default::default(),
                genre: no_genre_model(),
                octaves: Default::default(),
            },
            Arc::new(|| {}),
        );
        runner.join();

        let updates = runner.drain();
        assert!(updates.iter().any(|u| matches!(u, Update::Analyzed(a) if a.id == 1)));
        assert!(updates.iter().any(|u| matches!(u, Update::Failed { .. })));
        // The job as a whole still ends tidily: one bad file is not a crash.
        assert!(matches!(updates.last(), Some(Update::Done(Ok(())))));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cancelling_stops_the_run() {
        let dir = scratch("cancel");
        for i in 0..4 {
            write_beats(&dir.join(format!("{i}.wav")), 128.0, 4);
        }

        let mut runner = Runner::start(
            Job::Import { paths: vec![dir.clone()], recursive: false },
            Arc::new(|| {}),
        );
        runner.cancel();
        runner.join();

        // However far it got, the job ends tidily rather than half-way.
        assert!(matches!(runner.drain().last(), Some(Update::Done(Ok(())))));

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
