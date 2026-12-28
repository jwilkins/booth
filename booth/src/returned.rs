//! What changed on a stick while it was away from this computer.
//!
//! A CDJ-3000X moves a cue, slides a grid or renames a phrase on the deck and
//! writes it to the stick, and another computer with rekordbox or Booth on it
//! can change anything there is. The collection used to find out only when the
//! next sync opened, only for a track that had changed in both places, and a
//! change made on the stick alone was never brought home at all.
//!
//! So a stick is read when it is plugged in ([`look`], off the window's
//! thread) and what it says is set against what it said when the two last
//! agreed ([`weigh`]). What changed there and not here comes in. What changed
//! in both is somebody's to settle, and is asked.
//!
//! # How a change is told from a difference
//!
//! The stick and the collection differ without anybody having changed
//! anything: a tempo is stored there to two decimals, a phrase to the beat,
//! and a grid the collection hangs off its start cue is on the stick as the
//! tracker heard it. Compared with each other, half a collection would look
//! edited. So the stick is compared with *itself*: [`Held`] is a digest of
//! what its files said the last time the two agreed, and only a part whose
//! digest has moved is looked at further. In the same way [`Marks`] of the
//! collection's own side say which parts have been worked on here since.
//!
//! The dates and sizes in [`Stamp`] decide only which files are worth opening.
//! They cannot decide more: FAT32 keeps local time, so a stick carried to
//! another time zone comes back with every date moved, and nothing changed.
//!
//! A stick written before digests were kept has none. If its files are as the
//! last write left them, they are read and the digests kept for next time. If
//! they are not, something did change them and nothing says what, so the
//! difference is asked about rather than taken.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};
use booth_cli::analysis::key::Key;
use booth_cli::audio::decode::header_secs;
use booth_cli::hash::audio_sha256;
use booth_cli::recording::{self, Summary};
use booth_cli::rekordbox::anlz::{self, Analysis};
use booth_cli::rekordbox::pdb::Details;
use serde::{Deserialize, Serialize};

use crate::library::{Drive, Held, Marks, Stamp, Track, Written};
use crate::sync;
use crate::versions::{Parts, Version};

/// What a [`crate::job::Job::DriveChanges`] is given.
#[derive(Clone, Debug)]
pub struct Ask {
    /// The drive as the collection has it recorded, mounted at its `path`.
    pub drive: Drive,
    pub key: Option<String>,
    /// Where the collection has each of its tracks, to tell one by its sound
    /// when its name on the drive has changed.
    pub files: HashMap<u32, PathBuf>,
}

/// What a stick was found holding.
#[derive(Debug)]
pub struct Looked {
    pub root: PathBuf,
    /// Only the tracks there is something to record or decide about.
    pub tracks: Vec<Found>,
}

/// One track, as the stick has it now.
#[derive(Clone, Debug)]
pub struct Found {
    /// The record it was looked at against. A sync between the looking and
    /// the answer makes the answer about a stick that no longer exists.
    pub was: Written,
    pub stamp: Stamp,
    pub held: Held,
    /// Its analysis files, where they were opened.
    pub analysis: Option<Box<Analysis>>,
    /// What the older database says of it, then the newer.
    pub details: Vec<Details>,
    /// Where the drive has it now, when that is not where it was put: the
    /// audio file, and its analysis.
    pub moved: Option<(String, String)>,
}

/// FNV-1a, for the reason [`sync::fingerprint`] uses it: the number is kept on
/// disk and compared by a later build.
struct Digest(u64);

