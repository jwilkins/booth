//! Tracks the collection knows about and this computer does not have.
//!
//! Two kinds, and one queue for both. A track whose file is not where the
//! collection says is the first kind: a deleted file, a renamed folder, a
//! drive in a drawer, a library copied from another computer. A record that
//! was only ever a stream or a cloud copy — the Beatport and TIDAL entries a
//! rekordbox library is full of — is the second: [`Wanted`], which carries the
//! prep and the playlists it had, so that when a file turns up it arrives as
//! the track it was in rekordbox rather than as a stranger.
//!
//! The queue is ordered by what would be missed most — the rating, then how
//! often it has been played — because a library with two thousand holes in it
//! is filled from the top, and the top is the records that get played.
//!
//! Where the file was says what to do about it, and that comes first: a track
//! on a drive called POLYCLEF02 wants that drive plugged in, not a search of
//! the internet; one under another person's home folder wants copying from
//! the computer it was on. Searching this computer comes next, and buying it
//! again last.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::fuzzy::{self, Name};
use crate::library::{CueMark, Library, Track};

/// A record from another library with no file anywhere on this computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Wanted {
    pub artist: String,
    pub title: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_secs: f64,
    /// Stars, 0 to 5.
    #[serde(default)]
    pub rating: u8,
    #[serde(default)]
    pub play_count: u32,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub bpm: f64,
    #[serde(default)]
    pub cues: Vec<CueMark>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Where the other library said it was: a streaming address like
    /// `/v4/catalog/tracks/3661838/`, or a path.
    pub was: String,
    /// The service it streamed from, as a person would name it, or empty.
    #[serde(default)]
    pub service: String,
    /// The playlists it was in, as `folder/name`, so it can go back into them.
    #[serde(default)]
    pub playlists: Vec<(String, String)>,
    /// For a rekordbox cloud upload, the file it was uploaded from, whose
    /// name is what the copy in Dropbox or Google Drive is called.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub original: String,
    /// The file's size as the other library recorded it, or 0.
    #[serde(default)]
    pub bytes: u64,
}

/// A rekordbox cloud upload's original file, where it is still there.
///
/// rekordbox records where an upload came from (`OrgFolderPath`), and the
/// upload is a copy unless "Move" was chosen, so the original is often where
/// it was. Only for the cloud: a Beatport or TIDAL stream never had one.
pub fn cloud_original(from: &booth_cli::rekordbox::master::Track) -> Option<PathBuf> {
    let cloud = service_of(&from.path.to_string_lossy()) == CLOUD;
    (cloud && !from.original.as_os_str().is_empty() && from.original.is_file())
        .then(|| from.original.clone())
}

impl Wanted {
    /// The record as rekordbox had it, for a streaming or cloud entry.
    pub fn from_rekordbox(from: &booth_cli::rekordbox::master::Track) -> Self {
        let mut tags = from.my_tags.clone();
        if from.rating > 0 {
            tags.push(format!("{}\u{2605}", from.rating));
        }
        Self {
            artist: from.artist.trim().to_string(),
            title: from.title.trim().to_string(),
            album: from.album.trim().to_string(),
            duration_secs: from.duration_secs,
            rating: from.rating,
            play_count: from.play_count,
            key: from.key.trim().to_string(),
            bpm: from.bpm,
            cues: from
                .cues
                .iter()
                .map(|cue| CueMark {
                    letter: cue.letter,
                    time_ms: cue.time_ms,
                    label: cue.label.clone(),
                    color: crate::job::cue_color(cue.letter),
                    loop_end_ms: cue.loop_end_ms,
                    yours: true,
                })
                .collect(),
            tags,
            was: from.path.to_string_lossy().into_owned(),
            service: service_of(&from.path.to_string_lossy()).to_string(),
            playlists: Vec::new(),
            original: from.original.to_string_lossy().into_owned(),
            bytes: from.bytes,
        }
    }

    /// Whether it is a file uploaded to rekordbox's cloud, rather than a stream.
    pub fn in_cloud(&self) -> bool {
        service_of(&self.was) == CLOUD
    }

    /// Whether this is the same record as `other`, for not listing it twice
    /// when a library is imported again.
    pub fn same_as(&self, other: &Wanted) -> bool {
        self.was == other.was
            || (simplify(&self.artist) == simplify(&other.artist)
                && simplify(&self.title) == simplify(&other.title)
                && (self.duration_secs - other.duration_secs).abs() < 2.0)
    }
}

/// The streaming service an address belongs to, from the shape rekordbox
/// writes it in.
pub fn service_of(was: &str) -> &'static str {
    let lower = was.to_ascii_lowercase();
    if lower.starts_with("/v4/catalog/") || lower.starts_with("beatport:") {
        "Beatport"
    } else if lower.starts_with("tidal:") {
        "TIDAL"
    } else if lower.starts_with("soundcloud:") {
        "SoundCloud"
    } else if lower.starts_with("apple-music:") {
        "Apple Music"
    } else if lower.trim_start_matches('/').starts_with("contents_") {
        CLOUD
    } else {
        ""
    }
}

/// Whether an address is a track that was only ever streamed, and so has no
/// file to have lost.
///
/// Not a rekordbox cloud upload: that was somebody's file, and still is one in
/// their Dropbox or Google Drive.
pub fn is_stream(was: &str) -> bool {
    use booth_cli::rekordbox::master::Source;
    Source::of(Path::new(was), None) == Source::Streaming && service_of(was) != CLOUD
}

/// What [`service_of`] calls a rekordbox cloud upload.
const CLOUD: &str = "rekordbox cloud";

/// How many tracks the collection knows only as streams: the ones waiting in
/// [`Library::wanted`], and any that are tracks, as every one was when
/// imported before the two were told apart.
pub fn streamed_count(library: &Library) -> usize {
    let tracks = library
        .tracks
        .iter()
        .filter(|t| t.parent.is_none() && t.path.to_str().is_some_and(is_stream));
    let wanted = library.wanted.iter().filter(|w| !w.in_cloud());
    tracks.count() + wanted.count()
}

/// One hole in the collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gap {
    /// A track whose file is not there, by its id.
    Track(u32),
    /// An entry in [`Library::wanted`], by its place there.
    Wanted(usize),
}

/// Where a missing file was, and so what would bring it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whereabouts {
    /// Only ever a stream or a cloud copy.
    Streaming { service: String },
    /// On a drive that is not plugged in, by the name it mounts under.
    Drive { name: String },
    /// On a USB drive rekordbox wrote, which records paths from the drive's
    /// own root (`/Contents/…`) and not where it was mounted.
    PlayerDrive,
    /// Under another computer's home folder, or a Windows drive letter on a
    /// computer that has none.
    OtherComputer { owner: String },
    /// On this computer, and not there any more.
    Gone,
}

impl Whereabouts {
    /// What to do about it, in a line.
    pub fn advice(&self) -> String {
        match self {
            Whereabouts::Streaming { service } if service == CLOUD => {
                "In rekordbox's cloud, in Dropbox or Google Drive. With its app installed and \
                 signed in, search: an online-only file downloads as it is taken."
                    .to_string()
            }
            Whereabouts::Streaming { service } if !service.is_empty() => {
                format!("Streamed from {service}: there was never a file. Find a copy to buy.")
            }
            Whereabouts::Streaming { .. } => {
                "A stream or a cloud copy: there was never a file. Find a copy to buy.".to_string()
            }
            Whereabouts::Drive { name } => format!("On the drive called {name}. Plug it in."),
            Whereabouts::PlayerDrive => {
                "On a USB drive rekordbox wrote. Plug it in and search.".to_string()
            }
            Whereabouts::OtherComputer { owner } => format!(
                "On another computer ({owner}). Copy the file from there, or plug in a drive \
                 that has it, and search."
            ),
            Whereabouts::Gone => "Not where it was on this computer. Search for it.".to_string(),
        }
    }
}

/// What this computer looks like, for telling whose a path is.
#[derive(Clone, Debug, Default)]
pub struct Here {
    /// This user's home folder.
    pub home: PathBuf,
    /// The mount points of the drives plugged in now.
    pub volumes: Vec<PathBuf>,
}

impl Here {
    pub fn now() -> Self {
        Self {
            home: std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default(),
            volumes: crate::backup::volumes(),
        }
    }
}

/// The drive a path is on, by the name it mounts under, plugged in or not:
/// `/Volumes/NAME/…` on a Mac, `/media/USER/NAME/…` and
/// `/run/media/USER/NAME/…` on Linux.
pub fn drive_of(path: &Path) -> Option<String> {
    let mut parts = path.components().skip(1).map(|c| c.as_os_str());
    let name = match parts.next()?.to_str()? {
        "Volumes" => parts.next(),
        "media" => parts.nth(1),
        "run" if parts.next()? == "media" => parts.nth(1),
        _ => None,
    };
    path.is_absolute().then_some(name?.to_string_lossy().into_owned())
}

/// The tracks on a drive that the collection has its own copy of, each with
/// that copy.
///
/// The same recording by the hash of its audio, so retagging either changes
/// nothing. The collection's own is one in `library_path`, which may itself be
/// on a drive, or anywhere on this computer's disk. It has to be there: a
/// drive's copy of a file that has gone is the only one left, and hiding it
/// would hide the way back.
///
/// A collection kept on an external disk that is not the library folder is on
/// a drive too, so a track whose own drive is away is stood in for by a copy
/// on any drive that is here. Two copies that are both here are both listed:
/// neither drive is known to be the collection.
///
/// `there` is asked only about files with a copy in the collection.
pub fn drive_copies(
    library: &Library,
    library_path: &Path,
    there: impl Fn(&Path) -> bool,
) -> HashMap<u32, u32> {
    let own_library = !library_path.as_os_str().is_empty();
    // An empty hash is a file nobody has read, which is evidence of nothing.
    let (away, own): (Vec<&Track>, Vec<&Track>) = library
        .tracks
        .iter()
        .filter(|t| {
            t.parent.is_none() && !t.audio_hash.is_empty() && !t.path.as_os_str().is_empty()
        })
        .partition(|t| {
            drive_of(&t.path).is_some() && !(own_library && t.path.starts_with(library_path))
        });
    let wanted: std::collections::HashSet<&str> =
        away.iter().map(|t| t.audio_hash.as_str()).collect();
    let mut kept: HashMap<&str, u32> = HashMap::new();
    for track in own {
        let hash = track.audio_hash.as_str();
        if wanted.contains(hash) && !kept.contains_key(hash) && there(&track.path) {
            kept.insert(hash, track.id);
        }
    }
    let mut count: HashMap<&str, usize> = HashMap::new();
    away.iter().for_each(|t| *count.entry(t.audio_hash.as_str()).or_default() += 1);
    let alone: Vec<(&&Track, bool)> = away
        .iter()
        .filter(|t| !kept.contains_key(t.audio_hash.as_str()) && count[t.audio_hash.as_str()] > 1)
        .map(|t| (t, there(&t.path)))
        .collect();
    let mut elsewhere: HashMap<&str, u32> = HashMap::new();
    for (track, _) in alone.iter().filter(|(_, here)| *here) {
        elsewhere.entry(track.audio_hash.as_str()).or_insert(track.id);
    }
    let gone = alone.iter().filter(|(_, here)| !here);
    let stood_in: Vec<(u32, u32)> =
        gone.filter_map(|(t, _)| Some((t.id, *elsewhere.get(t.audio_hash.as_str())?))).collect();
    away.iter()
        .filter_map(|t| Some((t.id, *kept.get(t.audio_hash.as_str())?)))
        .chain(stood_in)
        .collect()
}

/// Where `was` is, as this computer sees it.
pub fn whereabouts(was: &str, here: &Here) -> Whereabouts {
    let service = service_of(was);
    let path = Path::new(was);
    // A service Booth has no name for is a stream all the same.
    if !service.is_empty() || is_stream(was) {
        return Whereabouts::Streaming { service: service.to_string() };
    }
    if was.starts_with("/Contents/") {
        return Whereabouts::PlayerDrive;
    }
    let parts: Vec<String> =
        path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    // Plugged in, it would not be missing, so a drive that is mounted now is
    // not the answer.
    if let Some(name) = drive_of(path) {
        let plugged =
            here.volumes.iter().any(|v| v.file_name().is_some_and(|n| n == name.as_str()));
        if !plugged {
            return Whereabouts::Drive { name };
        }
    }
    let windows_drive = was.len() > 2 && was.as_bytes()[1] == b':' && cfg!(unix);
    let home_of = match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["/", "Users" | "home", user, ..] => Some(format!("/{}/{user}", parts[1])),
        _ => None,
    };
    if let Some(home) = home_of {
        if !here.home.as_os_str().is_empty() && Path::new(&home) != here.home {
            let owner = Path::new(&home).file_name().unwrap_or_default().to_string_lossy();
            return Whereabouts::OtherComputer { owner: format!("{owner}'s home folder") };
        }
    }
    if windows_drive {
        return Whereabouts::OtherComputer { owner: format!("drive {}", &was[..2]) };
    }
    Whereabouts::Gone
}

/// One entry in the queue.
#[derive(Clone, Debug, PartialEq)]
pub struct Missing {
    pub gap: Gap,
    pub artist: String,
    pub title: String,
    pub album: String,
    pub duration_secs: f64,
    pub rating: u8,
    pub play_count: u32,
    /// Where it was: a path, or a streaming address.
    pub was: String,
    pub whereabouts: Whereabouts,
    /// The size of the file that was read, where it was ever read: a file of
    /// the same name and size is the same file.
    pub bytes: u64,
    /// The file a cloud upload was made from, whose name its copy in the
    /// cloud folder carries; empty for anything else.
    pub original: String,
    /// The hash of the encoded audio, tags skipped, where the file was ever
    /// read: a file that hashes the same is the same rip, whatever it is
    /// called now and whatever has been typed into its tags since.
    pub audio_hash: String,
}

impl Missing {
    /// Whether it was only ever streamed, rather than a file that has gone.
    pub fn streamed(&self) -> bool {
        matches!(&self.whereabouts, Whereabouts::Streaming { service } if service != CLOUD)
    }
}

