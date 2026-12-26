//! Every grid, set of cues and set of phrases a track has had, so an older one
//! can be put back.
//!
//! A grid nudged into place and a cue set by ear are work nothing can measure
//! again, nor are phrases corrected by hand, and there are a dozen ways to lose them: an analysis, a ruleset, a
//! grid fitted through the wrong marks, a drive's edits taken by mistake, a
//! slip of the hand. So each state a track's prep has been in is kept, and
//! any of them can be put back, whole or in part.
//!
//! # Where a version comes from
//!
//! Not from the places that change a grid, a cue or a phrase. There are more than twenty
//! of those and there will be more, and one that forgot to say so would be the
//! one that lost somebody's work. It comes from the saving instead: nothing is
//! kept that is not saved, so comparing each copy of the collection on its way
//! to disk with the one before it sees every change, whoever made it. That
//! happens on the thread that does the writing — see [`crate::saving`] — and
//! costs the window nothing.
//!
//! What it cannot say is *why* something changed. The list shows what each
//! version holds beside what the track holds now, which is the question
//! somebody looking for lost work is asking.
//!
//! # Where they are kept
//!
//! A file a track, in `prep-history` beside the collection, one version to a
//! line and oldest first. Not in `library.json`: that is written out whole on
//! every save, and a hundred old versions of every track would be most of it.
//!
//! The name carries when the track was added as well as its number. Numbers
//! start again from one in a new collection, and another record's cues offered
//! as this one's would be worse than offering none.
//!
//! A track that has only ever been in one state has no file, which is most of
//! them: the first analysis of a new collection writes nothing here.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::library::{now, CueMark, Library, Phrase, Track, BEATS_PER_BAR};

/// The most versions kept of one track.
///
/// Past it the oldest goes, except the very first, which is what the track had
/// before anything here was done to it: rekordbox's cues, usually. A version is
/// about two kilobytes, or nine on a grid that bends, so this is at most a
/// megabyte for a track worked on harder than anybody works on one.
const MOST: usize = 100;

/// Slides of a grid no further apart than this many seconds are one change.
///
/// Nudging a grid onto the kicks is ten or twenty presses, and each on its own
/// is four milliseconds nobody would go back to. Only slides: any other change
/// is a state somebody may want, however soon the next one came.
const ONE_SLIDE_SECS: u64 = 10;

/// Which parts of a track's prep to compare, or to put back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parts {
    pub grid: bool,
    pub hot: bool,
    pub memory: bool,
    pub phrases: bool,
}

impl Parts {
    pub const ALL: Self = Self { grid: true, hot: true, memory: true, phrases: true };
    pub const NONE: Self = Self { grid: false, hot: false, memory: false, phrases: false };

    pub fn any(self) -> bool {
        self.grid || self.hot || self.memory || self.phrases
    }
}

/// A track's grid, cues and phrases, as they were at one time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    /// When the track came to be like this, in seconds since the epoch. `None`
    /// where it already was when versions were first kept, and nothing says.
    #[serde(default)]
    pub at: Option<u64>,
    pub bpm: f64,
    pub grid_confidence: f32,
    pub has_grid: bool,
    pub beats: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beat_ms: Vec<u32>,
    #[serde(default)]
    pub downbeat_ms: Option<u32>,
    /// Where the grid's first beat was, whatever said so. A grid with no
    /// downbeat of its own hangs off the first cue, so a version holding only
    /// `downbeat_ms` would come back somewhere else once that cue had moved.
    pub first_beat_ms: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tempo_octave: String,
    /// In the order the track had them, which decides which memory cue is the
    /// start.
    pub cues: Vec<CueMark>,
    pub phrases: Vec<Phrase>,
    /// Whether an analysis was to leave these alone, as rekordbox's.
    #[serde(default)]
    pub kept_grid: bool,
    #[serde(default)]
    pub kept_cues: bool,
    #[serde(default)]
    pub kept_phrases: bool,
}

impl Version {
    /// The track as it is.
    pub fn of(track: &Track, at: Option<u64>) -> Self {
        Self {
            at,
            bpm: track.bpm,
            grid_confidence: track.grid_confidence,
            has_grid: track.has_grid,
            beats: track.beats,
            beat_ms: track.beat_ms.clone(),
            downbeat_ms: track.downbeat_ms,
            first_beat_ms: crate::grid::first_beat(track),
            tempo_octave: track.tempo_octave.clone(),
            cues: track.cues.clone(),
            phrases: track.phrases.clone(),
            kept_grid: track.from_rekordbox.grid,
            kept_cues: track.from_rekordbox.cues,
            kept_phrases: track.from_rekordbox.phrases,
        }
    }