impl Digest {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn eat(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    /// Text, ended so that two fields never run together into one.
    fn text(&mut self, text: &str) {
        self.eat(text.as_bytes());
        self.eat(&[0]);
    }

    fn number(&mut self, number: u32) {
        self.eat(&number.to_le_bytes());
    }
}

/// The digests of what a track's analysis files say.
fn marks_on_drive(found: &Analysis) -> Marks {
    let mut grid = Digest::new();
    for beat in &found.grid.beats {
        grid.eat(&beat.number.to_le_bytes());
        grid.eat(&beat.tempo_x100.to_le_bytes());
        grid.number(beat.time_ms);
    }
    let cues = |hot: bool| {
        let mut all: Vec<_> = found.cues.iter().filter(|cue| cue.is_hot() == hot).collect();
        all.sort_by_key(|cue| (cue.hot_cue, cue.time_ms));
        let mut digest = Digest::new();
        for cue in all {
            digest.eat(&[cue.hot_cue]);
            digest.number(cue.time_ms);
            digest.number(crate::job::loop_end(cue).unwrap_or(u32::MAX));
            digest.text(cue.comment.as_deref().unwrap_or_default());
            digest.eat(&cue.color.map_or([0; 3], |c| [c.r, c.g, c.b]));
        }
        digest.0
    };
    let mut phrases = Digest::new();
    if let Some(structure) = &found.structure {
        phrases.eat(&[structure.mood as u8]);
        phrases.eat(&structure.end_beat.to_le_bytes());
        for phrase in &structure.phrases {
            phrases.eat(&phrase.beat.to_le_bytes());
            phrases.eat(&phrase.kind.to_le_bytes());
        }
    }
    Marks { grid: grid.0, hot: cues(true), memory: cues(false), phrases: phrases.0 }
}

/// The digests of the collection's own side of a track, taken when it is
/// written so that a later look can tell which parts have been changed here.
pub fn marks_here(track: &Track) -> Marks {
    let mut grid = Digest::new();
    grid.text(&format!("{:.3}", track.bpm));
    grid.eat(&[u8::from(track.has_grid)]);
    grid.number(track.downbeat_ms.unwrap_or(u32::MAX));
    track.beat_ms.iter().for_each(|beat| grid.number(*beat));
    let cues = |hot: bool| {
        let mut digest = Digest::new();
        for cue in track.cues.iter().filter(|cue| (cue.letter != 0) == hot) {
            digest.eat(&[cue.letter]);
            digest.number(cue.time_ms);
            digest.number(cue.loop_end_ms.unwrap_or(u32::MAX));
            digest.text(&cue.label);
            digest.eat(&cue.color);
        }
        digest.0
    };
    let mut phrases = Digest::new();
    for phrase in &track.phrases {
        phrases.number(phrase.start_ms);
        phrases.number(phrase.end_ms);
        phrases.text(&phrase.kind);
    }
    Marks { grid: grid.0, hot: cues(true), memory: cues(false), phrases: phrases.0 }
}

fn differing(a: &Marks, b: &Marks) -> Parts {
    Parts {
        grid: a.grid != b.grid,
        hot: a.hot != b.hot,
        memory: a.memory != b.memory,
        phrases: a.phrases != b.phrases,
    }
}

fn both(a: Parts, b: Parts) -> Parts {
    Parts {
        grid: a.grid && b.grid,
        hot: a.hot && b.hot,
        memory: a.memory && b.memory,
        phrases: a.phrases && b.phrases,
    }
}

fn without(a: Parts, b: Parts) -> Parts {
    let not = Parts { grid: !b.grid, hot: !b.hot, memory: !b.memory, phrases: !b.phrases };
    both(a, not)
}

/// `new`'s digests for these parts, `old`'s for the rest.
fn moved_on(old: &Marks, new: &Marks, parts: Parts) -> Marks {
    let pick = |yes, new, old| if yes { new } else { old };
    Marks {
        grid: pick(parts.grid, new.grid, old.grid),
        hot: pick(parts.hot, new.hot, old.hot),
        memory: pick(parts.memory, new.memory, old.memory),
        phrases: pick(parts.phrases, new.phrases, old.phrases),
    }
}

// -- looking ----------------------------------------------------------------

/// Read a stick and say what it holds, for every track worth asking about.
///
/// A date and a size for each analysis file and one read of each database,
/// and then only the files that moved are opened: a stick nobody touched
/// costs a few hundred milliseconds however many tracks are on it.
pub fn look(ask: &Ask, stop: &AtomicBool) -> Looked {
    let Ask { drive, key, files } = ask;
    let root = &drive.path;
    let stamps = sync::on_the_drive(root, drive, key.as_deref());
    let databases = databases(root, key.as_deref());
    let mut by_sound = BySound::new(root, drive, &databases);

    let mut tracks = Vec::new();
    for written in &drive.written {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Some(row) = &written.row else { continue };
        // Nothing where it was put is no stamp at all, which is what a track
        // that has moved looks like.
        let gone = Stamp::default();
        let stamp = stamps.get(&written.id).unwrap_or(&gone);
        let said = |path: &str| -> Vec<Details> {
            databases.iter().filter_map(|by_path| by_path.get(path)).cloned().collect()
        };
        let mut path = row.file_path.to_lowercase();
        let mut details = said(&path);
        // A track nothing lists where it was put may be listed under another
        // name. One about to be written goes back where it was, so there is
        // no point in looking for it.
        let mut elsewhere_now = false;
        if details.is_empty() && written.prep != 0 {
            let ours = files.get(&written.id).map(PathBuf::as_path);
            if let Some(now) = by_sound.find(&row.file_path, ours, stop) {
                (details, path, elsewhere_now) = (said(&now), now, true);
            }
        }
        // A stick exported to again by rekordbox can have the track's analysis
        // under another name, with the file this program wrote left behind
        // looking as it always did.
        let at = details
            .iter()
            .rev()
            .map(|d| &d.analyze_path)
            .find(|at| !at.is_empty())
            .unwrap_or(&row.analyze_path);
        let elsewhere = !at.eq_ignore_ascii_case(&row.analyze_path);

        let told = (!details.is_empty()).then(|| digest_of(&details));
        let still = written.theirs.as_ref() == Some(stamp) && !elsewhere;
        let (analysis, marks, stems) = match &written.held {
            Some(held) if still => (None, held.marks, held.stems),
            _ => match read_analysis(root, at) {
                Ok(found) => {
                    let marks = marks_on_drive(&found);
                    (Some(Box::new(found)), marks, digest_of_stems(root, written))
                }
                Err(e) => {
                    crate::debug!("cannot read what {} holds for {path}: {e:#}", drive.label);
                    continue;
                }
            },
        };
        let held = Held {
            marks,
            stems,
            // A database that could not be read has said nothing, which is
            // not a change from what it said before.
            details: told.or(written.held.as_ref().and_then(|held| held.details)),
        };
        if still && written.held.as_ref() == Some(&held) {
            continue;
        }
        let moved =
            elsewhere_now.then(|| (details[details.len() - 1].file_path.clone(), at.clone()));
        let (was, stamp) = (written.clone(), stamp.clone());
        tracks.push(Found { was, stamp, held, analysis, details, moved });
    }
    Looked { root: root.clone(), tracks }
}

/// Finds a track on a drive by what it sounds like.
///
/// The audio is the track. What the file is called, what its tags say and so
/// how big it is are all things another program can change, and rekordbox
/// files a track under a folder of its own choosing. Reading audio off a stick
/// is slow, so only what this collection has not already accounted for is
/// looked at, and only a file as long as the track is read.
struct BySound<'a> {
    root: &'a Path,
    strangers: Vec<Stranger>,
}