/// A track's stars, which live here as a `4★` tag.
pub fn rating_of(track: &Track) -> u8 {
    track
        .tags
        .iter()
        .filter_map(|tag| tag.strip_suffix('\u{2605}')?.trim().parse::<u8>().ok())
        .max()
        .unwrap_or(0)
        .min(5)
}

/// Everything missing, most missed first.
///
/// `exists` is asked about each track's file — a parameter so the tests can
/// say which files are there without making them. A copy on a drive of
/// something the collection has is not missing: see [`drive_copies`].
pub fn queue(
    library: &Library,
    library_path: &Path,
    here: &Here,
    exists: impl Fn(&Path) -> bool,
) -> Vec<Missing> {
    let mut found: Vec<Missing> = Vec::new();
    let copies = drive_copies(library, library_path, &exists);
    for track in &library.tracks {
        // A stem is not a record anybody bought; its parent is.
        if track.parent.is_some()
            || track.path.as_os_str().is_empty()
            || copies.contains_key(&track.id)
            || exists(&track.path)
        {
            continue;
        }
        let was = track.path.to_string_lossy().into_owned();
        found.push(Missing {
            gap: Gap::Track(track.id),
            artist: track.artist.clone(),
            title: track.title.clone(),
            album: track.album.clone(),
            duration_secs: track.duration_secs,
            rating: rating_of(track),
            play_count: track.play_count,
            whereabouts: whereabouts(&was, here),
            was,
            bytes: track.bytes,
            original: String::new(),
            audio_hash: track.audio_hash.clone(),
        });
    }
    for (at, wanted) in library.wanted.iter().enumerate() {
        found.push(Missing {
            gap: Gap::Wanted(at),
            artist: wanted.artist.clone(),
            title: wanted.title.clone(),
            album: wanted.album.clone(),
            duration_secs: wanted.duration_secs,
            rating: wanted.rating,
            play_count: wanted.play_count,
            // Wanted at all because it had no file, whatever its address
            // looks like.
            whereabouts: match whereabouts(&wanted.was, here) {
                it @ Whereabouts::Streaming { .. } => it,
                _ => Whereabouts::Streaming { service: wanted.service.clone() },
            },
            was: wanted.was.clone(),
            bytes: wanted.bytes,
            original: wanted.original.clone(),
            audio_hash: String::new(),
        });
    }
    found.sort_by(|a, b| {
        b.rating
            .cmp(&a.rating)
            .then(b.play_count.cmp(&a.play_count))
            .then_with(|| a.artist.to_lowercase().cmp(&b.artist.to_lowercase()))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    found
}

/// The drives a queue is waiting on, with how many tracks each would bring
/// back, most first.
pub fn drives_wanted(queue: &[Missing]) -> Vec<(String, usize)> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for entry in queue {
        if let Whereabouts::Drive { name } = &entry.whereabouts {
            *counts.entry(name.clone()).or_default() += 1;
        }
    }
    let mut drives: Vec<_> = counts.into_iter().collect();
    drives.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    drives
}

/// Where to look on this computer: the music and download folders, the
/// library folder, and every drive plugged in.
pub fn search_roots(here: &Here, library_folder: &Path) -> Vec<PathBuf> {
    let mut roots = vec![here.home.join("Music"), here.home.join("Downloads")];
    roots.extend(cloud_folders(here));
    roots.push(library_folder.to_path_buf());
    roots.extend(here.volumes.iter().cloned());
    // macOS keeps a link to the boot disk in `/Volumes`. Followed, it is the
    // whole computer, system and all, and every file on it found a second time
    // under another path. The likely reason that, on a real library, every
    // one of 1,990 tracks taken out of a search was still found.
    let boot = |root: &PathBuf| root.canonicalize().is_ok_and(|real| real.parent().is_none());
    roots.retain(|root| !root.as_os_str().is_empty() && root.is_dir() && !boot(root));
    roots.sort();
    roots.dedup();
    // A root inside another is walked once, as part of the outer one.
    let all = roots.clone();
    roots.retain(|root| !all.iter().any(|other| other != root && root.starts_with(other)));
    roots
}

/// Where Dropbox and Google Drive keep their folders on this computer, where
/// their apps are installed: under `~/Library/CloudStorage` for the current
/// macOS clients, and `~/Dropbox` or `~/Google Drive` for older ones.
///
/// rekordbox's cloud uploads go into a rekordbox folder in one of these, and
/// files the app keeps online-only are listed with their full size and
/// downloaded by the app when read, which is what taking one does.
pub fn cloud_folders(here: &Here) -> Vec<PathBuf> {
    let mut found = vec![here.home.join("Dropbox"), here.home.join("Google Drive")];
    if let Ok(entries) = std::fs::read_dir(here.home.join("Library/CloudStorage")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with("dropbox") || name.starts_with("googledrive") {
                found.push(entry.path());
            }
        }
    }
    found.retain(|folder| folder.is_dir());
    found
}

/// An audio file found on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnDisk {
    pub path: PathBuf,
    pub bytes: u64,
}

/// How deep to walk. A music folder is artist/album/disc at most, and a drive
/// rekordbox wrote is `Contents/artist/album`; past twelve is a folder tree
/// somebody's backup software made, not a music collection.
const MAX_DEPTH: usize = 12;

/// Every audio file under `roots`, leaving out hidden folders and macOS `._`
/// files. `stop` is asked between folders, so a long walk can be cancelled.
pub fn walk(roots: &[PathBuf], stop: &dyn Fn() -> bool) -> Vec<OnDisk> {
    let mut found = Vec::new();
    let mut pending: Vec<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    while let Some((dir, depth)) = pending.pop() {
        if stop() {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() {
                if depth < MAX_DEPTH {
                    pending.push((path, depth + 1));
                }
            } else if kind.is_file() && booth_cli::discover::is_library(&path) {
                let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                found.push(OnDisk { path, bytes });
            }
        }
    }
    found
}

/// A file that could be a missing track.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub gap: Gap,
    pub path: PathBuf,
    /// The same name and the same size as the file that was read, which is
    /// as good as the same file. Otherwise a file whose name has the artist
    /// and the title in it, which is worth a look and not worth trusting.
    pub sure: bool,
    /// How likely this is to be the track's file, 0 to 1: see [`weigh`].
    pub confidence: f32,
    /// What the confidence rests on, as a person would say it.
    pub why: String,
    /// What makes it a question however sure it is: see [`Doubt`].
    pub doubt: Option<Doubt>,
    /// Whether the encoded audio was compared and is the same.
    pub same_audio: bool,
    /// The track that plays from this file already, where the collection has
    /// one. Using the find then joins the two rather than making a second
    /// track of one file. Filled in by the window, which has the collection.
    pub owner: Option<u32>,
}

/// A track the collection has the file of, as [`in_collection`] weighs it.
#[derive(Clone, Debug)]
pub struct Owned {
    pub file: OnDisk,
    pub opened: Opened,
    pub audio_hash: String,
}

/// Every track that could be a missing one's file, by what the collection
/// knows of it. Whether each is there is for the search to ask.
pub fn owned(library: &Library) -> Vec<Owned> {
    let text = |text: &str| (!text.trim().is_empty()).then(|| text.to_string());
    library
        .tracks
        .iter()
        .filter(|t| t.parent.is_none() && !t.path.as_os_str().is_empty())
        .filter(|t| !t.path.to_str().is_some_and(is_stream))
        .map(|t| Owned {
            file: OnDisk { path: t.path.clone(), bytes: t.bytes },
            opened: Opened {
                tags: Some(booth_cli::tag::Metadata {
                    artist: text(&t.artist),
                    title: text(&t.title),
                    album: text(&t.album),
                    ..Default::default()
                }),
                secs: (t.duration_secs > 0.0).then_some(t.duration_secs),
                audio_bytes: None,
            },
            audio_hash: t.audio_hash.clone(),
        })
        .collect()
}

/// The missing tracks the collection has another copy of, without opening a
/// file: everything there is to weigh was read when each was added.
///
/// A search of the disk walks a few folders and says nothing of a track kept
/// anywhere else, though the collection knows exactly where that is.
pub fn in_collection(
    queue: &[Missing],
    mut owned: Vec<Owned>,
    there: impl Fn(&Path) -> bool + Sync,
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<(Candidate, Seen)>> {
    owned = owned.into_par_iter().filter(|o| !stop() && there(&o.file.path)).collect();
    let files: Vec<OnDisk> = owned.iter().map(|o| o.file.clone()).collect();
    let known: HashMap<&Path, &Owned> = owned.iter().map(|o| (o.file.path.as_path(), o)).collect();
    let reader = Reader {
        open: &|path| known.get(path).map(|o| o.opened.clone()),
        hash: &|path| known.get(path).map(|o| o.audio_hash.clone()).filter(|h| !h.is_empty()),
        stop,
        progress: &|_, _| {},
    };
    search(queue, &files, &reader)
}

/// Why a find is never used without asking, whatever its confidence.
///
/// The confidence is how well a file fits the track, and says nothing of
/// whether another fits as well. Where one does, a person can tell the two
/// apart by listening and no weight can.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// Another file, not a copy of this one, fits nearly as well.
    File(PathBuf),
    /// Another missing track, by name, fits this file nearly as well.
    Track(String),
}

impl Candidate {
    /// The line a person sees: how sure, and why.
    ///
    /// Rounded down and never past 99%: a heuristic that says "100% sure"
    /// is claiming something no file name or hash can promise, and a find at
    /// 99.6% shown as 100% would read as past any threshold there is.
    pub fn describe(&self) -> String {
        let percent = (self.confidence * 100.0).floor().min(99.0);
        let doubt = match &self.doubt {
            None => String::new(),
            Some(Doubt::File(path)) => format!(". Nearly as likely: {}", path.display()),
            Some(Doubt::Track(name)) => format!(". It could also be {name}"),
        };
        format!("{percent:.0}% sure: {}{doubt}", self.why)
    }
}

/// How a found file's size compares with the size the track's file had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Same,
    /// Out by no more than writing tags could account for: see [`size_of`].
    Retagged,
    /// Within 2%, and not by tags alone.
    Close,
    Different,
    /// No size was ever recorded to compare with.
    Unknown,
}

/// How much smaller a file can have got, or how much larger where there is no
/// telling its tags from its audio, and it still be only the tags.
///
/// Text and the padding left around it come to a few kilobytes; this leaves
/// room for a small picture. It is also 1.6 seconds of a 320 kbps MP3, so it
/// asks about as much as [`SAME_LENGTH_SECS`] does.
const TAG_BYTES: u64 = 64 * 1024;

/// Compare the size a track's file had, `was`, with a found file's, `now`.
/// `audio` is how much of the found file is audio, where that is known.
///
/// A file that grew is asked a sharper question than how much by: with every
/// tag taken off, would it fit in the size it had? If so its tags could be all
/// that grew, however large the picture put in them, and if not they were not.
/// One that shrank has lost whatever it lost, so there it is only how much.
fn size_of(was: u64, now: u64, audio: Option<u64>, length: Length) -> Size {
    if was == 0 || now == 0 {
        return Size::Unknown;
    }
    if was == now {
        return Size::Same;
    }
    let tags_alone = match audio {
        Some(audio) if now > was => audio <= was,
        _ => was.abs_diff(now) <= TAG_BYTES,
    };
    // No tag makes a record longer.
    if tags_alone && length != Length::Different {
        return Size::Retagged;
    }
    match was.abs_diff(now) * 50 <= was {
        true => Size::Close,
        false => Size::Different,
    }
}

/// How a found file's length compares with the track's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    /// Within [`SAME_LENGTH_SECS`].
    Same,
    Different,
    /// The track's was never recorded, or the file does not say.
    Unknown,
}

/// How far apart two lengths can be and still be the same. rekordbox keeps
/// whole seconds, which is up to one out, and an encoder pads the ends of what
/// it writes by a few hundredths.
const SAME_LENGTH_SECS: f64 = 1.5;

/// What a found file's own tags say against the track's names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tags {
    /// Artist and title both agree, letter for letter.
    Agree,
    /// Both are another spelling of the track's: see [`crate::fuzzy`].
    Alike,
    /// The title agrees, however spelt, and the artist is missing or differs.
    TitleOnly,
    /// It has a title, and it is another one.
    Disagree,
    /// Not read, or nothing in them.
    Unknown,
}

/// Everything known about one found file against one missing track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// The file name is the one the track's file had.
    pub same_name: bool,
    /// The name is the same but for its format: `Sirens.mp3` for
    /// `Sirens.flac`, which is what converting a file leaves.
    pub same_stem: bool,
    /// The file name has the artist and the title in it, however spelt.
    pub words_in_name: bool,
    pub size: Size,
    pub length: Length,
    /// The title, the artist or the album agrees, however spelt: any one of
    /// them, in its tags, or the first two together in its file name.
    pub any_name: bool,
    /// Whether the encoded audio hashes the same, where both were hashed.
    pub same_audio: Option<bool>,
    pub tags: Tags,
    /// How many of the two folders above the file are named as the two
    /// above the track's file were: an `Artist/Album/` that moved whole.
    pub folders: usize,
    pub same_extension: bool,
}

/// What was read out of a found file to weigh it on, each where it was.
#[derive(Clone, Copy, Debug, Default)]
pub struct Read<'a> {
    /// Its artist and title.
    pub tags: Option<(&'a str, &'a str)>,
    pub album: Option<&'a str>,
    pub secs: Option<f64>,
    /// How much of it is audio rather than tags.
    pub audio_bytes: Option<u64>,
    pub audio_hash: Option<&'a str>,
}

