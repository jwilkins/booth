//! What is waiting for somebody to say yes or no to, kept across a quit.
//!
//! The long jobs — a fingerprint lookup, a genre model, a lyrics server — each
//! come back with things a person should settle: a match that disagrees with a
//! tagged name, a genre that would replace one, words that might be another
//! pressing's. Those used to arrive as a sheet over the window, one sheet per
//! kind, and closing a sheet threw its questions away. Four hundred matches had
//! to be answered in one sitting or asked for again.
//!
//! So they are kept here instead, beside the collection, and the window shows
//! them as an inbox that can be left and come back to. Nothing in this file
//! changes a track: it holds questions and remembers which were put off, and
//! the answering is still done by the code that always did it.
//!
//! What it adds is the record of what was **not** asked. A threshold somebody
//! set lets a confident answer through on its own, and every one that goes
//! through that way is written into [`Saved::applied`] with what it replaced,
//! so automation is never something that happened out of sight.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::identify::{GenreQuestion, Question};
use crate::library::Lyric;

/// The kinds of question, in the order the inbox lists them.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    /// A fingerprint match that disagrees with what the track is called.
    Match,
    /// A genre the model heard that would replace one the track has.
    Genre,
    /// Words a lyrics server had that may belong to another pressing.
    Words,
    /// Names to be written into a file whose name looks nothing like them.
    Naming,
    /// A copier's file name that could go back to the original.
    Rename,
    /// A file found for a track whose file is missing. Asked about in
    /// Missing tracks rather than here, where the drive to plug in and the
    /// other finds for the same record are beside it; a kind of its own so
    /// that it has a threshold, and so that what one relinks is written down
    /// with the rest of what was done without asking.
    Relink,
}

/// Where answering yes to a question changes something.
///
/// Shown on every row, because "will this touch my files?" is the question a
/// careful person has before any other, and a row that does not say leaves
/// them to guess or to not answer at all.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Lands {
    /// The collection, and nothing on disk beside it.
    Collection,
    /// The collection, and the file's tags too where Settings says to write
    /// them.
    CollectionAndTags,
    /// The collection, and a lyric file beside the audio.
    CollectionAndLyricFile,
    /// The file's own tags.
    Tags,
    /// The file's name.
    FileName,
}

impl Lands {
    pub fn describe(self) -> &'static str {
        match self {
            Lands::Collection => "collection only",
            Lands::CollectionAndTags => "collection, and file tags if Settings writes them",
            Lands::CollectionAndLyricFile => "collection, and a lyric file beside the track",
            Lands::Tags => "the file's tags",
            Lands::FileName => "the file's name",
        }
    }

    /// Whether a yes reaches anything outside the collection.
    pub fn touches_files(self) -> bool {
        !matches!(self, Lands::Collection)
    }
}

impl Kind {
    pub const ALL: [Kind; 6] =
        [Kind::Match, Kind::Genre, Kind::Words, Kind::Naming, Kind::Rename, Kind::Relink];

    /// What a group of them is called in the inbox.
    pub fn plural(self) -> &'static str {
        match self {
            Kind::Match => "Matches",
            Kind::Genre => "Genres",
            Kind::Words => "Lyrics",
            Kind::Naming => "Write tags to files",
            Kind::Rename => "Renames",
            Kind::Relink => "Missing files",
        }
    }

    /// One of them, for a row.
    pub fn singular(self) -> &'static str {
        match self {
            Kind::Match => "Match",
            Kind::Genre => "Genre",
            Kind::Words => "Lyrics",
            Kind::Naming => "Tags",
            Kind::Rename => "Rename",
            Kind::Relink => "Missing file",
        }
    }

    /// Whether these carry a confidence, which is what a threshold needs.
    ///
    /// A tag write and a rename have no evidence behind them that a number
    /// could be put on: the first is "these names, into this file", the second
    /// is tidiness. Offering a threshold for either would be offering to
    /// automate a guess about nothing.
    pub fn scored(self) -> bool {
        matches!(self, Kind::Match | Kind::Genre | Kind::Words | Kind::Relink)
    }

    pub fn lands(self) -> Lands {
        match self {
            // The match sheet always said so: answering one changes the
            // collection's names and writes nothing. Writing them into the
            // file is its own step, under its own setting.
            Kind::Match => Lands::Collection,
            Kind::Genre => Lands::CollectionAndTags,
            Kind::Words => Lands::CollectionAndLyricFile,
            Kind::Naming => Lands::Tags,
            Kind::Rename => Lands::FileName,
            // Where the track's file is, which is the collection's to say.
            Kind::Relink => Lands::Collection,
        }
    }
}