/// A file on the drive nothing here has claimed.
struct Stranger {
    /// In lower case, as the databases are looked up by.
    path: String,
    /// The file itself, spelled as the drive spells it.
    at: PathBuf,
    /// How long it plays, once that has been asked, where its header says.
    secs: Option<Option<f64>>,
    /// Decoded for one track, and kept for the next as long.
    summary: Option<Summary>,
}

impl<'a> BySound<'a> {
    fn new(root: &'a Path, drive: &Drive, databases: &[HashMap<String, Details>]) -> Self {
        let ours: HashSet<String> = drive
            .written
            .iter()
            .flat_map(|w| w.row.iter().chain(w.stems.iter().map(|(_, row)| row)))
            .map(|row| row.file_path.to_lowercase())
            .collect();
        let listed: BTreeMap<&String, &Details> = databases.iter().flatten().collect();
        let strangers = listed.into_iter().filter(|(path, _)| !ours.contains(*path));
        let strange = |(path, details): (&String, &Details)| Stranger {
            path: path.clone(),
            at: root.join(details.file_path.trim_start_matches('/')),
            secs: None,
            summary: None,
        };
        Self { root, strangers: strangers.map(strange).collect() }
    }

    /// The path, in lower case, the drive lists the track under now. `was` is
    /// where it was put, and is what to go by where it is still there.
    fn find(&mut self, was: &str, ours: Option<&Path>, stop: &AtomicBool) -> Option<String> {
        if self.strangers.is_empty() {
            return None;
        }
        let put = self.root.join(was.trim_start_matches('/'));
        let model = if put.is_file() { put.as_path() } else { ours? };
        let long = header_secs(model)?;
        let near: Vec<usize> = (0..self.strangers.len())
            .filter(|i| {
                let one = &mut self.strangers[*i];
                let secs = *one.secs.get_or_insert_with(|| header_secs(&one.at));
                secs.is_some_and(|secs| (secs - long).abs() <= recording::LENGTH_ROOM)
            })
            .collect();
        if near.is_empty() {
            return None;
        }
        // The hash of every candidate before any is decoded: it is usually
        // the same file under another name, and reading costs less.
        let hash = audio_sha256(model).ok()?;
        let going = || !stop.load(Ordering::Relaxed);
        let same = |i: &&usize| {
            going() && audio_sha256(&self.strangers[**i].at).is_ok_and(|it| it == hash)
        };
        if let Some(found) = near.iter().find(same) {
            return Some(self.strangers.remove(*found).path);
        }
        let model = Summary::of(model).ok()?;
        for i in near {
            if !going() {
                return None;
            }
            let one = &mut self.strangers[i];
            if one.summary.is_none() {
                one.summary = Summary::of(&one.at).ok();
            }
            if one.summary.as_ref().is_some_and(|there| model.same_as(there).is_some()) {
                return Some(self.strangers.remove(i).path);
            }
        }
        None
    }
}

