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
    let cloud = service_of(&from.path.to_string_lossy()) == "rekordbox cloud";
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
        "rekordbox cloud"
    } else {
        ""
    }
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
            Whereabouts::Streaming { service } if service == "rekordbox cloud" => {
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

/// Where `was` is, as this computer sees it.
pub fn whereabouts(was: &str, here: &Here) -> Whereabouts {
    let service = service_of(was);
    let path = Path::new(was);
    if !service.is_empty() {
        return Whereabouts::Streaming { service: service.to_string() };
    }
    if was.starts_with("/Contents/") {
        return Whereabouts::PlayerDrive;
    }
    let parts: Vec<String> =
        path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    // `/Volumes/NAME/…` on a Mac, `/media/USER/NAME/…` and `/run/media/USER/NAME/…`
    // on Linux. Plugged in, it would not be missing, so a drive that is
    // mounted now is not the answer.
    let drive = match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["/", "Volumes", name, ..] => Some(name.to_string()),
        ["/", "media", _, name, ..] => Some(name.to_string()),
        ["/", "run", "media", _, name, ..] => Some(name.to_string()),
        _ => None,
    };
    if let Some(name) = drive {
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
/// say which files are there without making them.
pub fn queue(library: &Library, here: &Here, exists: impl Fn(&Path) -> bool) -> Vec<Missing> {
    let mut found: Vec<Missing> = Vec::new();
    for track in &library.tracks {
        // A stem is not a record anybody bought; its parent is.
        if track.parent.is_some() || track.path.as_os_str().is_empty() || exists(&track.path) {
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
            whereabouts: whereabouts(&wanted.was, here),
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
    roots.retain(|root| !root.as_os_str().is_empty() && root.is_dir());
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
}

impl Candidate {
    /// A candidate weighed on what the path and the size say, before its
    /// tags or its audio have been read.
    pub fn new(entry: &Missing, file: &OnDisk, sure: bool) -> Self {
        let (confidence, why) = weigh(&evidence(entry, file, &Read::default()));
        Self { gap: entry.gap, path: file.path.clone(), sure, confidence, why }
    }

    /// The line a person sees: how sure, and why.
    ///
    /// Rounded down and never past 99%: a heuristic that says "100% sure"
    /// is claiming something no file name or hash can promise, and a find at
    /// 99.6% shown as 100% would read as past any threshold there is.
    pub fn describe(&self) -> String {
        let percent = (self.confidence * 100.0).floor().min(99.0);
        format!("{percent:.0}% sure: {}", self.why)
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
    let tags = match read.tags {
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
/// Each piece of evidence adds to or takes from the log-odds, starting from a
/// prior of about one in eight: a file that turned up with nothing for it but
/// being an audio file somewhere looked is rarely the one. The weights are
/// reasoned, not measured, and are set so that the cases the old rule called
/// sure (name and size) land above 99%, a file whose audio hashes the same
/// lands above 99% whatever it is called and whatever its tags now say, and a
/// name with the right words in it and nothing else stays about one in three.
/// The points for the length, for a name spelt another way and for a size that
/// is near but not the same are Jonathan's.
pub fn weigh(e: &Evidence) -> (f32, String) {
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
            odds -= 1.5;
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
        // Said and not held against it: a header can be wrong about this, and
        // the size and the audio already speak for another file.
        Length::Different => why.push("another length"),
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
    if !e.same_extension {
        why.push("another format");
    }
    let confidence = 1.0 / (1.0 + (-odds).exp());
    let why = match why.is_empty() {
        true => "nothing but where it is".to_string(),
        false => why.join(", "),
    };
    (confidence, why)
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

/// Weigh each candidate again with what reading it says: its tags, and its
/// length and audio hash where the track has them to compare with.
/// `read_tags`, `read_secs`, `audio_bytes` and `hash_audio` are parameters so
/// the tests can answer without files.
///
/// Returns what was read, one per candidate weighed and in the same order:
/// fewer than the candidates if `stop` cut it short.
///
/// The audio is only hashed where the name and size have not settled it,
/// because hashing reads the whole file, and a few hundred leads on a drive
/// at fifty megabytes each is minutes of reading for an answer already had.
pub fn refine(
    queue: &[Missing],
    candidates: &mut [Candidate],
    read_tags: &dyn Fn(&Path) -> Option<booth_cli::tag::Metadata>,
    read_secs: &dyn Fn(&Path) -> Option<f64>,
    audio_bytes: &dyn Fn(&Path) -> Option<u64>,
    hash_audio: &dyn Fn(&Path) -> Option<String>,
    stop: &dyn Fn() -> bool,
) -> Vec<Seen> {
    let mut seen = Vec::with_capacity(candidates.len());
    for candidate in candidates.iter_mut() {
        if stop() {
            break;
        }
        let Some(entry) = queue.iter().find(|m| m.gap == candidate.gap) else {
            seen.push(Seen::default());
            continue;
        };
        let bytes = std::fs::metadata(&candidate.path).map(|m| m.len()).unwrap_or(0);
        let file = OnDisk { path: candidate.path.clone(), bytes };
        let tags = read_tags(&candidate.path);
        let secs = (entry.duration_secs > 0.0).then(|| read_secs(&candidate.path)).flatten();
        let audio_bytes = audio_bytes(&candidate.path);
        let audio = match !entry.audio_hash.is_empty() && !candidate.sure {
            true => hash_audio(&candidate.path),
            false => None,
        };
        let tags_ref = tags.as_ref().map(|t| {
            (t.artist.as_deref().unwrap_or_default(), t.title.as_deref().unwrap_or_default())
        });
        let album = tags.as_ref().and_then(|t| t.album.as_deref());
        let found = evidence(
            entry,
            &file,
            &Read { tags: tags_ref, album, secs, audio_bytes, audio_hash: audio.as_deref() },
        );
        let (confidence, why) = weigh(&found);
        candidate.confidence = confidence;
        candidate.why = why;
        seen.push(Seen {
            bytes,
            tags,
            secs,
            audio_bytes,
            audio_hash: audio,
            evidence: Some(found),
        });
    }
    seen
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
            "same name {}, artist and title in name {}, size {:?}, length {:?}, a name agrees {}, \
             same audio {}, tags {:?}, folders in common {}, same format {}",
            yes(e.same_name),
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

/// The best file on disk for each missing track, where there is one.
pub fn match_up(queue: &[Missing], files: &[OnDisk]) -> Vec<Candidate> {
    let mut by_name: HashMap<String, Vec<&OnDisk>> = HashMap::new();
    let mut simplified: Vec<(String, &OnDisk)> = Vec::with_capacity(files.len());
    for file in files {
        if let Some(name) = file.path.file_name() {
            by_name.entry(name.to_string_lossy().to_lowercase()).or_default().push(file);
        }
        simplified.push((simplify(&file.path.to_string_lossy()), file));
    }

    let mut spelt = Spelt::new(files);
    let mut found = Vec::new();
    for entry in queue {
        // A cloud copy carries the name of the file it was uploaded from;
        // a stream's address is no file name at all.
        let named_by = match entry.original.is_empty() {
            false => entry.original.as_str(),
            true if matches!(entry.whereabouts, Whereabouts::Streaming { .. }) => "",
            true => entry.was.as_str(),
        };
        let name = Path::new(named_by).file_name().map(|n| n.to_string_lossy().to_lowercase());
        let same_name = name.as_ref().and_then(|n| by_name.get(n));
        if let Some(files) = same_name {
            let same_size = files.iter().find(|f| entry.bytes > 0 && f.bytes == entry.bytes);
            if let Some(file) = same_size {
                found.push(Candidate::new(entry, file, true));
                continue;
            }
            // The same name and nothing to compare sizes against, or a
            // different size: a re-encode, a retag, or another record.
            found.push(Candidate::new(entry, files[0], false));
            continue;
        }
        let title = simplify(&entry.title);
        let artist = simplify(&entry.artist);
        // A title of one short word ("Intro") is in half the file names on a
        // drive; it says nothing without an artist beside it.
        if title.len() < 4 || artist.is_empty() {
            continue;
        }
        let hit = simplified
            .iter()
            .find(|(path, _)| path.contains(&title) && path.contains(&artist))
            .map(|(_, file)| *file);
        if let Some(file) = hit {
            found.push(Candidate::new(entry, file, false));
            continue;
        }
        // Nothing has the names letter for letter, so whatever has them in
        // another spelling, the likeliest of those there are.
        let mut best: Option<Candidate> = None;
        for at in spelt.files_with(&[Name::new(&entry.title), Name::new(&entry.artist)]) {
            let candidate = Candidate::new(entry, &files[at], false);
            if best.as_ref().is_none_or(|b| candidate.confidence > b.confidence) {
                best = Some(candidate);
            }
        }
        found.extend(best);
    }
    found
}

/// A word, and the files it is in by their place in the list.
type Posting = (String, Vec<usize>);

/// Which files have which words in their paths, for finding a name in any
/// spelling. Kept by word because a collection's tens of thousands of files
/// share a much smaller vocabulary, and comparing every missing track's words
/// with every file's own would take minutes.
struct Spelt {
    /// Every word with the files it is in, by its first letter and how many
    /// letters it has: [`fuzzy::alike`] never lets the one differ, nor the
    /// other by more than [`fuzzy::MOST_SLACK`].
    words: HashMap<(char, usize), Vec<Posting>>,
    /// The files with each word already asked about, in any spelling.
    asked: HashMap<String, BTreeSet<usize>>,
}

impl Spelt {
    fn new(files: &[OnDisk]) -> Self {
        let mut by_word: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, file) in files.iter().enumerate() {
            for word in fuzzy::words(&file.path.to_string_lossy()) {
                by_word.entry(word).or_default().push(at);
            }
        }
        let mut words: HashMap<_, Vec<_>> = HashMap::new();
        for (word, at) in by_word {
            if let Some(first) = word.chars().next() {
                words.entry((first, word.chars().count())).or_default().push((word, at));
            }
        }
        Self { words, asked: HashMap::new() }
    }

    /// The files whose paths have every word of `names`, in order.
    fn files_with(&mut self, names: &[Name]) -> BTreeSet<usize> {
        let mut all: Option<BTreeSet<usize>> = None;
        for word in names.iter().flat_map(Name::needed) {
            let words = &self.words;
            let having = self.asked.entry(word.clone()).or_insert_with(|| {
                let first = word.chars().next().unwrap_or_default();
                let long = word.chars().count();
                (long.saturating_sub(fuzzy::MOST_SLACK)..=long + fuzzy::MOST_SLACK)
                    .filter_map(|long| words.get(&(first, long)))
                    .flatten()
                    .filter(|(other, _)| fuzzy::alike(word, other))
                    .flat_map(|(_, at)| at.iter().copied())
                    .collect()
            });
            let left = match all {
                None => having.clone(),
                Some(all) => all.intersection(having).copied().collect(),
            };
            if left.is_empty() {
                return left;
            }
            all = Some(left);
        }
        all.unwrap_or_default()
    }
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
/// of a track the collection already has, which [`match_up`] takes as the same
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

        let queue = queue(&library, &here(), |path| path.starts_with("/here"));
        let order: Vec<&str> = queue.iter().map(|m| m.was.as_str()).collect();
        assert_eq!(
            order,
            ["/gone/d.flac", "/gone/b.flac", "/v4/catalog/tracks/1/", "/gone/a.flac"],
            "five stars first, the more played of those first, and a file that is there not at all"
        );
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
    fn the_same_length_adds_a_point_and_another_length_takes_none_away() {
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
        assert!((odds(&entry, Some(380.0)) - unknown).abs() < 0.001);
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
    fn refining_reads_tags_but_hashes_audio_only_where_name_and_size_left_it_open() {
        let mut queue = vec![gone("/old/a.flac", "A", "Song", 10, "hash")];
        queue.push(Missing { gap: Gap::Track(2), ..gone("/old/b.flac", "B", "Tune", 10, "hash") });
        let mut candidates = vec![
            Candidate {
                gap: Gap::Track(1),
                path: "/nowhere/a.flac".into(),
                sure: true,
                confidence: 0.0,
                why: String::new(),
            },
            Candidate {
                gap: Gap::Track(2),
                path: "/nowhere/B - Tune.flac".into(),
                sure: false,
                confidence: 0.0,
                why: String::new(),
            },
        ];
        let hashed = std::cell::RefCell::new(Vec::new());
        refine(
            &queue,
            &mut candidates,
            &|_| {
                Some(booth_cli::tag::Metadata {
                    artist: Some("B".into()),
                    title: Some("Tune".into()),
                    ..Default::default()
                })
            },
            &|_| None,
            &|_| None,
            &|path| {
                hashed.borrow_mut().push(path.to_path_buf());
                Some("hash".into())
            },
            &|| false,
        );
        assert_eq!(*hashed.borrow(), [PathBuf::from("/nowhere/B - Tune.flac")]);
        assert!(candidates[1].confidence > 0.99, "{:?}", candidates[1]);
        assert!(candidates[1].why.contains("the same audio"), "{}", candidates[1].why);
    }

    fn found(gap: u32, path: &str, confidence: f32) -> Candidate {
        Candidate {
            gap: Gap::Track(gap),
            path: path.into(),
            sure: false,
            confidence,
            why: String::new(),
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
        let candidate =
            Candidate { gap: entry.gap, path: file.path.clone(), sure: true, confidence, why };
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