/// Found words, in a shape that can be written down.
///
/// `booth_cli::tag::lyrics::Found` carries a recogniser's transcript type,
/// which belongs to the engine and has no business acquiring a file format for
/// the sake of this one. The timed lines are what a found lyric has, and they
/// go through the same [`Lyric`] the collection already stores words as.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWords {
    pub id: u32,
    pub synced: Vec<Lyric>,
    pub plain: Vec<String>,
    pub instrumental: bool,
    pub artist: String,
    pub title: String,
    pub duration_secs: f64,
    /// Whether a yes cues the track too. An inbox from before this was kept
    /// says no, which is the answer that takes nothing away.
    #[serde(default)]
    pub cueing: bool,
}

impl SavedWords {
    pub fn from_found(id: u32, found: &booth_cli::tag::lyrics::Found, cueing: bool) -> Self {
        SavedWords {
            id,
            synced: crate::library::lyrics_from(&found.synced),
            plain: found.plain.clone(),
            instrumental: found.instrumental,
            artist: found.artist.clone(),
            title: found.title.clone(),
            duration_secs: found.duration_secs,
            cueing,
        }
    }

    pub fn found(&self) -> booth_cli::tag::lyrics::Found {
        booth_cli::tag::lyrics::Found {
            synced: crate::library::transcript(&self.synced),
            plain: self.plain.clone(),
            instrumental: self.instrumental,
            artist: self.artist.clone(),
            title: self.title.clone(),
            duration_secs: self.duration_secs,
        }
    }
}

/// A tag write held for a yes, in a shape that can be written down.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedRetag {
    pub id: u32,
    pub path: PathBuf,
    pub artist: String,
    pub title: String,
    pub album: String,
    pub date: Option<String>,
    pub genre: Option<String>,
    /// `keep`, `overwrite` or `report`, as the engine's own flag spells them.
    pub on_existing: String,
}

impl SavedRetag {
    pub fn from_retag(retag: &crate::job::Retag) -> Self {
        use booth_cli::tag::OnExisting;
        SavedRetag {
            id: retag.id,
            path: retag.path.clone(),
            artist: retag.artist.clone(),
            title: retag.title.clone(),
            album: retag.album.clone(),
            date: retag.date.clone(),
            genre: retag.genre.clone(),
            on_existing: match retag.on_existing {
                OnExisting::Keep => "keep",
                OnExisting::Overwrite => "overwrite",
                OnExisting::Report => "report",
            }
            .to_string(),
        }
    }

    pub fn retag(&self) -> crate::job::Retag {
        use booth_cli::tag::OnExisting;
        crate::job::Retag {
            id: self.id,
            path: self.path.clone(),
            artist: self.artist.clone(),
            title: self.title.clone(),
            album: self.album.clone(),
            date: self.date.clone(),
            genre: self.genre.clone(),
            // Anything unrecognised falls to the one that cannot lose a value.
            on_existing: match self.on_existing.as_str() {
                "overwrite" => OnExisting::Overwrite,
                "report" => OnExisting::Report,
                _ => OnExisting::Keep,
            },
        }
    }
}

/// One answer a threshold gave without anybody being asked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Applied {
    /// Seconds since 1970.
    pub at: u64,
    pub id: u32,
    pub kind: Kind,
    /// What the track had before, as it was shown.
    pub was: String,
    /// What it has now.
    pub now: String,
    pub confidence: f32,
    /// The threshold that let it through, so a later look can tell an answer
    /// at 99% from one that scraped past a threshold since lowered.
    pub threshold: f32,
}