fn read_analysis(root: &Path, analyze_path: &str) -> Result<Analysis> {
    let [dat, ext, _] = sync::analysis_files(analyze_path);
    let bytes = std::fs::read(root.join(&dat)).with_context(|| format!("reading {dat}"))?;
    anlz::read_files(&bytes, std::fs::read(root.join(ext)).ok().as_deref())
}

/// Not brought home, because a stem has no cues or grid of its own to change.
/// Kept so that a stem edited on a player still counts as a change to the
/// drive, for the sync that would write over it.
fn digest_of_stems(root: &Path, written: &Written) -> u64 {
    let mut digest = Digest::new();
    for (_, row) in &written.stems {
        if let Ok(found) = read_analysis(root, &row.analyze_path) {
            let Marks { grid, hot, memory, phrases } = marks_on_drive(&found);
            [grid, hot, memory, phrases].iter().for_each(|m| digest.eat(&m.to_le_bytes()));
        }
    }
    digest.0
}

fn digest_of(details: &[Details]) -> u64 {
    let mut digest = Digest::new();
    for d in details {
        for text in [&d.title, &d.artist, &d.album, &d.genre, &d.key] {
            digest.text(text);
        }
        digest.eat(&[d.rating, d.color_id]);
    }
    digest.0
}

/// What each database on the drive says, by path in lower case: FAT does not
/// tell the two apart. The older database first.
fn databases(root: &Path, key: Option<&str>) -> Vec<HashMap<String, Details>> {
    let by_path = |rows: Vec<Details>| -> HashMap<String, Details> {
        rows.into_iter().map(|d| (d.file_path.to_lowercase(), d)).collect()
    };
    let mut read = Vec::new();
    let at = root.join(booth_cli::volume::LEGACY_DATABASE);
    if let Ok(bytes) = std::fs::read(&at) {
        match booth_cli::rekordbox::pdb::details(&bytes) {
            Ok(rows) => read.push(by_path(rows)),
            Err(e) => crate::warn!("could not read the names in {}: {e:#}", at.display()),
        }
    }
    let newer = booth_cli::rekordbox::onelibrary::find(root);
    if let Some((at, key)) = newer.zip(booth_cli::rekordbox::onelibrary_key(key)) {
        let rows = booth_cli::rekordbox::open(&at, &key)
            .and_then(|open| booth_cli::rekordbox::onelibrary::details(&open));
        match rows {
            Ok(rows) => read.push(by_path(rows)),
            Err(e) => crate::warn!("could not read the names in {}: {e:#}", at.display()),
        }
    }
    read
}

// -- weighing ---------------------------------------------------------------

/// The parts of a track's row that the collection has a place for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Named {
    Title,
    Artist,
    Album,
    Genre,
    Key,
    Rating,
}

impl Named {
    const ALL: [Self; 6] =
        [Self::Title, Self::Artist, Self::Album, Self::Genre, Self::Key, Self::Rating];

    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Artist => "artist",
            Self::Album => "album",
            Self::Genre => "genre",
            Self::Key => "key",
            Self::Rating => "rating",
        }
    }

    pub fn here(self, track: &Track) -> String {
        match self {
            Self::Title => track.title.clone(),
            Self::Artist => track.artist.clone(),
            Self::Album => track.album.clone(),
            Self::Genre => track.genre.clone(),
            Self::Key => track.key.clone(),
            Self::Rating => {
                track.tags.iter().find(|tag| is_stars(tag)).cloned().unwrap_or_default()
            }
        }
    }

    pub fn written(self, row: &booth_cli::export::pdb::Track) -> String {
        match self {
            Self::Title => row.title.clone(),
            Self::Artist => row.artist.clone(),
            Self::Album => row.album.clone(),
            Self::Genre => row.genre.clone(),
            Self::Key => camelot(&row.key),
            Self::Rating => stars(row.rating),
        }
    }

    fn there(self, details: &Details) -> String {
        match self {
            Self::Title => details.title.clone(),
            Self::Artist => details.artist.clone(),
            Self::Album => details.album.clone(),
            Self::Genre => details.genre.clone(),
            Self::Key => camelot(&details.key),
            Self::Rating => stars(details.rating),
        }
    }

    pub fn put(self, track: &mut Track, value: &str) {
        match self {
            Self::Title => track.title = value.into(),
            Self::Artist => track.artist = value.into(),
            Self::Album => track.album = value.into(),
            Self::Genre => {
                track.genre = value.into();
                // Somebody's answer now, not the model's, and not to be asked
                // about again.
                track.genre_confidence = 0.0;
                track.genre_chosen = true;
            }
            Self::Key => track.key = value.into(),
            Self::Rating => {
                track.tags.retain(|tag| !is_stars(tag));
                if !value.is_empty() {
                    track.tags.push(value.into());
                    track.tags.sort();
                }
            }
        }
    }

    pub fn put_in_row(self, row: &mut booth_cli::export::pdb::Track, value: &str) {
        match self {
            Self::Title => row.title = value.into(),
            Self::Artist => row.artist = value.into(),
            Self::Album => row.album = value.into(),
            Self::Genre => row.genre = value.into(),
            Self::Key => row.key = value.into(),
            Self::Rating => {
                row.rating = value.trim_end_matches('\u{2605}').parse().unwrap_or_default()
            }
        }
    }
}