/// Gather the evidence for `file` being `entry`'s file.
pub fn evidence(entry: &Missing, file: &OnDisk, read: &Read) -> Evidence {
    let named_by = match entry.original.is_empty() {
        false => entry.original.as_str(),
        true => entry.was.as_str(),
    };
    let was = Path::new(named_by);
    let lower = |p: Option<&std::ffi::OsStr>| p.map(|n| n.to_string_lossy().to_lowercase());
    let same_name = lower(was.file_name()).is_some_and(|n| Some(n) == lower(file.path.file_name()));
    let file_name = file.path.file_name().unwrap_or_default().to_string_lossy();
    let name = simplify(&file_name);
    let (title, artist) = (simplify(&entry.title), simplify(&entry.artist));
    let (like_title, like_artist) = (Name::new(&entry.title), Name::new(&entry.artist));
    let same_stem = !same_name
        && stem(was).is_some_and(|ours| stem(&file.path).is_some_and(|theirs| ours == theirs));
    let words_in_name = !title.is_empty() && !artist.is_empty() && {
        let words = fuzzy::words(&file_name);
        (name.contains(&title) || like_title.within(&words))
            && (name.contains(&artist) || like_artist.within(&words))
    };
    let length = match read.secs {
        Some(secs) if secs > 0.0 && entry.duration_secs > 0.0 => {
            match (secs - entry.duration_secs).abs() <= SAME_LENGTH_SECS {
                true => Length::Same,
                false => Length::Different,
            }
        }
        _ => Length::Unknown,
    };
    let size = size_of(entry.bytes, file.bytes, read.audio_bytes, length);
    let same_audio = read
        .audio_hash
        .filter(|hash| !hash.is_empty() && !entry.audio_hash.is_empty())
        .map(|hash| hash == entry.audio_hash);
    // `Batu - Marrow` for a title and nobody for an artist is how a file with
    // no tags is named, and is the same name as the two apart.
    let whole = read.tags.is_some_and(|(tag_artist, tag_title)| {
        let blank = |artist: &str| artist.trim().is_empty() || placeholder(artist);
        blank(&entry.artist) != blank(tag_artist) && {
            let all = |artist: &str, title: &str| match blank(artist) {
                true => Name::new(title),
                false => Name::new(&format!("{title} {artist}")),
            };
            all(&entry.artist, &entry.title).same(&all(tag_artist, tag_title))
        }
    });
    let tags = match read.tags {
        Some(_) if whole => Tags::Alike,
        Some((tag_artist, tag_title)) if !tag_title.trim().is_empty() && !title.is_empty() => {
            match (simplify(tag_title) == title, simplify(tag_artist) == artist) {
                (true, true) if !artist.is_empty() => Tags::Agree,
                (same_title, _) if same_title || like_title.same(&Name::new(tag_title)) => {
                    match like_artist.same(&Name::new(tag_artist)) {
                        true => Tags::Alike,
                        false => Tags::TitleOnly,
                    }
                }
                _ => Tags::Disagree,
            }
        }
        _ => Tags::Unknown,
    };
    let agrees =
        |ours: &str, theirs: &str| !placeholder(ours) && Name::new(ours).same(&Name::new(theirs));
    let any_name = words_in_name
        || whole
        || read.tags.is_some_and(|(artist, title)| {
            agrees(&entry.artist, artist) || agrees(&entry.title, title)
        })
        || read.album.is_some_and(|album| agrees(&entry.album, album));
    let parents = |p: &Path| -> Vec<String> {
        p.ancestors().skip(1).take(2).filter_map(|a| lower(a.file_name())).collect()
    };
    let (old, new) = (parents(was), parents(&file.path));
    let folders = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let same_extension =
        lower(was.extension()).is_some_and(|e| Some(e) == lower(file.path.extension()));
    Evidence {
        same_name,
        same_stem,
        words_in_name,
        size,
        length,
        any_name,
        same_audio,
        tags,
        folders,
        same_extension,
    }
}

/// A file's name without its format, where it says anything: `01` and
/// `Track 01` are on every record there is, and with the format gone too there
/// is nothing left to tell them apart by.
fn stem(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_string_lossy().to_lowercase();
    let says = |word: &String| word != "track" && word.chars().any(char::is_alphabetic);
    fuzzy::words(&stem).iter().any(says).then_some(stem)
}

/// Whether a name is what a program writes when it has none. Files with nothing
/// else in common share these, so two of them agreeing says nothing.
fn placeholder(name: &str) -> bool {
    matches!(
        fuzzy::words(name).concat().as_str(),
        "unknown"
            | "unknownartist"
            | "unknownalbum"
            | "unknowntitle"
            | "untitled"
            | "various"
            | "variousartists"
            | "va"
    )
}

/// How likely the evidence makes it that a file is the track's, 0 to 1, and
/// the reasons in a line.
///
/// Each piece of evidence adds to or takes from the log-odds, in [`score`]. A
/// file that is another encoding of the track, or has not been shown not to
/// be, then stops at [`CONVERTED`].
pub fn weigh(e: &Evidence) -> (f32, String) {
    let (odds, why) = score(e);
    (chance(e, odds), why)
}

/// The most a file that is not the same encoding comes to, in log-odds: 92%.
///
/// Measured with `--measure-find` on a library of 1,960 tracks asked about,
/// once with every file converted and once with every file gone. Of the finds
/// this stops, 96 to 98% were the right record. It is held under that, and
/// under where auto-relinking starts, because a track deleted and a track
/// converted leave the same evidence behind when another copy of the record is
/// there, and because the cues were set on other audio: which of those it is,
/// is for a person to say.
const CONVERTED: f32 = 2.5;

fn chance(e: &Evidence, odds: f32) -> f32 {
    let another = e.same_audio == Some(false)
        || !e.same_extension
        || matches!(e.size, Size::Close | Size::Different);
    let same = e.same_audio == Some(true) || e.size == Size::Same;
    let odds = if another && !same { odds.min(CONVERTED) } else { odds };
    1.0 / (1.0 + (-odds).exp())
}

/// The log-odds the evidence comes to, and the reasons in a line. What files
/// are ranked by: two that both stop at [`CONVERTED`] are not equally likely.
///
/// It starts from a prior of about one in eight: a file that turned up with
/// nothing for it but being an audio file somewhere looked is rarely the one.
/// The weights are set so that name and size land above 99%, a file whose audio
/// hashes the same lands above 99% whatever it is called and whatever its tags
/// now say, and a name with the right words in it and nothing else stays about
/// one in three. The points for the length, for a name spelt another way and
/// for a size that is near but not the same are Jonathan's. Those for a file in
/// another format were measured: scored as though a converted file ought to
/// have kept its size, they said 14 to 31% of finds that were right 96 times in
/// a hundred.
fn score(e: &Evidence) -> (f32, String) {
    let mut odds: f32 = -2.0;
    let mut why: Vec<&str> = Vec::new();
    match e.same_audio {
        // The same encoded audio, tags skipped, is the same rip: enough to
        // outweigh any name and any tags typed into it since.
        Some(true) => {
            odds += 10.0;
            why.push("the same audio");
        }
        // Another encoding of the same record is still worth offering, so
        // not a veto; but it is not the file that was read.
        Some(false) => {
            odds -= 1.5;
            why.push("different audio");
        }
        None => {}
    }
    if e.same_name {
        odds += 2.5;
        why.push("the same name");
    } else if e.same_stem {
        odds += 2.5;
        why.push("the same name in another format");
    } else if e.words_in_name {
        odds += 1.0;
        why.push("artist and title in the name");
    }
    match e.size {
        Size::Same => {
            odds += 4.0;
            why.push("the same size");
        }
        Size::Retagged => {
            odds += 2.0;
            why.push("a size new tags would explain");
        }
        Size::Close => {
            odds += 0.5;
            why.push("nearly the same size");
        }
        Size::Different => {
            // Every converted file is another size, so in another format it
            // says nothing against it.
            if e.same_extension {
                odds -= 1.5;
            }
            why.push("another size");
        }
        Size::Unknown => {}
    }
    match e.length {
        // Plenty of records are the same length by chance, and far fewer of
        // those share a name too.
        Length::Same if e.any_name => {
            odds += 3.0;
            why.push("the same length and a name that agrees");
        }
        Length::Same => {
            odds += 1.0;
            why.push("the same length");
        }
        // An edit or another pressing. Not where the size or the audio says
        // it is the same file, because then it is the length that is wrong:
        // one written down by another program, or guessed from a bare header.
        Length::Different => {
            if e.size != Size::Same && e.same_audio != Some(true) {
                odds -= 2.0;
            }
            why.push("another length");
        }
        Length::Unknown => {}
    }
    match e.tags {
        Tags::Agree => {
            odds += 2.0;
            why.push("its tags agree");
        }
        Tags::Alike => {
            odds += 1.0;
            why.push("its tags nearly agree");
        }
        Tags::TitleOnly => {
            odds += 0.8;
            why.push("its title tag agrees");
        }
        Tags::Disagree => {
            odds -= 2.0;
            why.push("its tags name another record");
        }
        Tags::Unknown => {}
    }
    if e.folders > 0 {
        odds += 0.75 * e.folders as f32;
        why.push(if e.folders > 1 { "the same two folders" } else { "the same folder" });
    }
    odds += if e.same_extension { 0.3 } else { -0.3 };
    if !e.same_extension && !e.same_stem {
        why.push("another format");
    }
    // A size, or a size and a length, is a number that other records share by
    // chance in a large enough collection. With no name to go with it and no
    // audio compared, it is worth showing and no more than that.
    let named = e.same_name || e.same_stem || e.any_name || e.tags == Tags::TitleOnly;
    if !named && e.same_audio != Some(true) {
        odds = odds.min(0.0);
    }
    let why = match why.is_empty() {
        true => "nothing but where it is".to_string(),
        false => why.join(", "),
    };
    (odds, why)
}

/// What reading a found file said, kept beside its candidate so that the
/// log can show everything the confidence was worked out from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// The size it has now, which is the one compared.
    pub bytes: u64,
    /// Its own tags, where they could be read.
    pub tags: Option<booth_cli::tag::Metadata>,
    /// Its length, where the track has one to compare and the file says.
    pub secs: Option<f64>,
    /// How much of it is audio, where its layout says.
    pub audio_bytes: Option<u64>,
    /// Its audio hash, where it was worth taking.
    pub audio_hash: Option<String>,
    pub evidence: Option<Evidence>,
}

/// What reading a file without decoding it says.
#[derive(Clone, Debug, Default)]
pub struct Opened {
    pub tags: Option<booth_cli::tag::Metadata>,
    pub secs: Option<f64>,
    pub audio_bytes: Option<u64>,
}

/// How a search reads files: parameters, so that the tests can answer without
/// any being there.
pub struct Reader<'a> {
    /// Tags and headers, a few milliseconds a file. `None` for one that is not
    /// to be opened: see [`only_online`].
    pub open: &'a (dyn Fn(&Path) -> Option<Opened> + Sync),
    /// The audio hash, which reads the whole file.
    pub hash: &'a dyn Fn(&Path) -> Option<String>,
    pub stop: &'a (dyn Fn() -> bool + Sync),
    /// Told how many files have been opened, of how many.
    pub progress: &'a (dyn Fn(usize, usize) + Sync),
}

/// Whether a file is a cloud app's placeholder, whose contents are downloaded
/// when it is read. A search opens every file it finds, and one that filled
/// the disk with somebody's whole Dropbox would be a poor way to look for a
/// record: these are weighed on their names and sizes alone.
pub fn only_online(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        /// `SF_DATALESS` in `sys/stat.h`.
        const DATALESS: u32 = 0x4000_0000;
        std::fs::metadata(path).is_ok_and(|m| m.st_flags() & DATALESS != 0)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        false
    }
}

/// The most files hashed for one missing track. Hashing reads the whole file,
/// and the likeliest are hashed first.
const HASHED_AT_MOST: usize = 6;

/// How near two lengths are that belong to the same audio: a header and a
/// decode of one file were measured within 0.04 s of each other.
const SAME_AUDIO_SECS: f64 = 0.1;

/// How far ahead of the next file, in log-odds, a find has to be to be told
/// from it. Two is what agreeing tags are worth: with less than that between
/// them, one tag put right would change which is offered.
const CLEAR_BY: f32 = 2.0;