    /// Whether the track is still, to the letter, as this says. Quicker than
    /// making a version of it to compare, which matters for every track on
    /// every save.
    fn is_still(&self, track: &Track) -> bool {
        self.bpm == track.bpm
            && self.has_grid == track.has_grid
            && self.downbeat_ms == track.downbeat_ms
            && self.beat_ms == track.beat_ms
            && self.cues == track.cues
            && self.phrases == track.phrases
    }

    /// This with only these parts in it, for keeping a change to one of them
    /// without a second copy of the rest.
    pub fn only(mut self, parts: Parts) -> Self {
        if !parts.grid {
            self.beat_ms.clear();
        }
        self.cues.retain(|cue| if cue.letter == 0 { parts.memory } else { parts.hot });
        if !parts.phrases {
            self.phrases.clear();
        }
        self
    }

    /// Whether there is nothing here to go back to.
    fn is_empty(&self) -> bool {
        !self.has_grid && self.cues.is_empty() && self.phrases.is_empty()
    }

    /// Whether the two would look and play the same, in these parts.
    pub fn same(&self, other: &Self, parts: Parts) -> bool {
        (!parts.grid || self.same_grid(other))
            && (!parts.hot || same_cues(&self.hot_cues(), &other.hot_cues()))
            && (!parts.memory || same_cues(&self.memory_cues(), &other.memory_cues()))
            && (!parts.phrases || self.phrases == other.phrases)
    }

    fn same_grid(&self, other: &Self) -> bool {
        if !self.has_grid && !other.has_grid {
            return true;
        }
        self.has_grid == other.has_grid
            && same_tempo(self.bpm, other.bpm)
            && self.beat_ms == other.beat_ms
            && (!self.beat_ms.is_empty()
                || same_phase(self.first_beat_ms, other.first_beat_ms, self.bpm))
    }

    /// The hot cues, A first.
    pub fn hot_cues(&self) -> Vec<&CueMark> {
        let mut cues: Vec<&CueMark> = self.cues.iter().filter(|cue| cue.letter != 0).collect();
        cues.sort_by_key(|cue| (cue.letter, cue.time_ms));
        cues
    }

    /// The memory cues, earliest first.
    pub fn memory_cues(&self) -> Vec<&CueMark> {
        let mut cues: Vec<&CueMark> = self.cues.iter().filter(|cue| cue.letter == 0).collect();
        cues.sort_by_key(|cue| cue.time_ms);
        cues
    }

    /// Whether going from this to `next` only slid the grid.
    fn slid_to(&self, next: &Self) -> bool {
        self.same(next, Parts { grid: false, ..Parts::ALL })
            && self.has_grid
            && next.has_grid
            && same_tempo(self.bpm, next.bpm)
            && self.beat_ms.is_empty() == next.beat_ms.is_empty()
    }

    /// Put these parts of the track back as they were, and leave the rest.
    pub fn put_back(&self, track: &mut Track, parts: Parts) {
        let grid_was = crate::grid::first_beat(track);
        if parts.hot || parts.memory {
            let had = std::mem::take(&mut track.cues);
            // Memory cues first, the order the rest of the program keeps.
            for memory in [true, false] {
                let from = match if memory { parts.memory } else { parts.hot } {
                    true => &self.cues,
                    false => &had,
                };
                track.cues.extend(from.iter().filter(|cue| (cue.letter == 0) == memory).cloned());
            }
            // One mark covers both kinds. Taken off only when both came from a
            // version without it: an analysis that leaves cues alone it could
            // have replaced costs less than one that replaces them.
            track.from_rekordbox.cues = match parts.hot && parts.memory {
                true => self.kept_cues,
                false => self.kept_cues || track.from_rekordbox.cues,
            };
        }
        if parts.grid {
            track.bpm = self.bpm;
            track.grid_confidence = self.grid_confidence;
            track.has_grid = self.has_grid;
            track.beats = self.beats;
            track.beat_ms = self.beat_ms.clone();
            track.downbeat_ms = self.downbeat_ms;
            track.tempo_octave = self.tempo_octave.clone();
            track.from_rekordbox.grid = self.kept_grid;
        }
        if parts.phrases {
            track.phrases = self.phrases.clone();
            track.from_rekordbox.phrases = self.kept_phrases;
        }
        // A grid with no downbeat of its own hangs off the first cue, so one
        // part put back without the other would slide it. Pinned only where it
        // would: a downbeat set here outlives the next analysis.
        let first = if parts.grid { self.first_beat_ms } else { grid_was };
        if track.has_grid
            && track.beat_ms.is_empty()
            && !same_phase(crate::grid::first_beat(track), first, track.bpm)
        {
            track.downbeat_ms = Some(first);
        }
    }
}