/// A rating is a tag here, `4★`, as the rekordbox import makes one.
fn stars(rating: u8) -> String {
    match rating {
        0 => String::new(),
        n => format!("{n}\u{2605}"),
    }
}

fn is_stars(tag: &str) -> bool {
    tag.strip_suffix('\u{2605}').is_some_and(|n| n.trim().parse::<u8>().is_ok())
}

/// The stars a track has, 0 to 5, as a drive keeps them.
pub fn rating(track: &Track) -> u8 {
    let tag = track.tags.iter().find(|tag| is_stars(tag));
    tag.and_then(|tag| tag.trim_end_matches('\u{2605}').trim().parse().ok()).unwrap_or(0u8).min(5)
}

/// Make a row on a drive say what the collection calls the track.
///
/// Only what the row alone holds. The genre and the key go with the prep, and
/// a track whose prep changed is prepared again. A blank here is not an
/// answer, so it leaves what the drive has.
pub fn label(track: &Track, row: &mut booth_cli::export::pdb::Track) {
    for (here, there) in [
        (&track.title, &mut row.title),
        (&track.artist, &mut row.artist),
        (&track.album, &mut row.album),
    ] {
        if !here.is_empty() {
            there.clone_from(here);
        }
    }
    if let Some(year) = track.year.and_then(|year| year.try_into().ok()) {
        row.year = year;
    }
    row.rating = rating(track);
}

/// Which of those a row on a drive has not got yet.
pub fn labels_behind(track: &Track, row: &booth_cli::export::pdb::Track) -> Vec<&'static str> {
    let mut then = row.clone();
    label(track, &mut then);
    [
        ("title", then.title != row.title),
        ("artist", then.artist != row.artist),
        ("album", then.album != row.album),
        ("year", then.year != row.year),
        ("rating", then.rating != row.rating),
    ]
    .into_iter()
    .filter_map(|(name, behind)| behind.then_some(name))
    .collect()
}

/// The two databases spell one key two ways, and the collection a third.
fn camelot(key: &str) -> String {
    Key::parse(key).map_or_else(|| key.trim().to_string(), Key::camelot)
}

/// What the stick has that the collection does not.
#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub parts: Parts,
    pub names: Vec<(Named, String)>,
}

impl Default for News {
    fn default() -> Self {
        Self::NONE
    }
}

impl News {
    const NONE: Self = Self { parts: Parts::NONE, names: Vec::new() };

    pub fn is_empty(&self) -> bool {
        !self.parts.any() && self.names.is_empty()
    }

    fn and(mut self, other: &Self) -> Self {
        let (a, b) = (self.parts, other.parts);
        self.parts = Parts {
            grid: a.grid || b.grid,
            hot: a.hot || b.hot,
            memory: a.memory || b.memory,
            phrases: a.phrases || b.phrases,
        };
        self.names.extend(other.names.iter().cloned());
        self
    }
}

/// What to do about one track.
#[derive(Clone, Debug)]
pub struct Weighed {
    /// The track's prep as the stick has it.
    pub theirs: Version,
    /// Changed on the stick and not here.
    pub take: News,
    /// Changed in both places, or changed when nothing can say by whom.
    pub ask: News,
}