/// The likeliest file for each missing track, where there is one, with what
/// reading it said. `None` if stopped.
///
/// Every file that could be a track's is weighed and the best is offered,
/// rather than the first that fits: a collection has a dozen files called
/// `Intro.mp3`. What makes one worth weighing is its name, the names in its
/// path or its tags, its size, or, where the track's audio was ever hashed,
/// its length.
pub fn search(
    queue: &[Missing],
    files: &[OnDisk],
    reader: &Reader,
) -> Option<Vec<(Candidate, Seen)>> {
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut by_stem: HashMap<String, Vec<usize>> = HashMap::new();
    for (at, file) in files.iter().enumerate() {
        if let Some(stem) = stem(&file.path) {
            by_stem.entry(stem).or_default().push(at);
        }
        if let Some(name) = file.path.file_name() {
            by_name.entry(name.to_string_lossy().to_lowercase()).or_default().push(at);
        }
        by_size.entry(file.bytes).or_default().push(at);
    }
    // The name and the size the track had: as good as the same file, and
    // nothing else need be looked at.
    // A cloud copy carries the name of the file it was uploaded from; a
    // stream's address is no file name at all.
    let named_by = |entry: &Missing| match entry.original.is_empty() {
        false => PathBuf::from(&entry.original),
        true if matches!(entry.whereabouts, Whereabouts::Streaming { .. }) => PathBuf::new(),
        true => PathBuf::from(&entry.was),
    };
    let named: Vec<&[usize]> = queue
        .iter()
        .map(|entry| {
            let named_by = named_by(entry);
            let name = named_by.file_name().map(|n| n.to_string_lossy().to_lowercase());
            name.and_then(|n| by_name.get(&n)).map_or(&[][..], Vec::as_slice)
        })
        .collect();
    let sure: Vec<Vec<usize>> = queue
        .iter()
        .zip(&named)
        .map(|(entry, named)| {
            let same = |at: &&usize| entry.bytes > 0 && files[**at].bytes == entry.bytes;
            named.iter().filter(same).copied().collect()
        })
        .collect();

    // Every file is opened only if some track is not settled without it.
    let wanted: Vec<usize> = match sure.iter().any(Vec::is_empty) {
        true => (0..files.len()).collect(),
        false => sure.iter().flatten().copied().collect::<BTreeSet<_>>().into_iter().collect(),
    };
    let done = AtomicUsize::new(0);
    let read: Vec<(usize, Opened)> = wanted
        .par_iter()
        .filter_map(|&at| {
            if (reader.stop)() {
                return None;
            }
            let opened = (reader.open)(&files[at].path);
            let done = done.fetch_add(1, Ordering::Relaxed) + 1;
            if done.is_multiple_of(100) || done == wanted.len() {
                (reader.progress)(done, wanted.len());
            }
            Some((at, opened.unwrap_or_default()))
        })
        .collect();
    if (reader.stop)() {
        return None;
    }
    let mut opened = vec![Opened::default(); files.len()];
    for (at, one) in read {
        opened[at] = one;
    }

    let mut index = Index::new(files, &opened);
    index.ask(queue.iter().zip(&sure).filter(|(_, sure)| sure.is_empty()).map(|(entry, _)| entry));
    let spelt = index.in_paths(queue, &sure);
    let mut hashes: HashMap<usize, Option<String>> = HashMap::new();
    let mut found: Vec<(Candidate, Seen)> = Vec::new();
    for (at, entry) in queue.iter().enumerate() {
        if (reader.stop)() {
            return None;
        }
        let settled = !sure[at].is_empty();
        let mut leads: BTreeSet<usize> = sure[at].iter().copied().collect();
        if !settled {
            leads.extend(named[at]);
            // Converted since. It may have no tags, and be named for nothing
            // that the track is, so this is all there is to find it by.
            leads
                .extend(stem(&named_by(entry)).and_then(|s| by_stem.get(&s)).into_iter().flatten());
            leads.extend(&spelt[at]);
            leads.extend(index.by_names(entry));
            leads.extend(index.by_title(entry));
        }
        let by_name = leads.clone();
        if !settled {
            if entry.bytes > 0 {
                leads.extend(by_size.get(&entry.bytes).into_iter().flatten());
            }
            leads.extend(index.by_length(entry));
        }
        let leads = leads
            .into_iter()
            .map(|at| Lead::new(entry, at, by_name.contains(&at), files, &opened))
            .collect();
        let hash = |at: usize| {
            let known = hashes.entry(at).or_insert_with(|| match only_online(&files[at].path) {
                true => None,
                false => (reader.hash)(&files[at].path),
            });
            known.clone()
        };
        found.extend(best(entry, leads, settled, files, &opened, hash));
    }
    doubt_shared(queue, &mut found);
    Some(found)
}

/// One file weighed against one missing track.
struct Lead {
    at: usize,
    /// Picked for a name, its own or in its path or tags, and not only for a
    /// size or a length.
    named: bool,
    hash: Option<String>,
    evidence: Evidence,
    /// What it scored, which ranks it: see [`score`].
    odds: f32,
    why: String,
}

impl Lead {
    fn new(entry: &Missing, at: usize, named: bool, files: &[OnDisk], opened: &[Opened]) -> Self {
        let evidence = evidence_of(entry, &files[at], &opened[at], None);
        let (odds, why) = score(&evidence);
        Self { at, named, hash: None, evidence, odds, why }
    }

    /// Whether there is enough here to show anybody. A file picked for a name
    /// always is, as a lead. One picked for a number is only once its audio is
    /// the same or, where the track's never was hashed, it has the very size
    /// and something else agrees.
    fn worth_showing(&self, entry: &Missing) -> bool {
        let e = &self.evidence;
        self.named
            || e.same_audio == Some(true)
            || (entry.audio_hash.is_empty()
                && e.size == Size::Same
                && (e.length == Length::Same || e.any_name))
    }

    /// Whether its audio could be the track's, which is worth knowing before
    /// reading a whole file to find out: the same format, no other length, and
    /// no more audio than the track's whole file held.
    fn could_match(&self, entry: &Missing, opened: &Opened) -> bool {
        self.evidence.same_extension
            && self.evidence.length != Length::Different
            && (entry.bytes == 0 || opened.audio_bytes.is_none_or(|n| n <= entry.bytes))
    }
}

fn evidence_of(entry: &Missing, file: &OnDisk, opened: &Opened, hash: Option<&str>) -> Evidence {
    let tags = opened.tags.as_ref();
    let read = Read {
        tags: tags.map(|t| {
            (t.artist.as_deref().unwrap_or_default(), t.title.as_deref().unwrap_or_default())
        }),
        album: tags.and_then(|t| t.album.as_deref()),
        secs: opened.secs,
        audio_bytes: opened.audio_bytes,
        audio_hash: hash,
    };
    evidence(entry, file, &read)
}

/// The likeliest of `leads`, whose audio is compared, likeliest first, until
/// one is the same.
fn best(
    entry: &Missing,
    mut leads: Vec<Lead>,
    settled: bool,
    files: &[OnDisk],
    opened: &[Opened],
    mut hash: impl FnMut(usize) -> Option<String>,
) -> Option<(Candidate, Seen)> {
    // Surest first, and in the order they were found where it is a draw.
    let sort = |leads: &mut Vec<Lead>| {
        leads.sort_by(|a, b| b.odds.total_cmp(&a.odds).then(a.at.cmp(&b.at)))
    };
    sort(&mut leads);
    if !settled && !entry.audio_hash.is_empty() {
        let could = |lead: &Lead| lead.could_match(entry, &opened[lead.at]);
        let likeliest: Vec<usize> =
            leads.iter().filter(|l| could(l)).map(|l| l.at).take(HASHED_AT_MOST).collect();
        for at in likeliest {
            let Some(lead) = leads.iter_mut().find(|lead| lead.at == at) else { continue };
            lead.hash = hash(at);
            lead.evidence = evidence_of(entry, &files[at], &opened[at], lead.hash.as_deref());
            (lead.odds, lead.why) = score(&lead.evidence);
            // Nothing says more than this, so the rest need not be read.
            if lead.evidence.same_audio == Some(true) {
                break;
            }
        }
        sort(&mut leads);
    }
    leads.retain(|lead| lead.worth_showing(entry));
    let first = leads.first()?;
    // Two copies of one file are not a choice between two records.
    let copies = |a: &Lead, b: &Lead| {
        let audio = |lead: &Lead| opened[lead.at].audio_bytes;
        files[a.at].bytes == files[b.at].bytes
            || (audio(a).is_some() && audio(a) == audio(b))
            || (a.evidence.same_audio == Some(true) && b.evidence.same_audio == Some(true))
    };
    let rival = leads[1..]
        .iter()
        .take_while(|lead| first.odds - lead.odds < CLEAR_BY)
        .find(|lead| !copies(first, lead));
    let candidate = Candidate {
        gap: entry.gap,
        path: files[first.at].path.clone(),
        sure: settled,
        confidence: chance(&first.evidence, first.odds),
        why: first.why.clone(),
        doubt: rival.map(|lead| Doubt::File(files[lead.at].path.clone())),
        same_audio: first.evidence.same_audio == Some(true),
        owner: None,
    };
    let read = &opened[first.at];
    let seen = Seen {
        bytes: files[first.at].bytes,
        tags: read.tags.clone(),
        secs: read.secs,
        audio_bytes: read.audio_bytes,
        audio_hash: first.hash.clone(),
        evidence: Some(first.evidence),
    };
    Some((candidate, seen))
}

/// The log-odds a confidence was worked out from.
fn odds(confidence: f32) -> f32 {
    // Short of 1, which has no odds.
    let sure = confidence.clamp(1e-6, 1.0 - 1e-6);
    (sure / (1.0 - sure)).ln()
}

/// Put in doubt every find whose file is another record's too, unless it is
/// clearly the likelier. The same record twice in the collection is no doubt:
/// one file is both.
fn doubt_shared(queue: &[Missing], found: &mut [(Candidate, Seen)]) {
    let entries: HashMap<Gap, &Missing> = queue.iter().map(|m| (m.gap, m)).collect();
    let mut by_path: HashMap<PathBuf, Vec<usize>> = HashMap::new();
    for (at, (candidate, _)) in found.iter().enumerate() {
        by_path.entry(candidate.path.clone()).or_default().push(at);
    }
    for sharing in by_path.into_values().filter(|sharing| sharing.len() > 1) {
        let mut doubts = Vec::new();
        for &at in &sharing {
            let (this, ours) = (&found[at].0, entries[&found[at].0.gap]);
            let other = sharing.iter().filter(|&&other| other != at).find_map(|&other| {
                let theirs = entries[&found[other].0.gap];
                let same_record = Name::new(&ours.title).same(&Name::new(&theirs.title))
                    && (ours.artist == theirs.artist
                        || Name::new(&ours.artist).same(&Name::new(&theirs.artist)));
                let clear = odds(this.confidence) - odds(found[other].0.confidence) >= CLEAR_BY;
                (!same_record && !clear).then(|| match theirs.artist.trim().is_empty() {
                    true => theirs.title.clone(),
                    false => format!("{} \u{2014} {}", theirs.artist, theirs.title),
                })
            });
            doubts.push((at, other));
        }
        for (at, other) in doubts {
            if let (Some(name), None) = (other, &found[at].0.doubt) {
                found[at].0.doubt = Some(Doubt::Track(name));
            }
        }
    }
}

/// Keep a find beside those from earlier searches: the likelier of the two,
/// and in doubt where neither clearly is. Searching a second folder used to
/// put whatever it had over a better find from the first.
pub fn keep_find(found: &mut HashMap<String, Candidate>, was: String, new: Candidate) {
    let Some(old) = found.get(&was).filter(|old| old.path != new.path) else {
        found.insert(was, new);
        return;
    };
    // The same name and size twice, or the same audio, is a file and its copy.
    let copies = (old.sure && new.sure) || (old.same_audio && new.same_audio);
    // Of a file and its copy, the one the collection has: the other would be
    // a second track of the same thing.
    let better = match copies && old.owner.is_some() != new.owner.is_some() {
        true => new.owner.is_some(),
        false => new.confidence > old.confidence,
    };
    let (mut kept, other) = match better {
        true => (new, old.clone()),
        false => (old.clone(), new),
    };
    if !copies && odds(kept.confidence) - odds(other.confidence) < CLEAR_BY {
        kept.doubt = kept.doubt.or(Some(Doubt::File(other.path)));
    }
    found.insert(was, kept);
}

/// One find as the log has it: how sure, the file found and what it says
/// about itself, what the collection knew about the track it is for, and the
/// evidence weighed between them, all on one line.
///
/// All of it, because a find that was taken or left wrongly is put right by
/// reading why, and the why is only as good as what it was worked out from:
/// "the same size" means little until the two sizes are side by side.
pub fn report(entry: &Missing, candidate: &Candidate, seen: &Seen) -> String {
    let opt = |s: &str| match s.trim().is_empty() {
        true => "?".to_string(),
        false => format!("\"{}\"", s.trim()),
    };
    let hash = |h: &str| match h.is_empty() {
        true => "none".to_string(),
        false => h.chars().take(16).collect(),
    };
    let mut known = vec![
        format!("artist {}", opt(&entry.artist)),
        format!("title {}", opt(&entry.title)),
        format!("album {}", opt(&entry.album)),
    ];
    let length = |secs: f64| {
        let secs = secs.round() as u64;
        format!("length {}:{:02}", secs / 60, secs % 60)
    };
    if entry.duration_secs > 0.0 {
        known.push(length(entry.duration_secs));
    }
    known.push(format!("was {}", entry.was));
    if !entry.original.is_empty() {
        known.push(format!("uploaded from {}", entry.original));
    }
    known.push(format!("size {}", sized(entry.bytes)));
    known.push(format!("audio hash {}", hash(&entry.audio_hash)));
    if entry.rating > 0 {
        known.push(format!("{}\u{2605}", entry.rating));
    }
    if entry.play_count > 0 {
        known.push(format!("{} plays", entry.play_count));
    }

    let mut found = vec![format!("size {}", sized(seen.bytes))];
    found.extend(seen.audio_bytes.map(|n| format!("{} of it audio", sized(n))));
    found.extend(seen.secs.map(length));
    match &seen.tags {
        None => found.push("tags unread".to_string()),
        Some(tags) => {
            let fields = [
                ("artist", &tags.artist),
                ("title", &tags.title),
                ("album", &tags.album),
                ("album artist", &tags.album_artist),
                ("date", &tags.date),
                ("genre", &tags.genre),
                ("recording", &tags.recording_mbid),
            ];
            let said: Vec<String> = fields
                .iter()
                .filter_map(|(name, value)| {
                    let value = value.as_deref()?.trim();
                    (!value.is_empty()).then(|| format!("{name} \"{value}\""))
                })
                .collect();
            match said.is_empty() {
                true => found.push("no tags".to_string()),
                false => found.extend(said),
            }
            if let Some(n) = tags.track_number {
                found.push(format!("track {n}"));
            }
        }
    }
    found.push(match &seen.audio_hash {
        Some(h) => format!("audio hash {}", hash(h)),
        None => "audio not hashed".to_string(),
    });

    let weighed = match &seen.evidence {
        None => "not weighed".to_string(),
        Some(e) => format!(
            "same name {}, same but for format {}, artist and title in name {}, size {:?}, length {:?}, a name agrees {}, \
             same audio {}, tags {:?}, folders in common {}, same format {}",
            yes(e.same_name),
            yes(e.same_stem),
            yes(e.words_in_name),
            e.size,
            e.length,
            yes(e.any_name),
            e.same_audio.map_or("unknown", yes),
            e.tags,
            e.folders,
            yes(e.same_extension),
        ),
    };
    format!(
        "find {:.1}% {} | missing track: {} | found file: {} | evidence: {} | why: {}",
        candidate.confidence * 100.0,
        candidate.path.display(),
        known.join(", "),
        found.join(", "),
        weighed,
        candidate.why
    )
}

fn yes(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "no"
    }
}