/// Written as text and read back, a tempo can differ in its last digit.
fn same_tempo(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Whether an even grid at `bpm` is the same one from either beat: a downbeat
/// a whole number of bars along is the same downbeat.
fn same_phase(a: u32, b: u32, bpm: f64) -> bool {
    if a == b || bpm <= 0.0 {
        return a == b;
    }
    let bar = 60_000.0 / bpm * BEATS_PER_BAR as f64;
    let apart = f64::from(a.abs_diff(b)) % bar;
    // Beats are whole milliseconds, so two of the same grid can be half of one
    // either side of where it says.
    apart.min(bar - apart) < 1.0
}

/// Whether the cues are the same to look at and to press. Whose they are is
/// not asked: it changes on its own, and nobody would go back for it.
fn same_cues(a: &[&CueMark], b: &[&CueMark]) -> bool {
    let seen = |cue: &CueMark| (cue.letter, cue.time_ms, cue.loop_end_ms, cue.color);
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| seen(a) == seen(b) && a.label == b.label)
}

/// The older versions worth offering beside `current`, newest first.
///
/// Only the ones that differ in the parts asked about, each once: with only
/// the hot cues wanted, ten corrections to the grid are ten lines saying the
/// same thing.
pub fn offered<'a>(versions: &'a [Version], current: &Version, parts: Parts) -> Vec<&'a Version> {
    let mut out: Vec<&Version> = Vec::new();
    if !parts.any() {
        return out;
    }
    for version in versions.iter().rev() {
        if !version.same(current, parts) && !out.iter().any(|seen| seen.same(version, parts)) {
            out.push(version);
        }
    }
    out
}

/// Where the versions of the tracks in the collection at `library` are.
pub fn folder(library: &Path) -> PathBuf {
    library.with_file_name("prep-history")
}

fn file(folder: &Path, id: u32, added: u64) -> PathBuf {
    folder.join(format!("{id:08}-{added}.jsonl"))
}

/// Every version kept of a track, oldest first. None is not an error.
pub fn read(folder: &Path, track: &Track) -> Result<Vec<Version>> {
    read_file(&file(folder, track.id, track.added))
}

fn read_file(at: &Path) -> Result<Vec<Version>> {
    let text = match std::fs::read_to_string(at) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        read => read.with_context(|| format!("reading {}", at.display()))?,
    };
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).with_context(|| format!("reading {}", at.display())))
        .collect()
}

/// Written beside and renamed over, so that a crash part-way leaves the
/// versions there were.
fn write_file(at: &Path, versions: &[Version]) -> Result<()> {
    let mut text = String::new();
    for version in versions {
        text.push_str(&serde_json::to_string(version)?);
        text.push('\n');
    }
    if let Some(parent) = at.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = at.with_extension("jsonl.new");
    std::fs::write(&temporary, text).with_context(|| format!("writing {}", at.display()))?;
    std::fs::rename(&temporary, at).with_context(|| format!("writing {}", at.display()))
}

/// Add a change to a track's versions: what it was, unless that is already the
/// last of them, and what it is.
fn keep(at: &Path, was: &Version, is: Version) -> Result<()> {
    let mut versions = read_file(at)?;
    if !versions.last().is_some_and(|last| last.same(was, Parts::ALL)) {
        versions.push(was.clone());
    }
    let sliding = match versions.as_slice() {
        [.., before, last] => {
            before.slid_to(last)
                && last.slid_to(&is)
                && last.at.zip(is.at).is_some_and(|(a, b)| b.saturating_sub(a) <= ONE_SLIDE_SECS)
        }
        _ => false,
    };
    if sliding {
        versions.pop();
    }
    versions.push(is);
    while versions.len() > MOST {
        versions.remove(1);
    }
    write_file(at, &versions)
}