/// The track's prep as an analysis file off the stick would make it.
fn as_on_drive(track: &Track, found: &Analysis) -> Version {
    let mut there = track.clone();
    crate::library::take_prep(&mut there, found);
    // The tempo is on the stick to two decimals, and half of the last one is
    // twelve milliseconds by the end of a five-minute record. The beats are
    // to the millisecond, so over a whole record they say it better.
    let beats = &found.grid.beats;
    if let ([first, .., last], true) = (beats.as_slice(), there.beat_ms.is_empty()) {
        let span = f64::from(last.time_ms.saturating_sub(first.time_ms));
        let measured = 60_000.0 * (beats.len() - 1) as f64 / span.max(1.0);
        if (measured - there.bpm).abs() <= 0.0051 {
            there.bpm = measured;
        }
    }
    Version::of(&there, None)
}

/// Whether two grids would look and play the same, give or take what storing
/// one on a drive does to it.
fn close_grids(a: &Version, b: &Version) -> bool {
    const ROOM_MS: f64 = 2.0;
    if a.has_grid != b.has_grid || (a.bpm - b.bpm).abs() > 0.0101 {
        return a.has_grid == b.has_grid && !a.has_grid;
    }
    match (a.beat_ms.is_empty(), b.beat_ms.is_empty()) {
        (true, true) => {
            let bar = 240_000.0 / a.bpm.max(1.0);
            let apart = f64::from(a.first_beat_ms.abs_diff(b.first_beat_ms)) % bar;
            apart.min(bar - apart) <= ROOM_MS
        }
        (false, false) => {
            a.beat_ms.len() == b.beat_ms.len()
                && a.beat_ms
                    .iter()
                    .zip(&b.beat_ms)
                    .all(|(a, b)| f64::from(a.abs_diff(*b)) <= ROOM_MS)
        }
        _ => false,
    }
}

/// Whether two lists of phrases are the same once one has been put on beats.
fn close_phrases(a: &Version, b: &Version) -> bool {
    let beat = 60_000.0 / a.bpm.max(1.0);
    a.phrases.len() == b.phrases.len()
        && a.phrases
            .iter()
            .zip(&b.phrases)
            .all(|(a, b)| a.kind == b.kind && f64::from(a.start_ms.abs_diff(b.start_ms)) <= beat)
}

/// Set what the stick says about a track against what the collection does.
pub fn weigh(track: &Track, found: &Found) -> Weighed {
    let written = &found.was;
    let now = Version::of(track, None);
    let theirs = match &found.analysis {
        Some(analysis) => as_on_drive(track, analysis),
        None => now.clone(),
    };
    let differs = |part: Parts| !now.same(&theirs, part);
    let mut parts = Parts {
        grid: differs(Parts { grid: true, ..Parts::NONE }),
        hot: differs(Parts { hot: true, ..Parts::NONE }),
        memory: differs(Parts { memory: true, ..Parts::NONE }),
        phrases: differs(Parts { phrases: true, ..Parts::NONE }),
    };

    let here = match &written.mine {
        Some(mine) => differing(mine, &marks_here(track)),
        // Written before the parts were told apart: any change is all of them.
        None if sync::fingerprint(track) == written.prep => Parts::NONE,
        None => Parts::ALL,
    };
    let (mut take, mut ask) = (News::NONE, News::NONE);
    // Under another name it was put there by something that wrote the whole
    // track afresh, grid and names and all, so nothing about it says which of
    // the differences somebody meant.
    match written.held.as_ref().filter(|_| found.moved.is_none()) {
        Some(held) => {
            parts = both(parts, differing(&held.marks, &found.held.marks));
            take.parts = without(parts, here);
            ask.parts = both(parts, here);
        }
        // Never looked at, and as the last write left it, or with nothing to
        // say how that was: whatever differs is not a change to the stick.
        None if found.moved.is_none() && as_written(written.theirs.as_ref(), &found.stamp) => {}
        None => {
            parts.grid &= !close_grids(&now, &theirs);
            parts.phrases &= !close_phrases(&now, &theirs);
            ask.parts = parts;
        }
    }

    // The row is an exact record of what was written, so names need no digest
    // to be told changed; it only says which have been settled already.
    let settled = written.held.as_ref().is_some_and(|held| held.details == found.held.details);
    if let Some(row) = written.row.as_ref().filter(|_| !settled) {
        for named in Named::ALL {
            let was = named.written(row);
            // The newer database wins: it is the one a CDJ-3000X writes.
            let there = found.details.iter().rev().map(|d| named.there(d));
            let mut changed = there.filter(|there| *there != was);
            // A blank is a database with less in it, not somebody's answer.
            // Except the stars, which are taken off by setting none.
            let Some(there) = changed.find(|there| !there.is_empty() || named == Named::Rating)
            else {
                continue;
            };
            let mine = named.here(track);
            let same_here = match named {
                Named::Key => camelot(&mine) == there,
                _ => mine == there,
            };
            if same_here {
                continue;
            }
            let untouched = match named {
                // None is an answer here, as it is there.
                Named::Rating => mine == was,
                Named::Key => mine.is_empty() || camelot(&mine) == was,
                _ => mine.is_empty() || mine == was,
            };
            let into = if untouched && found.moved.is_none() { &mut take } else { &mut ask };
            into.names.push((named, there));
        }
    }
    Weighed { theirs, take, ask }
}