/// A size as bytes, exactly: "the same size" is a claim about bytes, and a
/// rounded size would hide the two that differ by a tag.
fn sized(bytes: u64) -> String {
    match bytes {
        0 => "unknown".to_string(),
        n => format!("{n} bytes"),
    }
}

/// Put the tracks with a find at the top, surest first, and leave the rest in
/// the order they were in: a find is the one thing in the list that can be
/// settled with a click, and the order below is what would be missed most.
pub fn finds_first(queue: &mut [Missing], found: &HashMap<String, Candidate>) {
    // Looked up once a track rather than at every comparison: the sheet puts
    // its list in order each time it is drawn.
    queue.sort_by_cached_key(|m| match found.get(&m.was) {
        // To a millionth, which is finer than anything a confidence is shown to.
        Some(c) => (0, std::cmp::Reverse((c.confidence.clamp(0.0, 1.0) * 1e6) as u32)),
        None => (1, std::cmp::Reverse(0)),
    });
}

/// How many files the searches have found, kept over every search since
/// Booth started, so a run of searches folder by folder adds up.
///
/// Counted by where each track was, so a file found twice by two searches is
/// one find, and one brought back is counted once however it was.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    pub found: std::collections::HashSet<String>,
    pub back: std::collections::HashSet<String>,
}

impl Tally {
    /// The line the results show: what has been found, what of it is back
    /// in the collection, and how sure the finds still waiting are.
    pub fn line(&self, waiting: &HashMap<String, Candidate>) -> String {
        let count =
            |pred: &dyn Fn(f32) -> bool| waiting.values().filter(|c| pred(c.confidence)).count();
        let mut said =
            vec![format!("{} found so far", crate::library::plural(self.found.len(), "file"))];
        if !self.back.is_empty() {
            said.push(format!("{} back in the collection", self.back.len()));
        }
        if !waiting.is_empty() {
            let bands = [
                (count(&|c| c >= 0.9), "90% sure or more"),
                (count(&|c| (0.5..0.9).contains(&c)), "50 to 90%"),
                (count(&|c| c < 0.5), "under 50%"),
            ];
            let bands: Vec<String> = bands
                .iter()
                .filter(|(n, _)| *n > 0)
                .map(|(n, band)| format!("{n} {band}"))
                .collect();
            said.push(format!("{} waiting ({})", waiting.len(), bands.join(", ")));
        }
        said.join(", ")
    }
}

/// A word, and the files it is in by their place in the list.
type Posting = (String, Vec<usize>);

/// Which files could be which records, for not weighing every missing track
/// against every file.
struct Index<'a> {
    files: &'a [OnDisk],
    opened: &'a [Opened],
    /// Every word in a file's path or its artist and title tags, with the
    /// files it is in, by its first letter and how many letters it has:
    /// [`fuzzy::alike`] never lets the one differ, nor the other by more than
    /// [`fuzzy::MOST_SLACK`]. Kept by word because tens of thousands of files
    /// share a much smaller vocabulary.
    words: HashMap<(char, usize), Vec<Posting>>,
    /// The files with each word of a missing track's names, in any spelling.
    asked: HashMap<String, Vec<usize>>,
    /// Every file that says how long it is, shortest first.
    lengths: Vec<(f64, usize)>,
}

impl<'a> Index<'a> {
    fn new(files: &'a [OnDisk], opened: &'a [Opened]) -> Self {
        let mut by_word: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, file) in files.iter().enumerate() {
            let mut words = fuzzy::words(&file.path.to_string_lossy());
            if let Some(tags) = &opened[at].tags {
                for text in [&tags.artist, &tags.title].into_iter().flatten() {
                    words.extend(fuzzy::words(text));
                }
            }
            words.sort();
            words.dedup();
            for word in words {
                by_word.entry(word).or_default().push(at);
            }
        }
        let mut words: HashMap<_, Vec<_>> = HashMap::new();
        for (word, at) in by_word {
            if let Some(first) = word.chars().next() {
                words.entry((first, word.chars().count())).or_default().push((word, at));
            }
        }
        let mut lengths: Vec<(f64, usize)> =
            opened.iter().enumerate().filter_map(|(at, o)| Some((o.secs?, at))).collect();
        lengths.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self { files, opened, words, asked: HashMap::new(), lengths }
    }

    /// For each missing track not in `sure`, the files whose paths have its
    /// artist and title in them letter for letter, run together or not: the
    /// names in a script with no spaces are never words of their own.
    fn in_paths(&self, queue: &[Missing], sure: &[Vec<usize>]) -> Vec<Vec<usize>> {
        let paths: Vec<String> =
            self.files.par_iter().map(|f| simplify(&f.path.to_string_lossy())).collect();
        queue
            .par_iter()
            .zip(sure)
            .map(|(entry, sure)| {
                let (title, artist) = (simplify(&entry.title), simplify(&entry.artist));
                if !sure.is_empty() || too_short(&title, &artist) {
                    return Vec::new();
                }
                let both = |path: &String| path.contains(&title) && path.contains(&artist);
                (0..paths.len()).filter(|&at| both(&paths[at])).collect()
            })
            .collect()
    }

    /// The files with the track's artist and title in their paths or their
    /// tags, however spelt.
    fn by_names(&self, entry: &Missing) -> Vec<usize> {
        let (title, artist) = (Name::new(&entry.title), Name::new(&entry.artist));
        if title.is_empty() || artist.is_empty() {
            return Vec::new();
        }
        let short = too_short(&simplify(&entry.title), &simplify(&entry.artist));
        let having = self.files_with(&[title.clone(), artist.clone()]);
        let tagged = |at: &usize| {
            self.opened[*at].tags.as_ref().is_some_and(|tags| {
                title.same(&Name::new(tags.title.as_deref().unwrap_or_default()))
                    && artist.same(&Name::new(tags.artist.as_deref().unwrap_or_default()))
            })
        };
        having.into_iter().filter(|at| !short || tagged(at)).collect()
    }

    /// The files of the same title and the same length whose artist is not
    /// another one: one of the two has none, or they have a name in common,
    /// as `Disclosure` and `Disclosure, Sam Smith` do. Asking for the whole
    /// artist, as [`Index::by_names`] does, never showed these to anybody.
    fn by_title(&self, entry: &Missing) -> Vec<usize> {
        let title = Name::new(&entry.title);
        if title.is_empty() || entry.duration_secs <= 0.0 {
            return Vec::new();
        }
        let artist = fuzzy::words(&entry.artist);
        let fits = |at: &usize| {
            let evidence = evidence_of(entry, &self.files[*at], &self.opened[*at], None);
            evidence.length == Length::Same
                && match evidence.tags {
                    Tags::Agree | Tags::Alike => true,
                    Tags::TitleOnly => {
                        let tags = self.opened[*at].tags.as_ref();
                        let theirs =
                            fuzzy::words(tags.and_then(|t| t.artist.as_deref()).unwrap_or(""));
                        // "DJ" and "The" are in too many names to be one.
                        artist.is_empty()
                            || theirs.is_empty()
                            || artist.iter().any(|w| w.chars().count() > 3 && theirs.contains(w))
                    }
                    Tags::Disagree | Tags::Unknown => false,
                }
        };
        self.files_with(&[title]).into_iter().filter(fits).collect()
    }

    /// The files that could be the track's audio in other tags, by how long
    /// they are and how much of them is audio. Only for a track whose audio
    /// was hashed, because nothing less than the hash could say so.
    fn by_length(&self, entry: &Missing) -> Vec<usize> {
        let long = entry.duration_secs;
        if entry.audio_hash.is_empty() || entry.bytes == 0 || long <= 0.0 {
            return Vec::new();
        }
        let from = self.lengths.partition_point(|(secs, _)| *secs < long - SAME_AUDIO_SECS);
        self.lengths[from..]
            .iter()
            .take_while(|(secs, _)| *secs <= long + SAME_AUDIO_SECS)
            .map(|(_, at)| *at)
            .filter(|&at| {
                let audio = self.opened[at].audio_bytes;
                let size = size_of(entry.bytes, self.files[at].bytes, audio, Length::Same);
                matches!(size, Size::Same | Size::Retagged)
            })
            .collect()
    }

    /// Find the files with each word of these tracks' names, in any spelling,
    /// once for all of them: this is the slow part, and is shared out.
    fn ask<'m>(&mut self, queue: impl Iterator<Item = &'m Missing>) {
        let wanted: BTreeSet<String> = queue
            .flat_map(|entry| [Name::new(&entry.title), Name::new(&entry.artist)])
            .flat_map(|name| name.needed().to_vec())
            .collect();
        let words = &self.words;
        let files_with = |word: String| {
            let first = word.chars().next().unwrap_or_default();
            let long = word.chars().count();
            let mut having: Vec<usize> = (long.saturating_sub(fuzzy::MOST_SLACK)
                ..=long + fuzzy::MOST_SLACK)
                .filter_map(|long| words.get(&(first, long)))
                .flatten()
                .filter(|(other, _)| fuzzy::alike(&word, other))
                .flat_map(|(_, at)| at.iter().copied())
                .collect();
            having.sort_unstable();
            having.dedup();
            (word, having)
        };
        self.asked = wanted.into_par_iter().map(files_with).collect();
    }

    /// The files with every word of `names`, in order. Each has to have been
    /// among those [`Index::ask`]ed about.
    fn files_with(&self, names: &[Name]) -> Vec<usize> {
        let wanted = names.iter().flat_map(Name::needed);
        // From the rarest word: a name with "love" in it is looked for among
        // the few files with the rest of it, not the thousands with that.
        let mut each: Vec<&[usize]> =
            wanted.map(|word| self.asked.get(word).map_or(&[][..], Vec::as_slice)).collect();
        each.sort_by_key(|having| having.len());
        let Some((rarest, others)) = each.split_first() else { return Vec::new() };
        let in_all = |at: &&usize| others.iter().all(|having| having.binary_search(at).is_ok());
        rarest.iter().filter(in_all).copied().collect()
    }
}

/// Whether a title says too little to look for in a path. One short word
/// ("Intro") is in half the file names on a drive, and says nothing without an
/// artist beside it.
fn too_short(title: &str, artist: &str) -> bool {
    title.len() < 4 || artist.is_empty()
}

/// Put a file in a hole: point a track at where its file is now, or bring a
/// wanted record in as a track with everything it carried. Returns the
/// track's id.
///
/// A [`Gap::Wanted`] is removed from [`Library::wanted`], which moves every
/// later one down a place: settle several in descending order, and build the
/// queue again after.
pub fn settle(library: &mut Library, gap: Gap, path: &Path) -> Option<u32> {
    match gap {
        Gap::Track(id) => {
            let track = library.get_mut(id)?;
            track.path = path.to_path_buf();
            Some(id)
        }
        Gap::Wanted(at) => {
            if at >= library.wanted.len() {
                return None;
            }
            let wanted = library.wanted.remove(at);
            let id = library.add(path);
            let track = library.get_mut(id)?;
            if track.artist.trim().is_empty() {
                track.artist = wanted.artist.clone();
            }
            if track.title.trim().is_empty()
                || track.path.file_stem().is_some_and(|stem| *stem == *track.title)
            {
                track.title = wanted.title.clone();
            }
            if track.album.trim().is_empty() {
                track.album = wanted.album.clone();
            }
            track.play_count = track.play_count.max(wanted.play_count);
            if track.key.trim().is_empty() && !wanted.key.is_empty() {
                track.key = wanted.key.clone();
                track.from_rekordbox.key = true;
            }
            if !track.has_grid && wanted.bpm > 0.0 {
                track.bpm = wanted.bpm;
                track.has_grid = true;
                track.from_rekordbox.grid = true;
            }
            // Cue times are from the stream, and a bought file is the same
            // master more often than not; where it is not, a look at the
            // waveform says so at once, and that is less work than placing
            // eight cues again.
            if track.cues.is_empty() && !wanted.cues.is_empty() {
                track.cues = wanted.cues.clone();
                // Set by a list from before it was kept whose they were, too.
                track.cues.iter_mut().for_each(|cue| cue.yours = true);
                track.from_rekordbox.cues = true;
            }
            for tag in &wanted.tags {
                if !track.tags.contains(tag) {
                    track.tags.push(tag.clone());
                }
            }
            track.tags.sort();
            for (folder, name) in &wanted.playlists {
                match library.playlists.iter_mut().find(|p| &p.name == name && &p.folder == folder)
                {
                    Some(list) if !list.tracks.contains(&id) => list.tracks.push(id),
                    Some(_) => {}
                    None => library.playlists.push(crate::library::Playlist {
                        name: name.clone(),
                        folder: folder.clone(),
                        tracks: vec![id],
                    }),
                }
            }
            Some(id)
        }
    }
}

/// The audio files a search turned up that are neither a missing track's
/// nor already in the collection: what "add any music found" adds.
///
/// A file is left out when it is a candidate for a missing track, even only a
/// lead, because adding it would make the track it probably is a second time
/// and leave the hole open. It is left out too when it has the name and size
/// of a track the collection already has, which [`search`] takes as the same
/// file: a copy on a backup drive is not new music.
///
/// `known` is every track's file and size, from [`known`].
pub fn others(known: &[OnDisk], files: &[OnDisk], candidates: &[Candidate]) -> Vec<PathBuf> {
    let claimed: std::collections::HashSet<&Path> =
        candidates.iter().map(|c| c.path.as_path()).collect();
    let copies: std::collections::HashSet<(String, u64)> = known
        .iter()
        .filter(|t| t.bytes > 0)
        .filter_map(|t| Some((t.path.file_name()?.to_string_lossy().to_lowercase(), t.bytes)))
        .collect();
    let known: std::collections::HashSet<&Path> = known.iter().map(|t| t.path.as_path()).collect();
    let mut found: Vec<PathBuf> = files
        .iter()
        .filter(|f| !claimed.contains(f.path.as_path()) && !known.contains(f.path.as_path()))
        .filter(|f| {
            let name = f.path.file_name().map(|n| n.to_string_lossy().to_lowercase());
            !name.is_some_and(|name| copies.contains(&(name, f.bytes)))
        })
        .map(|f| f.path.clone())
        .collect();
    found.sort();
    found
}