/// Each track's prep as it was last saved, to tell what the next save changes.
#[derive(Default)]
pub struct Seen(HashMap<(u32, u64), Version>);

impl Seen {
    /// The collection as it was opened.
    pub fn of(library: &Library) -> Self {
        let version = |track: &Track| {
            // The best there is for when it came to be like this.
            ((track.id, track.added), Version::of(track, track.edited))
        };
        Self(library.tracks.iter().map(version).collect())
    }

    /// Keep a version of every track whose grid, cues or phrases have changed
    /// since the last copy. Returns how many could not be kept, and why the first was
    /// not; those are tried again with the next copy.
    pub fn keep_changes(&mut self, library: &Library, folder: &Path) -> Option<(usize, String)> {
        let mut failed = None;
        for track in &library.tracks {
            let key = (track.id, track.added);
            let Some(was) = self.0.get(&key) else {
                self.0.insert(key, Version::of(track, track.edited));
                continue;
            };
            if was.is_still(track) {
                continue;
            }
            let is = Version::of(track, Some(now()));
            if !was.is_empty() && !was.same(&is, Parts::ALL) {
                if let Err(e) = keep(&file(folder, track.id, track.added), was, is.clone()) {
                    failed.get_or_insert((0, format!("{e:#}"))).0 += 1;
                    continue;
                }
            }
            self.0.insert(key, is);
        }
        failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("booth-versions-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn cue(letter: u8, time_ms: u32, label: &str) -> CueMark {
        CueMark {
            letter,
            time_ms,
            label: label.into(),
            color: [1, 2, 3],
            loop_end_ms: None,
            yours: true,
        }
    }

    fn phrase(start_ms: u32, end_ms: u32, kind: &str) -> Phrase {
        Phrase { start_ms, end_ms, kind: kind.into() }
    }

    /// One track, gridded off its start cue, with two hot cues.
    fn collection() -> Library {
        let mut library = Library::new();
        let id = library.add(Path::new("/music/a.flac"));
        let track = library.get_mut(id).unwrap();
        track.bpm = 120.0;
        track.has_grid = true;
        track.duration_secs = 300.0;
        track.beats = 600;
        track.phrases = vec![phrase(0, 32_500, "intro"), phrase(32_500, 300_000, "drop")];
        track.cues = vec![cue(0, 500, "Start"), cue(1, 32_500, "Drop"), cue(2, 64_500, "Break")];
        library
    }

    fn kept(library: &Library, scratch: &Scratch) -> Vec<Version> {
        read(&scratch.0, &library.tracks[0]).unwrap()
    }

    #[test]
    fn what_a_track_was_before_its_first_change_is_kept_as_well_as_what_it_became() {
        let scratch = Scratch::new("first");
        let mut library = collection();
        let mut seen = Seen::of(&library);
        assert_eq!(seen.keep_changes(&library, &scratch.0), None);
        assert!(!scratch.0.exists(), "nothing changed, so nothing is written");

        library.tracks[0].cues.remove(1);
        assert_eq!(seen.keep_changes(&library, &scratch.0), None);
        let versions = kept(&library, &scratch);
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[0].hot_cues().len(), 2);
        assert_eq!(versions[1].hot_cues().len(), 1);
        assert!(versions[1].at.is_some());
    }

    #[test]
    fn a_change_that_is_not_to_the_grid_or_the_cues_keeps_nothing() {
        let scratch = Scratch::new("other");
        let mut library = collection();
        let mut seen = Seen::of(&library);
        let track = &mut library.tracks[0];
        track.title = "Something else".into();
        track.tags.push("peak".into());
        track.cues[1].yours = false;
        seen.keep_changes(&library, &scratch.0);
        assert!(kept(&library, &scratch).is_empty());
    }

    #[test]
    fn a_track_analysed_for_the_first_time_has_nothing_to_go_back_to() {
        let scratch = Scratch::new("fresh");
        let mut library = Library::new();
        library.add(Path::new("/music/a.flac"));
        let mut seen = Seen::of(&library);
        let analysed = collection();
        library.tracks[0].bpm = 120.0;
        library.tracks[0].has_grid = true;
        library.tracks[0].cues = analysed.tracks[0].cues.clone();
        seen.keep_changes(&library, &scratch.0);
        assert!(kept(&library, &scratch).is_empty());
        // From here on there is.
        library.tracks[0].cues.clear();
        seen.keep_changes(&library, &scratch.0);
        assert_eq!(kept(&library, &scratch).len(), 2);
    }