/// How many automatic answers are remembered. Enough for any one batch on a
/// large collection and the one before it; the log has the rest.
pub const APPLIED_KEPT: usize = 1000;

/// Everything the inbox keeps on disk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default)]
    pub matches: Vec<Question>,
    #[serde(default)]
    pub genres: Vec<GenreQuestion>,
    #[serde(default)]
    pub words: Vec<SavedWords>,
    #[serde(default)]
    pub namings: Vec<SavedRetag>,
    /// Questions put off with **Later**, oldest first. They stay in the inbox,
    /// after everything that has not been put off.
    #[serde(default)]
    pub later: Vec<(Kind, u32)>,
    /// Newest last.
    #[serde(default)]
    pub applied: Vec<Applied>,
    /// The day (days since 1970) and how many questions were answered on it,
    /// for the inbox's "answered today". A long review done over a week is
    /// easier to keep going with when the progress is visible.
    #[serde(default)]
    pub answered: (u64, u32),
}

impl Saved {
    /// Where the inbox lives: beside the collection, under its own name.
    pub fn path_beside(library: &Path) -> PathBuf {
        library.with_file_name("review.json")
    }

    /// Read the inbox, or start an empty one.
    ///
    /// A file that will not parse is moved aside rather than written over:
    /// it is somebody's half-finished review, and the next save would
    /// otherwise replace it with nothing. The caller is told, so the window
    /// can say so.
    pub fn load(path: &Path) -> (Saved, Option<String>) {
        let Ok(bytes) = std::fs::read(path) else { return (Saved::default(), None) };
        match serde_json::from_slice(&bytes) {
            Ok(saved) => (saved, None),
            Err(e) => {
                let aside = path.with_extension("json.unreadable");
                let said = match std::fs::rename(path, &aside) {
                    Ok(()) => format!(
                        "the review inbox could not be read ({e}); it was kept as {}",
                        aside.display()
                    ),
                    Err(moved) => {
                        format!("the review inbox could not be read ({e}) or moved aside ({moved})")
                    }
                };
                (Saved::default(), Some(said))
            }
        }
    }

    /// Write it the way the collection is written: whole, beside, then
    /// renamed over, so a crash mid-write leaves the last good one.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("json.new");
        std::fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&temporary, path)?;
        Ok(())
    }

    /// Note an automatic answer, forgetting the oldest past [`APPLIED_KEPT`].
    pub fn note_applied(&mut self, applied: Applied) {
        self.applied.push(applied);
        if self.applied.len() > APPLIED_KEPT {
            let excess = self.applied.len() - APPLIED_KEPT;
            self.applied.drain(..excess);
        }
    }

    /// Count one answer towards today.
    pub fn count_answer(&mut self, today: u64) {
        match self.answered.0 == today {
            true => self.answered.1 += 1,
            false => self.answered = (today, 1),
        }
    }

    pub fn answered_today(&self, today: u64) -> u32 {
        match self.answered.0 == today {
            true => self.answered.1,
            false => 0,
        }
    }
}

/// Days since 1970, for [`Saved::answered`].
pub fn today() -> u64 {
    now() / 86_400
}

/// Seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// One row of the inbox, as far as ordering it goes.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Entry {
    pub kind: Kind,
    pub id: u32,
    pub confidence: Option<f32>,
}