/// Whether the files are as they were written: the same, or the same with
/// every date moved by one whole number of quarter-hours, which is what a
/// FAT drive's look like from another time zone or across a clock change.
/// Two seconds of room, because that is as finely as FAT keeps one.
fn as_written(was: Option<&Stamp>, now: &Stamp) -> bool {
    let Some(was) = was else { return true };
    if was.files == now.files {
        return true;
    }
    let split = |file: &String| -> Option<(String, i64)> {
        let (named, at) = file.rsplit_once(':')?;
        Some((named.to_string(), at.parse().ok()?))
    };
    let mut moved: Option<i64> = None;
    was.files.len() == now.files.len()
        && was.files.iter().zip(&now.files).all(|(was, now)| {
            let (Some((a, then)), Some((b, at))) = (split(was), split(now)) else { return false };
            let by = at - then;
            let quarters = (by as f64 / 900.0).round() as i64;
            a == b && (by - quarters * 900).abs() <= 2 && *moved.get_or_insert(quarters) == quarters
        })
}

// -- acting -----------------------------------------------------------------

/// Put what the stick has into the track.
pub fn apply(track: &mut Track, theirs: &Version, news: &News) {
    if news.parts.any() {
        // Whose each cue is goes by what it was: see `library::take_prep`.
        theirs.put_back(track, news.parts);
    }
    for (named, value) in &news.names {
        named.put(track, value);
    }
    if !news.is_empty() {
        track.edited = Some(crate::library::now());
    }
}

/// Record on the drive's side that these were dealt with, and `open` were not.
///
/// `before` is the track as it was. What is still open keeps its old digests,
/// so that it is found again the next time the stick is looked at.
pub fn settle(
    written: &mut Written,
    found: &Found,
    before: &Track,
    after: &Track,
    taken: &News,
    open: &News,
) {
    let level = sync::fingerprint(before) == written.prep;
    let here = marks_here(after);
    written.mine = match written.mine {
        Some(mine) => Some(moved_on(&mine, &here, taken.parts)),
        None => level.then_some(here),
    };
    if let Some(row) = &mut written.row {
        for (named, value) in &taken.names {
            named.put_in_row(row, value);
        }
        // Nothing here has a place for a colour, so it is only carried: the
        // next write would otherwise put back the one that was there before.
        let colour = found.details.iter().rev().map(|d| d.color_id).find(|c| *c != row.color_id);
        row.color_id = colour.unwrap_or(row.color_id);
    }
    if open.is_empty() {
        if let (Some(row), Some((file, analysis))) = (&mut written.row, &found.moved) {
            (row.file_path, row.analyze_path) = (file.clone(), analysis.clone());
        }
        written.theirs = Some(found.stamp.clone());
        written.held = Some(found.held);
        // The two agree now, so there is nothing to write. A stem on the drive
        // takes its track's cues and grid and has not got the new ones, so a
        // track with stems there is left owing a write.
        let stems_behind = taken.parts.any() && !written.stems.is_empty();
        if level && !stems_behind {
            written.prep = sync::fingerprint(after);
        }
        // Except a grid with a beat before the start of the audio, which a
        // CDJ-3000X saves when a track is re-gridded on it. The sync sheet
        // finds those when it is opened, but a grid just brought home from one
        // is known about now, and the stick is likely to go back in a deck: on
        // the one it was seen on, that track was the only one a second deck
        // played most of a beat out from the first.
        if found.analysis.as_ref().is_some_and(|there| there.early_beats > 0) {
            owe_a_write(written);
        }
    } else if let Some(held) = &mut written.held {
        let closed = without(Parts::ALL, open.parts);
        held.marks = moved_on(&held.marks, &found.held.marks, closed);
        if open.names.is_empty() {
            held.details = found.held.details;
        }
    }
}

/// Record that the collection's version stays, which the next write puts on
/// the stick.
pub fn refuse(written: &mut Written, found: &Found, track: &Track) {
    written.theirs = Some(found.stamp.clone());
    written.held = Some(found.held);
    written.mine = Some(marks_here(track));
    owe_a_write(written);
}