    #[test]
    fn a_run_of_nudges_is_one_change_and_a_change_of_tempo_among_them_is_not() {
        let scratch = Scratch::new("nudges");
        let mut library = collection();
        let mut seen = Seen::of(&library);
        for _ in 0..5 {
            crate::grid::nudge(&mut library.tracks[0], 4);
            seen.keep_changes(&library, &scratch.0);
        }
        let versions = kept(&library, &scratch);
        assert_eq!(versions.len(), 2, "before the run and after it");
        assert_eq!((versions[0].first_beat_ms, versions[1].first_beat_ms), (500, 520));

        crate::grid::double(&mut library.tracks[0]);
        seen.keep_changes(&library, &scratch.0);
        crate::grid::nudge(&mut library.tracks[0], 4);
        seen.keep_changes(&library, &scratch.0);
        let versions = kept(&library, &scratch);
        assert_eq!(versions.len(), 4, "the doubled grid is a state of its own");
    }

    #[test]
    fn a_full_history_lets_go_of_the_oldest_but_never_of_the_first() {
        let scratch = Scratch::new("full");
        let mut library = collection();
        let mut seen = Seen::of(&library);
        for n in 0..MOST as u32 + 20 {
            library.tracks[0].cues[1].time_ms = 40_000 + n;
            seen.keep_changes(&library, &scratch.0);
        }
        let versions = kept(&library, &scratch);
        assert_eq!(versions.len(), MOST);
        assert_eq!(versions[0].hot_cues()[0].time_ms, 32_500);
        assert_eq!(versions.last().unwrap().hot_cues()[0].time_ms, 40_000 + MOST as u32 + 19);
    }