/// Every track's file and the size it had when it was read, for [`others`].
pub fn known(library: &Library) -> Vec<OnDisk> {
    library.tracks.iter().map(|t| OnDisk { path: t.path.clone(), bytes: t.bytes }).collect()
}

/// Lower case, letters and digits, single spaces.
pub fn simplify(text: &str) -> String {
    let mut out = String::new();
    for word in text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(word.chars().flat_map(char::to_lowercase));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a search finds where no file can be opened.
    fn match_up(queue: &[Missing], files: &[OnDisk]) -> Vec<Candidate> {
        look(queue, files, &|_| None, &|_| None).into_iter().map(|(c, _)| c).collect()
    }

    fn look(
        queue: &[Missing],
        files: &[OnDisk],
        open: &(dyn Fn(&Path) -> Option<Opened> + Sync),
        hash: &dyn Fn(&Path) -> Option<String>,
    ) -> Vec<(Candidate, Seen)> {
        let reader = Reader { open, hash, stop: &|| false, progress: &|_, _| {} };
        search(queue, files, &reader).unwrap()
    }

    fn tagged(artist: &str, title: &str, secs: f64, audio_bytes: u64) -> Option<Opened> {
        Some(Opened {
            tags: Some(booth_cli::tag::Metadata {
                artist: Some(artist.into()),
                title: Some(title.into()),
                ..Default::default()
            }),
            secs: (secs > 0.0).then_some(secs),
            audio_bytes: (audio_bytes > 0).then_some(audio_bytes),
        })
    }

    fn here() -> Here {
        Here { home: PathBuf::from("/Users/dj"), volumes: vec![PathBuf::from("/Volumes/STICK")] }
    }

    #[test]
    fn a_path_says_which_drive_or_computer_to_fetch_it_from() {
        let at = |was: &str| whereabouts(was, &here());
        assert_eq!(
            at("/Volumes/polyclef02/music/a.flac"),
            Whereabouts::Drive { name: "polyclef02".into() }
        );
        assert_eq!(at("/Volumes/STICK/a.flac"), Whereabouts::Gone, "that drive is plugged in");
        assert_eq!(
            at("/Contents/Loopmasters/UnknownAlbum/Demo Track 1.mp3"),
            Whereabouts::PlayerDrive
        );
        assert_eq!(
            at("/Users/haley/Music/a.mp3"),
            Whereabouts::OtherComputer { owner: "haley's home folder".into() }
        );
        assert_eq!(at("/Users/dj/Music/a.mp3"), Whereabouts::Gone, "this computer's own");
        assert_eq!(
            at("/v4/catalog/tracks/3661838/"),
            Whereabouts::Streaming { service: "Beatport".into() }
        );
        assert_eq!(at("tidal:tracks:71866290"), Whereabouts::Streaming { service: "TIDAL".into() });
        assert_eq!(
            at("/contents_478273883/x/y.flac"),
            Whereabouts::Streaming { service: "rekordbox cloud".into() }
        );
        assert_eq!(at("qobuz:tracks:9"), Whereabouts::Streaming { service: String::new() });
    }

    #[test]
    fn a_stream_is_told_from_a_file_that_has_gone_and_from_a_cloud_upload() {
        for was in ["/v4/catalog/tracks/1/", "tidal:tracks:7", "soundcloud:tracks:7", "qobuz:7"] {
            assert!(is_stream(was), "{was}");
        }
        for was in ["/contents_478273883/x/y.flac", "/Volumes/a/b.flac", "C:/Music/b.flac", ""] {
            assert!(!is_stream(was), "{was}");
        }
    }

    #[test]
    fn the_queue_puts_the_best_rated_then_the_most_played_first() {
        let mut library = Library::new();
        for (path, stars, plays) in [
            ("/gone/a.flac", 0, 50),
            ("/gone/b.flac", 5, 1),
            ("/here/c.flac", 5, 99),
            ("/gone/d.flac", 5, 9),
        ] {
            let id = library.add(Path::new(path));
            let track = library.get_mut(id).unwrap();
            track.play_count = plays;
            if stars > 0 {
                track.tags.push(format!("{stars}\u{2605}"));
            }
        }
        library.wanted.push(Wanted {
            title: "Streamed".into(),
            rating: 4,
            play_count: 200,
            was: "/v4/catalog/tracks/1/".into(),
            ..Wanted::default()
        });

        let queue = queue(&library, Path::new(""), &here(), |path| path.starts_with("/here"));
        let order: Vec<&str> = queue.iter().map(|m| m.was.as_str()).collect();
        assert_eq!(
            order,
            ["/gone/d.flac", "/gone/b.flac", "/v4/catalog/tracks/1/", "/gone/a.flac"],
            "five stars first, the more played of those first, and a file that is there not at all"
        );
    }

    /// A collection of files by path, each with the hash of its audio.
    fn holding(files: &[(&str, &str)]) -> Library {
        let mut library = Library::new();
        for (path, hash) in files {
            let id = library.add(Path::new(path));
            library.get_mut(id).unwrap().audio_hash = hash.to_string();
        }
        library
    }

    #[test]
    fn a_copy_on_a_drive_is_not_missing_while_the_collection_has_the_same_audio() {
        let library = holding(&[
            ("/Volumes/OLD/a.flac", "A"),
            ("/Users/dj/Music/a.flac", "A"),
            ("/Volumes/OLD/b.flac", "B"),
            ("/Users/dj/Music/b.flac", "OTHER"),
            // Never read, either of them, so nothing says they are the same.
            ("/Volumes/OLD/c.flac", ""),
            ("/Users/dj/Music/c.flac", ""),
        ]);
        let missing = |there: &dyn Fn(&Path) -> bool| -> Vec<String> {
            queue(&library, Path::new(""), &here(), there).into_iter().map(|m| m.was).collect()
        };
        let mut found = missing(&|p| p.starts_with("/Users"));
        found.sort();
        assert_eq!(found, ["/Volumes/OLD/b.flac", "/Volumes/OLD/c.flac"]);
        // With the collection's own gone as well, both are.
        assert!(missing(&|_| false).contains(&"/Volumes/OLD/a.flac".to_string()));
    }

    #[test]
    fn a_library_folder_on_a_drive_is_the_collection_and_not_a_copy_of_it() {
        let library =
            holding(&[("/Volumes/OLD/a.flac", "A"), ("/Volumes/MUSIC/Booth/a.flac", "A")]);
        let copies = |at: &str| drive_copies(&library, Path::new(at), |_| true);
        assert_eq!(copies("/Volumes/MUSIC/Booth"), HashMap::from([(1, 2)]));
        assert!(copies("/Users/dj/Music").is_empty(), "two drives, and neither is the collection");
    }

    #[test]
    fn the_same_name_and_size_is_sure_and_a_name_with_the_words_is_only_a_lead() {
        let entry = |gap, was: &str, artist: &str, title: &str, bytes| Missing {
            gap,
            artist: artist.into(),
            title: title.into(),
            album: String::new(),
            duration_secs: 0.0,
            rating: 0,
            play_count: 0,
            was: was.into(),
            whereabouts: Whereabouts::Gone,
            bytes,
            original: String::new(),
            audio_hash: String::new(),
        };
        let queue = [
            entry(Gap::Track(1), "/old/Sirens.flac", "Peverelist", "Sirens", 1000),
            entry(Gap::Track(2), "/old/track03.mp3", "Kerri Chandler", "Bar A Thym", 0),
            entry(Gap::Track(3), "/old/Intro.mp3", "", "Intro", 0),
        ];
        let files = [
            OnDisk { path: "/Volumes/X/Music/Sirens.flac".into(), bytes: 1000 },
            OnDisk { path: "/Users/dj/Music/Kerri Chandler - Bar A Thym.mp3".into(), bytes: 5 },
            OnDisk { path: "/Users/dj/Music/Somebody - Intro (Edit).mp3".into(), bytes: 5 },
        ];
        let found: Vec<(Gap, PathBuf, bool)> =
            match_up(&queue, &files).into_iter().map(|c| (c.gap, c.path, c.sure)).collect();
        assert_eq!(
            found,
            [
                (Gap::Track(1), "/Volumes/X/Music/Sirens.flac".into(), true),
                (Gap::Track(2), "/Users/dj/Music/Kerri Chandler - Bar A Thym.mp3".into(), false),
            ],
            "and a one-word title with no artist matches nothing"
        );
    }

    #[test]
    fn a_wanted_record_arrives_with_its_prep_and_its_playlists() {
        let mut library = Library::new();
        library.wanted.push(Wanted {
            artist: "Peverelist".into(),
            title: "Sirens".into(),
            key: "8A".into(),
            bpm: 140.0,
            play_count: 12,
            cues: vec![CueMark {
                letter: 4,
                time_ms: 60_000,
                label: "drop".into(),
                color: [0, 0, 0],
                loop_end_ms: None,
                yours: false,
            }],
            tags: vec!["5\u{2605}".into()],
            was: "/v4/catalog/tracks/1/".into(),
            playlists: vec![("2026".into(), "March".into())],
            ..Wanted::default()
        });

        let id = settle(&mut library, Gap::Wanted(0), Path::new("/Users/dj/Downloads/Sirens.flac"))
            .unwrap();
        assert!(library.wanted.is_empty(), "no longer wanted");
        let track = library.get(id).unwrap();
        assert_eq!(track.title, "Sirens");
        assert_eq!(track.key, "8A");
        assert!(track.has_grid);
        assert_eq!(track.cues.len(), 1);
        assert_eq!(rating_of(track), 5);
        assert!(track.from_rekordbox.cues, "kept when Booth analyses it");
        assert_eq!(library.playlists[0].tracks, vec![id]);
    }

    #[test]
    fn a_cloud_upload_is_found_by_its_original_name_and_size() {
        let queue = [Missing {
            gap: Gap::Wanted(0),
            artist: "Gigi D'Agostino".into(),
            title: "You Spin Me Round".into(),
            album: String::new(),
            duration_secs: 0.0,
            rating: 0,
            play_count: 0,
            was: "/contents_774254372/gigi d'agostino/tecno fes 2/066. gigi d'agostino - you spin me round (l.flac".into(),
            whereabouts: Whereabouts::Streaming { service: "rekordbox cloud".into() },
            bytes: 30_011_508,
            original: "/Users/j/Music/Playlists/066. Gigi D'Agostino - You Spin Me Round (Like A Record).flac".into(),
            audio_hash: String::new(),
        }];
        let files = [OnDisk {
            path: "/Users/dj/Library/CloudStorage/Dropbox/rekordbox/066. Gigi D'Agostino - You Spin Me Round (Like A Record).flac".into(),
            bytes: 30_011_508,
        }];
        let found = match_up(&queue, &files);
        assert_eq!(found.len(), 1);
        assert!(found[0].sure, "the same name and size: {found:?}");
    }

    #[test]
    #[cfg(unix)]
    fn the_link_macos_keeps_to_its_own_disk_is_not_a_drive_to_search() {
        let root = std::env::temp_dir().join(format!("booth-boot-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, stick) = (root.join("home"), root.join("Volumes/STICK"));
        std::fs::create_dir_all(home.join("Music")).unwrap();
        std::fs::create_dir_all(&stick).unwrap();
        let link = root.join("Volumes/Macintosh HD");
        std::os::unix::fs::symlink("/", &link).unwrap();
        let here = Here { home: home.clone(), volumes: vec![link, stick.clone()] };
        assert_eq!(search_roots(&here, &home.join("Music")), [stick, home.join("Music")]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_cloud_folder_is_where_the_dropbox_and_google_drive_apps_keep_it() {
        let home = std::env::temp_dir().join(format!("booth-cloud-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("Library/CloudStorage/Dropbox")).unwrap();
        std::fs::create_dir_all(home.join("Library/CloudStorage/GoogleDrive-dj@example.com"))
            .unwrap();
        std::fs::create_dir_all(home.join("Library/CloudStorage/OneDrive-Personal")).unwrap();
        let here = Here { home: home.clone(), volumes: Vec::new() };
        let mut found = cloud_folders(&here);
        found.sort();
        assert_eq!(
            found,
            [
                home.join("Library/CloudStorage/Dropbox"),
                home.join("Library/CloudStorage/GoogleDrive-dj@example.com"),
            ]
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_walk_finds_audio_and_leaves_out_hidden_folders_and_companions() {
        let root = std::env::temp_dir().join(format!("booth-missing-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Artist/Album")).unwrap();
        std::fs::create_dir_all(root.join(".Trashes")).unwrap();
        std::fs::write(root.join("Artist/Album/a.flac"), b"abc").unwrap();
        std::fs::write(root.join("Artist/Album/._a.flac"), b"x").unwrap();
        std::fs::write(root.join("Artist/Album/cover.jpg"), b"x").unwrap();
        std::fs::write(root.join(".Trashes/b.flac"), b"x").unwrap();

        let found = walk(std::slice::from_ref(&root), &|| false);
        assert_eq!(found, [OnDisk { path: root.join("Artist/Album/a.flac"), bytes: 3 }]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_music_that_is_no_missing_track_and_not_already_here_counts_as_other() {
        let mut library = Library::new();
        let gone = library.add(Path::new("/old/Sirens.flac"));
        library.get_mut(gone).unwrap().bytes = 1000;
        let here = library.add(Path::new("/Users/dj/Music/Kept.flac"));
        library.get_mut(here).unwrap().bytes = 70;
        let files = [
            OnDisk { path: "/Volumes/X/Sirens.flac".into(), bytes: 1000 },
            OnDisk { path: "/Users/dj/Music/Kept.flac".into(), bytes: 70 },
            OnDisk { path: "/Volumes/X/backup/kept.flac".into(), bytes: 70 },
            OnDisk { path: "/Volumes/X/New One.flac".into(), bytes: 5 },
            OnDisk { path: "/Volumes/X/A Lead.flac".into(), bytes: 5 },
        ];
        let candidate = |gap, path: &str, sure| Candidate {
            gap,
            path: path.into(),
            sure,
            confidence: 0.0,
            why: String::new(),
            doubt: None,
            same_audio: false,
            owner: None,
        };
        let candidates = [
            candidate(Gap::Track(gone), "/Volumes/X/Sirens.flac", true),
            candidate(Gap::Track(99), "/Volumes/X/A Lead.flac", false),
        ];
        assert_eq!(
            others(&known(&library), &files, &candidates),
            [PathBuf::from("/Volumes/X/New One.flac")],
            "not a find, not a lead, not a track already here, and not a copy of one"
        );
    }

    /// What the collection itself has of the missing tracks, every file of it
    /// there but for what was under `/gone`.
    fn have(library: &Library) -> Vec<(u32, Candidate)> {
        let there = |path: &Path| !path.starts_with("/gone");
        let queue = queue(library, Path::new(""), &here(), there);
        let found = in_collection(&queue, owned(library), there, &|| false).unwrap();
        let id = |gap| match gap {
            Gap::Track(id) => id,
            Gap::Wanted(_) => 0,
        };
        found.into_iter().map(|(c, _)| (id(c.gap), c)).collect()
    }

    fn put(library: &mut Library, path: &str, artist: &str, title: &str, secs: f64) -> u32 {
        let id = library.add(Path::new(path));
        let track = library.get_mut(id).unwrap();
        (track.artist, track.title) = (artist.into(), title.into());
        track.duration_secs = secs;
        id
    }

    #[test]
    fn a_missing_track_is_found_in_the_collection_wherever_its_copy_is_kept() {
        // Not Music, not Downloads, not a drive: nowhere a search walks.
        let mut library = Library::new();
        let gone = put(&mut library, "/gone/a.mp3", "Batu", "Marius", 300.0);
        put(&mut library, "/Users/dj/Desktop/x.mp3", "Batu", "Marius", 300.4);
        put(&mut library, "/Users/dj/Desktop/y.mp3", "Bruce", "Steals", 300.2);
        let found = have(&library);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, gone);
        assert_eq!(found[0].1.path, Path::new("/Users/dj/Desktop/x.mp3"));
        assert!(found[0].1.confidence > 0.9, "{}", found[0].1.describe());
    }

    #[test]
    fn the_same_signature_finds_a_track_whatever_either_is_called() {
        let mut library = Library::new();
        let gone = put(&mut library, "/gone/01.mp3", "", "01", 300.0);
        let copy = put(&mut library, "/Users/dj/x.mp3", "Batu", "Marius", 300.0);
        for id in [gone, copy] {
            let track = library.get_mut(id).unwrap();
            (track.audio_hash, track.bytes) = ("same".into(), 9_000_000);
        }
        let found = have(&library);
        assert_eq!(found.len(), 1);
        assert!(found[0].1.same_audio && found[0].1.confidence > 0.99);
    }

    #[test]
    fn a_track_whose_artist_is_blank_or_shorter_is_found_by_its_title_and_length() {
        for (artist, title) in [
            ("", "Latch Forever"),
            ("Disclosure, Sam Smith", "Latch Forever"),
            ("", "Disclosure - Latch Forever"),
        ] {
            let mut library = Library::new();
            put(&mut library, "/gone/a.mp3", artist, title, 255.0);
            put(&mut library, "/Users/dj/x.mp3", "Disclosure", "Latch Forever", 255.6);
            let found = have(&library);
            assert_eq!(found.len(), 1, "{artist} / {title}");
            assert!(found[0].1.confidence > 0.7, "{}", found[0].1.describe());
        }
    }

    #[test]
    fn a_title_two_artists_share_and_another_length_or_mix_are_not_found() {
        for (artist, title, secs) in [
            ("Someone Else", "Latch Forever", 255.0),
            ("", "Latch Forever", 301.0),
            ("Disclosure", "Latch Forever (Dub)", 255.0),
        ] {
            let mut library = Library::new();
            put(&mut library, "/gone/a.mp3", artist, title, secs);
            put(&mut library, "/Users/dj/x.mp3", "Disclosure", "Latch Forever", 255.0);
            assert_eq!(have(&library), [], "{artist} / {title}");
        }
    }

    #[test]
    fn a_track_on_a_drive_that_is_away_is_not_missing_while_another_drive_has_it() {
        let library = holding(&[
            ("/Volumes/STICK/a.mp3", "a"),
            ("/Volumes/MUSIC/a.mp3", "a"),
            ("/Volumes/STICK/b.mp3", "b"),
        ]);
        let away = |path: &Path| !path.starts_with("/Volumes/STICK");
        assert_eq!(drive_copies(&library, Path::new(""), away), HashMap::from([(1, 2)]));
        let both = drive_copies(&library, Path::new(""), |_| true);
        assert_eq!(both, HashMap::new(), "both here, and neither is known to be the collection");
    }

    #[test]
    fn of_a_file_and_its_copy_the_one_the_collection_has_is_kept() {
        let same = |path, confidence, owner| Candidate {
            same_audio: true,
            owner,
            ..found(1, path, confidence)
        };
        let mut kept = HashMap::new();
        keep_find(&mut kept, "/a".into(), same("/mine", 0.98, Some(7)));
        keep_find(&mut kept, "/a".into(), same("/stray", 0.99, None));
        assert_eq!(kept["/a"], same("/mine", 0.98, Some(7)), "and without doubt");
    }

    fn gone(was: &str, artist: &str, title: &str, bytes: u64, audio_hash: &str) -> Missing {
        Missing {
            gap: Gap::Track(1),
            artist: artist.into(),
            title: title.into(),
            album: String::new(),
            duration_secs: 0.0,
            rating: 0,
            play_count: 0,
            was: was.into(),
            whereabouts: Whereabouts::Gone,
            bytes,
            original: String::new(),
            audio_hash: audio_hash.into(),
        }
    }

    fn sure_of(
        entry: &Missing,
        path: &str,
        bytes: u64,
        tags: Option<(&str, &str)>,
        audio: Option<&str>,
    ) -> f32 {
        weigh(&evidence(
            entry,
            &OnDisk { path: path.into(), bytes },
            &Read { tags, audio_hash: audio, ..Read::default() },
        ))
        .0
    }

    #[test]
    fn the_same_name_and_size_is_over_ninety_nine_percent_and_a_name_alone_is_under_a_quarter() {
        let entry = gone(
            "/Users/dj/Music/Peverelist/Jarvik/Sirens.flac",
            "Peverelist",
            "Sirens",
            30_000_000,
            "",
        );
        let sure = sure_of(&entry, "/Volumes/X/Other/Sirens.flac", 30_000_000, None, None);
        assert!(sure > 0.99, "{sure}");
        let lead =
            sure_of(&entry, "/Volumes/X/Peverelist - Sirens (Edit).mp3", 9_000_000, None, None);
        assert!(lead < 0.25, "{lead}");
    }

    #[test]
    fn audio_that_hashes_the_same_outweighs_a_new_name_and_new_tags() {
        let entry = gone("/old/Sirens.flac", "Peverelist", "Sirens", 30_000_000, "abc");
        let renamed = sure_of(
            &entry,
            "/Volumes/X/track01.flac",
            30_001_200,
            Some(("P.", "Sirens (VIP)")),
            Some("abc"),
        );
        assert!(renamed > 0.99, "{renamed}");
        let other = sure_of(&entry, "/Volumes/X/Sirens.flac", 60_000_000, None, Some("def"));
        assert!(other < 0.5, "the right name and another rip: {other}");
    }

    #[test]
    fn a_converted_file_scores_as_well_as_it_was_measured_and_is_never_relinked_unasked() {
        let mut entry = gone("/old/A1 Rip.flac", "Peverelist", "Sirens", 30_000_000, "abc");
        entry.duration_secs = 372.0;
        let sure = |path: &str, tags, secs| {
            let file = OnDisk { path: path.into(), bytes: 9_000_000 };
            weigh(&evidence(&entry, &file, &Read { tags, secs, ..Read::default() })).0
        };
        let tags = Some(("Peverelist", "Sirens"));
        let unmeasured = sure("/x/A1 Rip.mp3", tags, None);
        assert!((0.89..0.95).contains(&unmeasured), "right 96 times in 100: {unmeasured}");
        let all = sure("/x/Peverelist/A1 Rip.mp3", tags, Some(372.0));
        assert!((0.9..0.95).contains(&all), "everything agrees but the encoding: {all}");
        assert!(sure("/x/A1 Rip.mp3", None, None) > 0.5, "its name and nothing against it");
        assert!(sure("/x/A1 Rip.mp3", Some(("Batu", "Marius")), Some(200.0)) < 0.2);
    }

    #[test]
    fn audio_known_to_be_another_encoding_is_never_relinked_unasked_whatever_else_agrees() {
        let entry = gone("/old/P/J/Sirens.flac", "Peverelist", "Sirens", 30_000_000, "abc");
        let sure = |audio| {
            let tags = Some(("Peverelist", "Sirens"));
            sure_of(&entry, "/x/P/J/Sirens.flac", 30_001_200, tags, audio)
        };
        assert!(sure(None) > 0.99);
        assert!(sure(Some("def")) < 0.95);
    }

    #[test]
    fn a_converted_file_with_no_tags_is_found_by_its_name_and_a_track_number_is_no_name() {
        let queue = [
            gone("/old/A1 Rip.flac", "Peverelist", "Sirens", 30, ""),
            Missing { gap: Gap::Track(2), ..gone("/old/Track 01.flac", "Batu", "Marius", 30, "") },
        ];
        let files = [
            OnDisk { path: "/x/A1 Rip.mp3".into(), bytes: 9 },
            OnDisk { path: "/x/Track 01.mp3".into(), bytes: 9 },
        ];
        let found = match_up(&queue, &files);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].path, files[0].path);
        assert!(found[0].why.contains("the same name in another format"), "{}", found[0].why);
    }

    #[test]
    fn of_two_converted_files_the_likelier_is_offered_without_doubt() {
        let mut entry = gone("/old/Sirens.flac", "Peverelist", "Sirens", 30_000_000, "");
        entry.duration_secs = 372.0;
        let files = [
            OnDisk { path: "/x/a/Sirens.mp3".into(), bytes: 9 },
            OnDisk { path: "/x/b/Sirens.mp3".into(), bytes: 8 },
        ];
        // The first agrees on its tags alone, which with the name is all but
        // enough to reach the most either can come to.
        let open = |path: &Path| {
            let secs = if path.starts_with("/x/b") { 372.0 } else { 0.0 };
            tagged("Peverelist", "Sirens", secs, 0)
        };
        let reader = Reader { open: &open, hash: &|_| None, stop: &|| false, progress: &|_, _| {} };
        let found = search(&[entry], &files, &reader).unwrap();
        assert_eq!(found[0].0.path, files[1].path);
        assert_eq!(found[0].0.doubt, None);
    }

    #[test]
    fn agreeing_tags_and_a_folder_that_moved_whole_lift_a_lead_and_contrary_tags_sink_it() {
        let entry =
            gone("/Users/dj/Music/Peverelist/Jarvik/03.flac", "Peverelist", "Sirens", 0, "");
        let bare = sure_of(&entry, "/Volumes/X/Peverelist - Sirens.flac", 9, None, None);
        let backed = sure_of(
            &entry,
            "/Volumes/X/Peverelist/Jarvik/Peverelist - Sirens.flac",
            9,
            Some(("Peverelist", "Sirens")),
            None,
        );
        let contrary = sure_of(
            &entry,
            "/Volumes/X/Peverelist - Sirens.flac",
            9,
            Some(("Peverelist", "Erosion")),
            None,
        );
        assert!(contrary < bare && bare < backed, "{contrary} < {bare} < {backed}");
        assert!(backed > 0.9, "{backed}");
    }

    #[test]
    fn the_same_length_adds_a_point_and_another_length_takes_two_away() {
        let mut entry = gone("/old/Sirens.flac", "Peverelist", "Sirens", 10_000_000, "");
        entry.duration_secs = 372.0;
        let file = OnDisk { path: "/x/Sirens.flac".into(), bytes: 10_150_000 };
        let odds = |entry: &Missing, secs| {
            let sure = weigh(&evidence(entry, &file, &Read { secs, ..Read::default() })).0;
            (sure / (1.0 - sure)).ln()
        };
        let unknown = odds(&entry, None);
        // rekordbox cuts 372.98 to 372, and an encoder pads the end.
        assert!((odds(&entry, Some(373.05)) - unknown - 1.0).abs() < 0.001);
        assert!((odds(&entry, Some(380.0)) - unknown + 2.0).abs() < 0.001);
        entry.duration_secs = 0.0;
        assert!((odds(&entry, Some(0.5)) - unknown).abs() < 0.001, "nothing to compare with");
    }

    #[test]
    fn the_same_length_is_worth_three_where_any_one_name_agrees_too() {
        let mut entry = gone("/old/03.flac", "Björk", "Hyperballad", 0, "");
        entry.album = "Post".into();
        entry.duration_secs = 321.0;
        let file = OnDisk { path: "/x/a.flac".into(), bytes: 9 };
        let worth = |entry: &Missing, artist, title, album| {
            let odds = |secs| {
                let read = Read { tags: Some((artist, title)), album, secs, ..Read::default() };
                let sure = weigh(&evidence(entry, &file, &read)).0;
                (sure / (1.0 - sure)).ln()
            };
            (odds(Some(321.4)) - odds(None)).round() as i32
        };
        assert_eq!(worth(&entry, "", "Hyperbalad", None), 3, "the title");
        assert_eq!(worth(&entry, "Bjork", "Track 3", None), 3, "the artist");
        assert_eq!(worth(&entry, "", "Track 3", Some("Post")), 3, "the album");
        assert_eq!(worth(&entry, "Somebody", "Track 3", Some("Debut")), 1, "none of them");
        entry.album = "Unknown Album".into();
        assert_eq!(worth(&entry, "", "Track 3", Some("Unknown Album")), 1, "no name at all");
    }

    #[test]
    fn a_size_that_tags_alone_could_have_changed_is_told_from_one_merely_near() {
        let size = |now, audio| size_of(10_000_000, now, audio, Length::Unknown);
        assert_eq!(size(10_000_000, None), Size::Same);
        assert_eq!(size(10_005_000, Some(9_990_000)), Size::Retagged);
        assert_eq!(size(9_995_000, Some(9_990_000)), Size::Retagged, "tags taken out");
        assert_eq!(size(13_000_000, Some(9_990_000)), Size::Retagged, "a large picture put in");
        assert_eq!(size(10_005_000, Some(10_001_000)), Size::Close, "the audio alone is larger");
        assert_eq!(size(10_150_000, None), Size::Close);
        assert_eq!(size(9_850_000, Some(9_800_000)), Size::Close, "more than tags' worth gone");
        assert_eq!(size(13_000_000, Some(12_990_000)), Size::Different);
        assert_eq!(
            size_of(10_000_000, 10_005_000, Some(9_990_000), Length::Different),
            Size::Close,
            "no tag makes a record longer"
        );
    }

    #[test]
    fn a_nearer_size_is_worth_more() {
        let entry = gone("/old/Sirens.flac", "Peverelist", "Sirens", 10_000_000, "");
        let odds = |bytes| {
            let sure = sure_of(&entry, "/x/Sirens.flac", bytes, None, None);
            ((sure / (1.0 - sure)).ln() * 10.0).round() / 10.0
        };
        let unknown = odds(0);
        let over = [10_000_000, 10_020_000, 10_150_000, 13_000_000].map(|b| odds(b) - unknown);
        for (got, want) in over.iter().zip([4.0, 2.0, 0.5, -1.5]) {
            assert!((got - want).abs() < 0.05, "{over:?}");
        }
    }

    #[test]
    fn tags_spelt_another_way_add_a_point_where_the_same_letters_add_two() {
        let entry = gone("/old/03.flac", "Björk", "Hyperballad", 0, "");
        let said = |artist, title| {
            let file = OnDisk { path: "/x/a.flac".into(), bytes: 9 };
            let e =
                evidence(&entry, &file, &Read { tags: Some((artist, title)), ..Read::default() });
            let sure = weigh(&e).0;
            (e.tags, ((sure / (1.0 - sure)).ln() + 1.7).round() as i32)
        };
        assert_eq!(said("Björk", "Hyperballad"), (Tags::Agree, 2));
        assert_eq!(said("Bjork", "Hyper-ballad (Original Mix)"), (Tags::Alike, 1));
        assert_eq!(said("Somebody", "Hyperbalad"), (Tags::TitleOnly, 1));
        assert_eq!(said("Björk", "Hyperballad (Dub)"), (Tags::Disagree, -2));
    }

    #[test]
    fn a_misspelt_file_name_is_found_and_the_likeliest_of_several_is_offered() {
        let queue = [gone("/old/03.flac", "Kerri Chandler", "Bar A Thym", 0, "")];
        let files = [
            OnDisk { path: "/x/Kerri Chandelr/Bar A Thym/01.mp3".into(), bytes: 5 },
            OnDisk { path: "/x/Kerri Chandelr - Bar A Thym.flac".into(), bytes: 5 },
            OnDisk { path: "/x/Kerri Chandelr - Atmosphere.flac".into(), bytes: 5 },
        ];
        let found = match_up(&queue, &files);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, files[1].path, "the one with both in its own name");
        assert!(found[0].why.contains("artist and title in the name"), "{}", found[0].why);
        assert!(match_up(&queue, &files[2..]).is_empty(), "another of theirs is not it");
    }

    #[test]
    fn audio_is_hashed_only_where_name_and_size_left_it_open_and_until_it_matches() {
        let queue = [
            gone("/old/a.flac", "Aba", "Song", 10_000_000, "hash"),
            Missing { gap: Gap::Track(2), ..gone("/old/b.flac", "Bob", "Tune", 20, "hash") },
        ];
        let files = [
            OnDisk { path: "/x/a.flac".into(), bytes: 10_000_000 },
            OnDisk { path: "/x/Bob - Tune.flac".into(), bytes: 5_000_000 },
            OnDisk { path: "/x/more/Bob - Tune.flac".into(), bytes: 6_000_000 },
            OnDisk { path: "/x/most/Bob - Tune.flac".into(), bytes: 7_000_000 },
        ];
        let hashed = std::cell::RefCell::new(Vec::new());
        let found = look(&queue, &files, &|_| None, &|path| {
            hashed.borrow_mut().push(path.to_path_buf());
            Some(if path.starts_with("/x/more") { "hash" } else { "other" }.into())
        });
        assert_eq!(*hashed.borrow(), [files[1].path.clone(), files[2].path.clone()]);
        assert_eq!(found[1].0.path, files[2].path);
        assert!(found[1].0.confidence > 0.99, "{:?}", found[1].0);
        assert!(found[1].0.why.contains("the same audio"), "{}", found[1].0.why);
    }

    #[test]
    fn a_file_renamed_to_nothing_like_it_is_found_by_its_tags() {
        let queue = [gone("/old/Moby - Go.mp3", "Moby", "Go", 9_000_000, "")];
        let files = [
            OnDisk { path: "/x/track01.mp3".into(), bytes: 9_500_000 },
            OnDisk { path: "/x/track02.mp3".into(), bytes: 9_600_000 },
        ];
        let found = look(
            &queue,
            &files,
            &|path| match path.ends_with("track02.mp3") {
                true => tagged("Moby", "Go", 0.0, 0),
                false => tagged("Moby", "Porcelain", 0.0, 0),
            },
            &|_| None,
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0.path, files[1].path);
    }

    #[test]
    fn a_file_renamed_and_retagged_is_found_by_its_audio_and_not_by_its_size_alone() {
        let mut entry = gone("/old/Sirens.mp3", "Peverelist", "Sirens", 9_000_000, "hash");
        entry.duration_secs = 372.6;
        let files = [
            OnDisk { path: "/x/one.mp3".into(), bytes: 9_004_000 },
            OnDisk { path: "/x/two.mp3".into(), bytes: 9_000_000 },
            OnDisk { path: "/x/three.mp3".into(), bytes: 9_002_000 },
        ];
        let open = |path: &Path| {
            let secs = if path.ends_with("three.mp3") { 240.0 } else { 372.62 };
            tagged("P", "S (final)", secs, 8_990_000)
        };
        let hash = |path: &Path| {
            Some(if path.ends_with("one.mp3") { "hash" } else { "other" }.to_string())
        };
        let found = look(std::slice::from_ref(&entry), &files, &open, &hash);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0.path, files[0].path);
        assert!(found[0].0.confidence > 0.9, "{}", found[0].0.describe());

        // Another record of the same size: not it once its audio is compared.
        assert!(look(&[entry.clone()], &files[1..], &open, &hash).is_empty());
        // Never hashed, so nothing can say either way: worth a look, no more.
        entry.audio_hash.clear();
        let found = look(&[entry], &files[1..], &open, &hash);
        assert_eq!(found[0].0.path, files[1].path);
        assert!(found[0].0.confidence <= 0.5, "{}", found[0].0.describe());
    }

    #[test]
    fn the_best_of_several_files_of_one_name_is_offered_not_the_first() {
        let queue = [gone("/old/Intro.mp3", "Batu", "Intro", 9_000_000, "")];
        let files = [
            OnDisk { path: "/x/a/Intro.mp3".into(), bytes: 5_000_000 },
            OnDisk { path: "/x/b/Intro.mp3".into(), bytes: 5_500_000 },
        ];
        let found = look(
            &queue,
            &files,
            &|path| match path.starts_with("/x/b") {
                true => tagged("Batu", "Intro", 0.0, 0),
                false => tagged("Somebody", "Overture", 0.0, 0),
            },
            &|_| None,
        );
        assert_eq!(found[0].0.path, files[1].path);
        assert_eq!(found[0].0.doubt, None, "the other is plainly another record");
    }

    #[test]
    fn two_files_that_fit_nearly_as_well_are_a_question_and_two_copies_are_not() {
        let queue = [gone("/old/Sirens.mp3", "Peverelist", "Sirens", 0, "")];
        let mut files = [
            OnDisk { path: "/x/a/Sirens.mp3".into(), bytes: 9_000_000 },
            OnDisk { path: "/x/b/Sirens.mp3".into(), bytes: 12_000_000 },
        ];
        let found = match_up(&queue, &files);
        assert_eq!(found[0].doubt, Some(Doubt::File(files[1].path.clone())));
        assert!(found[0].describe().contains("Nearly as likely: /x/b/Sirens.mp3"));
        files[1].bytes = files[0].bytes;
        assert_eq!(match_up(&queue, &files)[0].doubt, None, "a backup of the same file");
    }

    #[test]
    fn one_file_that_could_be_either_of_two_records_is_a_question_for_both() {
        let one = gone("/old/a/01.mp3", "Batu", "Marrow", 0, "");
        let two = Missing { gap: Gap::Track(2), ..gone("/old/b/01.mp3", "Bruce", "Steals", 0, "") };
        let files = [OnDisk { path: "/x/01.mp3".into(), bytes: 5_000_000 }];
        let found = match_up(&[one.clone(), two], &files);
        assert_eq!(found[0].doubt, Some(Doubt::Track("Bruce \u{2014} Steals".into())));
        assert_eq!(found[1].doubt, Some(Doubt::Track("Batu \u{2014} Marrow".into())));

        let again = Missing { gap: Gap::Track(2), was: "/older/a/01.mp3".into(), ..one.clone() };
        let found = match_up(&[one, again], &files);
        assert!(found.iter().all(|c| c.doubt.is_none()), "one record in the collection twice");
    }

    #[test]
    fn a_later_search_never_puts_a_worse_find_over_a_better_one() {
        let mut kept = HashMap::new();
        keep_find(&mut kept, "/a".into(), found(1, "/x/good", 0.99));
        keep_find(&mut kept, "/a".into(), found(1, "/y/poor", 0.3));
        assert_eq!(kept["/a"], found(1, "/x/good", 0.99));
        keep_find(&mut kept, "/a".into(), found(1, "/z/near", 0.98));
        assert_eq!(kept["/a"].path, Path::new("/x/good"));
        assert_eq!(kept["/a"].doubt, Some(Doubt::File("/z/near".into())));
        keep_find(&mut kept, "/a".into(), found(1, "/x/good", 0.99));
        assert_eq!(kept["/a"].doubt, None, "the same find, looked at again");
    }

    fn found(gap: u32, path: &str, confidence: f32) -> Candidate {
        Candidate {
            gap: Gap::Track(gap),
            path: path.into(),
            sure: false,
            confidence,
            why: String::new(),
            doubt: None,
            same_audio: false,
            owner: None,
        }
    }

    #[test]
    fn tracks_with_a_find_come_first_surest_first_and_the_rest_keep_their_order() {
        let mut queue: Vec<Missing> =
            ["/a", "/b", "/c", "/d", "/e"].iter().map(|was| gone(was, "A", "T", 0, "")).collect();
        let finds = HashMap::from([
            ("/d".to_string(), found(1, "/x/d", 0.4)),
            ("/b".to_string(), found(1, "/x/b", 0.97)),
        ]);
        finds_first(&mut queue, &finds);
        let order: Vec<&str> = queue.iter().map(|m| m.was.as_str()).collect();
        assert_eq!(order, ["/b", "/d", "/a", "/c", "/e"]);
    }

    #[test]
    fn a_find_in_the_log_carries_the_found_files_tags_and_what_the_track_was_known_by() {
        let mut entry = gone("/old/Peverelist/Sirens.flac", "Peverelist", "Sirens", 1000, "");
        entry.duration_secs = 372.0;
        entry.rating = 5;
        let file = OnDisk { path: "/Volumes/X/Peverelist/Sirens.flac".into(), bytes: 1000 };
        let tags = booth_cli::tag::Metadata {
            artist: Some("Peverelist".into()),
            title: Some("Sirens".into()),
            album: Some("Jarvik".into()),
            genre: Some(" ".into()),
            ..Default::default()
        };
        let e = evidence(
            &entry,
            &file,
            &Read { tags: Some(("Peverelist", "Sirens")), secs: Some(371.6), ..Read::default() },
        );
        let (confidence, why) = weigh(&e);
        let candidate = Candidate {
            gap: entry.gap,
            path: file.path.clone(),
            sure: true,
            confidence,
            why,
            doubt: None,
            same_audio: false,
            owner: None,
        };
        let seen = Seen {
            bytes: 1000,
            tags: Some(tags),
            secs: Some(371.6),
            audio_bytes: Some(900),
            audio_hash: None,
            evidence: Some(e),
        };
        let line = report(&entry, &candidate, &seen);
        for part in [
            "/Volumes/X/Peverelist/Sirens.flac",
            "missing track: artist \"Peverelist\", title \"Sirens\", album ?, length 6:12",
            "was /old/Peverelist/Sirens.flac",
            "size 1000 bytes, 900 bytes of it audio, length 6:12",
            "length Same",
            "album \"Jarvik\"",
            "audio not hashed",
            "size Same",
            "tags Agree",
            "folders in common 1",
            "why: the same name",
        ] {
            assert!(line.contains(part), "{part:?} not in {line}");
        }
        assert!(!line.contains("genre"), "a blank tag is left out: {line}");
        assert!(!line.contains('\n'), "one line: {line}");
    }

    #[test]
    fn the_tally_counts_a_track_found_twice_once_and_bands_what_is_still_waiting() {
        let mut tally = Tally::default();
        for was in ["/a", "/b", "/a", "/c"] {
            tally.found.insert(was.into());
        }
        tally.back.insert("/c".into());
        let waiting = HashMap::from([
            ("/a".to_string(), found(1, "/x/a", 0.95)),
            ("/b".to_string(), found(2, "/x/b", 0.3)),
        ]);
        assert_eq!(
            tally.line(&waiting),
            "3 files found so far, 1 back in the collection, 2 waiting (1 90% sure or more, \
             1 under 50%)"
        );
    }
}