/// The order the inbox lists questions in.
///
/// By kind, then most confident first: the top of each group is where a bulk
/// accept takes from, so it should be what the eye lands on. Anything put off
/// goes after everything that was not, in the order it was put off — later
/// means "after the rest", not "gone".
pub fn order(entries: &mut [Entry], later: &[(Kind, u32)]) {
    let deferred =
        |entry: &Entry| later.iter().position(|&(k, id)| k == entry.kind && id == entry.id);
    entries.sort_by(|a, b| {
        let (da, db) = (deferred(a), deferred(b));
        da.is_some()
            .cmp(&db.is_some())
            .then(da.cmp(&db))
            .then(a.kind.cmp(&b.kind))
            .then(
                b.confidence
                    .unwrap_or(-1.0)
                    .partial_cmp(&a.confidence.unwrap_or(-1.0))
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(a.id.cmp(&b.id))
    });
}

/// How many confidences fall in each tenth, 0–10% first.
///
/// For the strip drawn beside a threshold: where the mass of a batch sits is
/// what decides whether 90% takes nearly all of it or almost none, and a
/// person setting a threshold should see that before they set it.
pub fn histogram(confidences: impl IntoIterator<Item = f32>) -> [usize; 10] {
    let mut buckets = [0; 10];
    for confidence in confidences {
        let at = ((confidence.clamp(0.0, 1.0) * 10.0) as usize).min(9);
        buckets[at] += 1;
    }
    buckets
}

/// How many of these a bulk accept at `threshold` would take.
pub fn at_or_above(confidences: impl IntoIterator<Item = f32>, threshold: f32) -> usize {
    confidences.into_iter().filter(|c| *c >= threshold).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of the test's own, emptied first so a run before this one
    /// cannot leave it an answer.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("booth-review-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn question(id: u32, score: f64) -> Question {
        Question {
            id,
            current: "02 roll with the punches".into(),
            source: "the file name".into(),
            candidate: crate::identify::Match {
                score,
                artist: "Peverelist".into(),
                title: "Roll With The Punches".into(),
                ..Default::default()
            },
            from_path: None,
        }
    }

    #[test]
    fn an_inbox_written_down_reads_back_the_same() {
        let dir = scratch("round-trip");
        let path = Saved::path_beside(&dir.join("library.json"));
        let mut saved = Saved {
            matches: vec![question(4, 0.81)],
            genres: vec![GenreQuestion {
                id: 7,
                file_says: "Techno".into(),
                heard: "Dub Techno".into(),
                confidence: 0.71,
                guessed: false,
            }],
            later: vec![(Kind::Genre, 7)],
            ..Default::default()
        };
        saved.note_applied(Applied {
            at: 1,
            id: 9,
            kind: Kind::Match,
            was: "track01".into(),
            now: "Batu — Marrow".into(),
            confidence: 0.97,
            threshold: 0.9,
        });
        saved.save(&path).unwrap();
        let (back, said) = Saved::load(&path);
        assert_eq!(said, None);
        assert_eq!(back, saved);
    }

    #[test]
    fn an_inbox_that_will_not_parse_is_moved_aside_and_not_written_over() {
        let dir = scratch("unreadable");
        let path = dir.join("review.json");
        std::fs::write(&path, b"{ half a review").unwrap();
        let (saved, said) = Saved::load(&path);
        assert_eq!(saved, Saved::default());
        assert!(said.unwrap().contains("unreadable"));
        assert_eq!(
            std::fs::read(path.with_extension("json.unreadable")).unwrap(),
            b"{ half a review"
        );
        assert!(!path.exists());
    }

    #[test]
    fn no_inbox_yet_is_an_empty_one_and_says_nothing() {
        let dir = scratch("none");
        assert_eq!(Saved::load(&dir.join("review.json")), (Saved::default(), None));
    }

    #[test]
    fn found_words_survive_being_written_down() {
        let found = booth_cli::tag::lyrics::Found {
            synced: crate::library::transcript(&[Lyric {
                start_ms: 52_080,
                end_ms: 55_000,
                text: "walking through the city at".into(),
            }]),
            plain: vec!["walking through the city at".into()],
            instrumental: false,
            artist: "Peverelist".into(),
            title: "Roll With The Punches".into(),
            duration_secs: 372.0,
        };
        let back = SavedWords::from_found(3, &found, true).found();
        assert_eq!(back.synced.lines, found.synced.lines);
        assert_eq!(back.plain, found.plain);
        assert_eq!(back.duration_secs, found.duration_secs);
    }

    #[test]
    fn a_held_tag_write_comes_back_with_the_same_care_for_what_the_file_has() {
        use booth_cli::tag::OnExisting;
        for on_existing in [OnExisting::Keep, OnExisting::Overwrite, OnExisting::Report] {
            let retag = crate::job::Retag {
                id: 1,
                path: "/music/track01.wav".into(),
                artist: "Batu".into(),
                title: "Marrow".into(),
                album: String::new(),
                date: None,
                genre: None,
                on_existing,
            };
            assert_eq!(SavedRetag::from_retag(&retag).retag().on_existing, on_existing);
        }
    }

    #[test]
    fn a_tag_write_spelled_some_other_way_falls_back_to_keeping_what_the_file_has() {
        let held = SavedRetag {
            id: 1,
            path: "/music/a.wav".into(),
            artist: String::new(),
            title: String::new(),
            album: String::new(),
            date: None,
            genre: None,
            on_existing: "replace everything".into(),
        };
        assert_eq!(held.retag().on_existing, booth_cli::tag::OnExisting::Keep);
    }

    #[test]
    fn the_inbox_lists_by_kind_then_most_confident_first_with_put_off_ones_last() {
        let entry = |kind, id, confidence| Entry { kind, id, confidence };
        let mut entries = vec![
            entry(Kind::Genre, 1, Some(0.6)),
            entry(Kind::Match, 2, Some(0.7)),
            entry(Kind::Match, 3, Some(0.95)),
            entry(Kind::Rename, 4, None),
            entry(Kind::Match, 5, Some(0.99)),
            entry(Kind::Match, 6, Some(0.5)),
        ];
        order(&mut entries, &[(Kind::Match, 5), (Kind::Genre, 1)]);
        let ids: Vec<u32> = entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, [3, 2, 6, 4, 5, 1]);
    }

    #[test]
    fn confidences_land_in_their_tenth_and_certainty_lands_in_the_top_one() {
        let buckets = histogram([0.0, 0.05, 0.5, 0.91, 0.99, 1.0, 1.4, -0.2]);
        assert_eq!(buckets, [3, 0, 0, 0, 0, 1, 0, 0, 0, 4]);
    }

    #[test]
    fn a_bulk_accept_counts_the_threshold_itself_as_enough() {
        assert_eq!(at_or_above([0.89, 0.9, 0.95], 0.9), 2);
    }

    #[test]
    fn automatic_answers_are_remembered_up_to_a_limit_dropping_the_oldest() {
        let mut saved = Saved::default();
        for id in 0..(APPLIED_KEPT as u32 + 5) {
            saved.note_applied(Applied {
                at: id as u64,
                id,
                kind: Kind::Genre,
                was: String::new(),
                now: String::new(),
                confidence: 0.9,
                threshold: 0.8,
            });
        }
        assert_eq!(saved.applied.len(), APPLIED_KEPT);
        assert_eq!(saved.applied[0].id, 5);
    }

    #[test]
    fn answers_count_towards_the_day_they_were_given_and_start_again_the_next() {
        let mut saved = Saved::default();
        saved.count_answer(100);
        saved.count_answer(100);
        assert_eq!(saved.answered_today(100), 2);
        assert_eq!(saved.answered_today(101), 0);
        saved.count_answer(101);
        assert_eq!(saved.answered_today(101), 1);
    }

    #[test]
    fn only_what_carries_evidence_can_be_given_a_threshold() {
        let scored: Vec<Kind> = Kind::ALL.into_iter().filter(|k| k.scored()).collect();
        assert_eq!(scored, [Kind::Match, Kind::Genre, Kind::Words, Kind::Relink]);
    }

    #[test]
    fn a_match_is_the_one_kind_whose_yes_writes_nothing_to_disk() {
        let on_disk: Vec<Kind> =
            Kind::ALL.into_iter().filter(|k| k.lands().touches_files()).collect();
        assert_eq!(on_disk, [Kind::Genre, Kind::Words, Kind::Naming, Kind::Rename]);
    }
}