    #[test]
    fn a_history_that_will_not_read_is_reported_and_left_alone() {
        let scratch = Scratch::new("broken");
        let mut library = collection();
        let mut seen = Seen::of(&library);
        let at = file(&scratch.0, library.tracks[0].id, library.tracks[0].added);
        std::fs::create_dir_all(&scratch.0).unwrap();
        std::fs::write(&at, "not a version\n").unwrap();
        library.tracks[0].cues.clear();
        let (count, _) = seen.keep_changes(&library, &scratch.0).unwrap();
        assert_eq!(count, 1);
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "not a version\n");
        // And the change is still owed once the file is out of the way.
        std::fs::remove_file(&at).unwrap();
        assert_eq!(seen.keep_changes(&library, &scratch.0), None);
        assert_eq!(kept(&library, &scratch).len(), 2);
    }

    #[test]
    fn a_new_collection_is_not_offered_the_history_of_an_old_one() {
        let scratch = Scratch::new("another");
        let mut library = collection();
        let mut seen = Seen::of(&library);
        library.tracks[0].cues.clear();
        seen.keep_changes(&library, &scratch.0);
        let mut other = collection();
        other.tracks[0].added = library.tracks[0].added + 1;
        assert_eq!(other.tracks[0].id, library.tracks[0].id);
        assert!(kept(&other, &scratch).is_empty());
    }

    #[test]
    fn a_version_put_back_whole_is_the_track_as_it_was() {
        let mut library = collection();
        let track = &mut library.tracks[0];
        track.from_rekordbox.cues = true;
        track.cues[2].loop_end_ms = Some(68_500);
        let before = track.clone();
        let version = Version::of(track, None);
        // Through the file's own format, which is what a real one has been.
        let version: Version =
            serde_json::from_str(&serde_json::to_string(&version).unwrap()).unwrap();

        crate::grid::double(track);
        crate::grid::nudge(track, 40);
        track.cues = vec![cue(3, 9_000, "")];
        track.phrases.clear();
        track.from_rekordbox.cues = false;
        version.put_back(track, Parts::ALL);
        assert_eq!(*track, before);
    }

    #[test]
    fn each_part_goes_back_without_the_others() {
        let mut library = collection();
        let track = &mut library.tracks[0];
        let version = Version::of(track, None);
        track.bpm = 60.0;
        track.cues = vec![cue(0, 2_500, "Moved"), cue(5, 90_500, "New")];
        let after = track.clone();

        let mut hot = after.clone();
        version.put_back(&mut hot, Parts { hot: true, ..Parts::NONE });
        assert_eq!(hot.bpm, 60.0);
        let letters: Vec<u8> = hot.cues.iter().map(|cue| cue.letter).collect();
        assert_eq!(letters, [0, 1, 2]);
        assert_eq!(hot.cues[0].label, "Moved");

        let mut memory = after.clone();
        version.put_back(&mut memory, Parts { memory: true, ..Parts::NONE });
        assert_eq!(memory.cues[0].label, "Start");
        assert_eq!(memory.cues[1].label, "New");

        let mut grid = after.clone();
        version.put_back(&mut grid, Parts { grid: true, ..Parts::NONE });
        assert_eq!((grid.bpm, &grid.cues), (120.0, &after.cues));
    }

    #[test]
    fn a_grid_that_hangs_off_the_start_cue_stays_put_when_only_one_of_them_goes_back() {
        let mut library = collection();
        let track = &mut library.tracks[0];
        let version = Version::of(track, None);
        track.cues[0].time_ms = 1_100;
        let moved = track.clone();

        let mut memory = moved.clone();
        version.put_back(&mut memory, Parts { memory: true, ..Parts::NONE });
        assert_eq!(memory.cues[0].time_ms, 500);
        assert_eq!(crate::grid::first_beat(&memory), 1_100, "the grid was not asked for");

        let mut grid = moved.clone();
        version.put_back(&mut grid, Parts { grid: true, ..Parts::NONE });
        assert_eq!(grid.cues[0].time_ms, 1_100);
        assert_eq!(crate::grid::first_beat(&grid), 500);
    }

    #[test]
    fn a_change_to_the_phrases_alone_is_kept_and_goes_back_alone() {
        let scratch = Scratch::new("phrases");
        let mut library = collection();
        library.tracks[0].from_rekordbox.phrases = true;
        let mut seen = Seen::of(&library);
        let before = library.tracks[0].phrases.clone();
        library.tracks[0].phrases = vec![phrase(0, 300_000, "break")];
        library.tracks[0].from_rekordbox.phrases = false;
        seen.keep_changes(&library, &scratch.0);
        let versions = kept(&library, &scratch);
        assert_eq!(versions.len(), 2);

        let track = &mut library.tracks[0];
        track.cues.clear();
        versions[0].put_back(track, Parts { phrases: true, ..Parts::NONE });
        assert_eq!(track.phrases, before);
        assert!(track.from_rekordbox.phrases, "or the next analysis would replace them");
        assert!(track.cues.is_empty(), "the cues were not asked for");
    }

    #[test]
    fn a_grid_that_bends_goes_back_beat_for_beat() {
        let mut library = collection();
        let track = &mut library.tracks[0];
        track.beat_ms = vec![500, 1_010, 1_490, 2_005];
        let version = Version::of(track, None);
        crate::grid::flatten(track);
        assert!(track.beat_ms.is_empty());
        version.put_back(track, Parts { grid: true, ..Parts::NONE });
        assert_eq!(track.beat_ms, [500, 1_010, 1_490, 2_005]);
    }

    #[test]
    fn a_downbeat_a_bar_along_is_the_same_grid() {
        let mut library = collection();
        let track = &mut library.tracks[0];
        let before = Version::of(track, None);
        track.downbeat_ms = Some(2_500);
        assert!(before.same(&Version::of(track, None), Parts::ALL));
        track.downbeat_ms = Some(3_000);
        assert!(!before.same(&Version::of(track, None), Parts::ALL));
    }

    #[test]
    fn only_versions_that_differ_in_what_is_wanted_are_offered_and_each_once() {
        let library = collection();
        let mut track = library.tracks[0].clone();
        let mut versions = vec![Version::of(&track, Some(1))];
        track.bpm = 60.0;
        versions.push(Version::of(&track, Some(2)));
        track.bpm = 90.0;
        versions.push(Version::of(&track, Some(3)));
        track.cues.remove(1);
        versions.push(Version::of(&track, Some(4)));
        let current = Version::of(&track, None);

        let when = |parts| -> Vec<Option<u64>> {
            offered(&versions, &current, parts).iter().map(|version| version.at).collect()
        };
        assert_eq!(when(Parts::ALL), [Some(3), Some(2), Some(1)]);
        assert_eq!(when(Parts { hot: true, ..Parts::NONE }), [Some(3)]);
        assert_eq!(when(Parts { grid: true, ..Parts::NONE }), [Some(2), Some(1)]);
        assert!(when(Parts { memory: true, ..Parts::NONE }).is_empty());
        assert!(when(Parts::NONE).is_empty());
    }
}