/// Make the next sync write this track, whatever its fingerprint says.
pub fn owe_a_write(written: &mut Written) {
    written.prep = 0;
}

// -- what was taken ---------------------------------------------------------

/// The most kept of what drives have changed. Months of gigs; past it the
/// oldest go, and the track's own history still has what its grid and cues
/// were. See [`crate::versions`].
const MOST: usize = 500;

/// One track changed from a stick, kept so that it can be undone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Taken {
    /// Seconds since the epoch. Everything one look brought in has the same.
    pub at: u64,
    pub drive: String,
    pub root: PathBuf,
    pub id: u32,
    /// When the track was added, since a new collection counts from one again.
    pub added: u64,
    pub parts: Parts,
    pub was: Version,
    pub became: Version,
    /// Each with what it was and what it became.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<(Named, String, String)>,
}

impl Taken {
    /// The parts and names that are still as the stick made them. What has
    /// been changed again since is newer work than the undo is about.
    pub fn undoable(&self, track: &Track) -> News {
        let now = Version::of(track, None);
        let still = |on: bool, part: Parts| on && now.same(&self.became, part);
        News {
            parts: Parts {
                grid: still(self.parts.grid, Parts { grid: true, ..Parts::NONE }),
                hot: still(self.parts.hot, Parts { hot: true, ..Parts::NONE }),
                memory: still(self.parts.memory, Parts { memory: true, ..Parts::NONE }),
                phrases: still(self.parts.phrases, Parts { phrases: true, ..Parts::NONE }),
            },
            names: self
                .names
                .iter()
                .filter(|(named, _, became)| named.here(track) == *became)
                .map(|(named, was, _)| (*named, was.clone()))
                .collect(),
        }
    }
}

/// Take what there is to take off a stick for one track, and record it both
/// ways: on the drive's record as settled, and as something to undo.
pub fn take(
    track: &mut Track,
    drive: &mut Drive,
    found: &Found,
    theirs: &Version,
    news: &News,
    open: &News,
    at: u64,
) -> Option<Taken> {
    let before = track.clone();
    let was = Version::of(track, None);
    let names =
        news.names.iter().map(|(named, now)| (*named, named.here(&before), now.clone())).collect();
    apply(track, theirs, news);
    if let Some(written) = drive.written.iter_mut().find(|w| w.id == track.id) {
        settle(written, found, &before, track, news, open);
    }
    (!news.is_empty()).then(|| Taken {
        at,
        drive: drive.label.clone(),
        root: drive.path.clone(),
        id: track.id,
        added: track.added,
        parts: news.parts,
        was: was.only(news.parts),
        became: Version::of(track, None).only(news.parts),
        names,
    })
}

/// Where what drives have changed is kept, for the collection at `library`.
pub fn file(library: &Path) -> PathBuf {
    library.with_file_name("drive-changes.json")
}

pub fn read(at: &Path) -> Result<Vec<Taken>> {
    let text = match std::fs::read_to_string(at) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        read => read.with_context(|| format!("reading {}", at.display()))?,
    };
    serde_json::from_str(&text).with_context(|| format!("reading {}", at.display()))
}

/// Written beside and renamed over, so that a crash part-way leaves what there
/// was. Oldest first, and the oldest let go past [`MOST`].
pub fn write(at: &Path, taken: &mut Vec<Taken>) -> Result<()> {
    taken.drain(..taken.len().saturating_sub(MOST));
    if let Some(parent) = at.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = at.with_extension("json.new");
    std::fs::write(&temporary, serde_json::to_string(taken)?)
        .with_context(|| format!("writing {}", at.display()))?;
    std::fs::rename(&temporary, at).with_context(|| format!("writing {}", at.display()))
}

/// A question about one track: changed on the stick, and not plainly the
/// stick's to have.
#[derive(Clone, Debug)]
pub struct Question {
    pub root: PathBuf,
    pub drive: String,
    pub id: u32,
    pub found: Found,
    pub theirs: Version,
    pub news: News,
    /// The drive's record when it was asked. A sync since has settled it.
    pub written: Written,
}

/// Everything a look comes to: what to take, and what to ask. With `asking`
/// set, nothing is taken and all of it is asked.
pub fn split(weighed: &Weighed, asking: bool) -> (News, News) {
    match asking {
        true => (News::NONE, weighed.ask.clone().and(&weighed.take)),
        false => (weighed.take.clone(), weighed.ask.clone()),
    }
}
