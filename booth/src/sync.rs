//! The delta, and the checks that run before a byte is copied.
//!
//! This is the one screen that must never be wrong. Everything it reports is
//! computed from the collection and the files on disk, before anything is
//! written; the verification that runs *after* the write belongs to the export
//! command, which reads its own output back with a parser that shares no code
//! with the writer. Neither half is allowed to stand in for the other.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::library::{Drive, Library, Stamp, Track};
use booth_cli::export::keep::{OnDrive, Others, Put};
use booth_cli::export::settings::{self, Kind, Step};
pub use booth_cli::volume::bytes;
use booth_cli::volume::{free_space, nearest_existing, ANALYSIS_ALLOWANCE};

/// What one sync would do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Tracks not on the drive at all.
    pub add: Vec<u32>,
    /// Tracks whose prep has changed since they were written, and what changed.
    pub update: Vec<(u32, String)>,
    /// Tracks the drive only has under another name or rating, and which. The
    /// row says those and nothing else does, so putting them right writes the
    /// databases and prepares nothing.
    pub relabel: Vec<(u32, String)>,
    /// Tracks on the drive that are no longer in the playlist.
    pub remove: Vec<u32>,
    /// Stem files that would go on with them, each with the track it came
    /// from. The parent is kept because a stem is filed under its parent's
    /// artist — the checks below have to ask the same question the writer
    /// does, and the stem's own tags are not what it answers with.
    pub stems: Vec<(u32, PathBuf)>,
    /// The subset of `stems` this write would actually copy: the rest are
    /// already on the drive and carried. A drive holding its kits has a full
    /// `stems` and an empty one of these, which is the difference between "up
    /// to date" and "three files a track, every time, for ever".
    pub new_stems: Vec<(u32, PathBuf)>,
    pub add_bytes: u64,
    pub stem_bytes: u64,
    /// What happens to each My Settings file, worked out from the drive's
    /// record. Empty while the collection has no settings to put on drives.
    pub settings: Vec<SettingsStep>,
}

/// What a sync does with one of the My Settings files.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsStep {
    pub kind: Kind,
    pub step: Step,
    /// The SHA-256 of the drive's own file, where it has one and keeps it, so
    /// the drive's record can say what was kept.
    pub theirs: Option<String>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.add.is_empty()
            && self.update.is_empty()
            && self.relabel.is_empty()
            && self.remove.is_empty()
            && self.new_stems.is_empty()
            && !self.settings.iter().any(|s| s.step.writes())
    }

    /// The line the dock shows, permanently, because it is the number that
    /// decides whether tonight goes well.
    pub fn delta(&self) -> String {
        if self.is_empty() {
            return "up to date".to_string();
        }
        let mut parts = Vec::new();
        if !self.add.is_empty() {
            parts.push(format!("{} to add", self.add.len()));
        }
        if self.changed() > 0 {
            parts.push(format!("{} changed", self.changed()));
        }
        if !self.remove.is_empty() {
            parts.push(format!("{} to remove", self.remove.len()));
        }
        if !self.new_stems.is_empty() {
            parts.push(format!("{} stems", self.new_stems.len()));
        }
        if self.settings.iter().any(|s| s.step.writes()) {
            parts.push("settings".to_string());
        }
        parts.join(" · ")
    }

    /// How many tracks already on the drive the write would change.
    pub fn changed(&self) -> usize {
        self.update.len() + self.relabel.len()
    }

    /// Every track the write would touch, in the order it would touch them.
    pub fn writes(&self) -> Vec<u32> {
        self.add.iter().chain(self.update.iter().map(|(id, _)| id)).copied().collect()
    }
}

/// What this collection put on `drive`, so that a sync can tell it from what
/// something else did.
///
/// Worked out for a drive last written before that was recorded: every
/// playlist the collection has, holding every file it wrote. A playlist it has
/// since renamed or deleted is then nobody's and stays on the stick, where it
/// can be taken off by hand. The other mistake would take off a playlist that
/// exists nowhere else.
pub fn put_there(library: &Library, drive: &Drive) -> Vec<Put> {
    if let Some(put) = &drive.put {
        return put.clone();
    }
    let files: Vec<String> = drive
        .written
        .iter()
        .flat_map(|w| w.row.iter().chain(w.stems.iter().map(|(_, row)| row)))
        .map(|row| row.file_path.clone())
        .collect();
    if files.is_empty() {
        return Vec::new();
    }
    library
        .playlists
        .iter()
        .map(|p| Put { name: p.name.clone(), folder: p.folder.clone(), files: files.clone() })
        .collect()
}

/// What a stick has to say about the record this collection keeps of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stick {
    /// Where the stick was, so that what it said is not taken for another's.
    pub root: PathBuf,
    /// What is on it that this collection did not put there, or why that
    /// could not be read.
    pub others: Result<Others, String>,
    /// Tracks this collection put on whose files are still there and which
    /// the drive's own list no longer names. Another computer syncing the
    /// stick used to do this.
    pub unlisted: Vec<u32>,
    /// Tracks the record says are there and whose files are not.
    pub absent: Vec<u32>,
}

/// Set the stick against the collection's record of it.
pub fn stick(library: &Library, drive: &Drive, key: Option<&str>) -> Stick {
    let root = &drive.path;
    let there = |path: &str| root.join(path.trim_start_matches('/')).is_file();
    let absent: Vec<u32> = drive
        .written
        .iter()
        .filter(|w| {
            let mut rows = w.row.iter().chain(w.stems.iter().map(|(_, row)| row));
            rows.any(|row| !there(&row.file_path) || !there(&row.analyze_path))
        })
        .map(|w| w.id)
        .collect();
    let key = booth_cli::rekordbox::onelibrary_key(key);
    match OnDrive::read(root, key.as_deref()) {
        Err(e) => Stick {
            root: root.clone(),
            others: Err(format!("{e:#}")),
            unlisted: Vec::new(),
            absent,
        },
        Ok(on_drive) => {
            let listed: HashSet<String> =
                on_drive.tracks().map(|t| t.file_path.to_lowercase()).collect();
            let unlisted = drive
                .written
                .iter()
                .filter(|w| !absent.contains(&w.id))
                .filter(|w| {
                    let row = w.row.as_ref();
                    row.is_some_and(|row| !listed.contains(&row.file_path.to_lowercase()))
                })
                .map(|w| w.id)
                .collect();
            Stick {
                root: root.clone(),
                others: Ok(on_drive.others(&put_there(library, drive))),
                unlisted,
                absent,
            }
        }
    }
}

/// Every track that should be on `drive`, in the order it goes on.
///
/// A track in two of the drive's playlists is one track on the drive, so this
/// is a union that keeps first-seen order: the same file copied twice would be
/// two rows on the player and twice the space.
///
/// The plan is a comparison against this, and the write has to put the same
/// question to the collection — asking it twice in two places is how the two
/// come to disagree about what the drive is supposed to hold.
pub fn wanted(library: &Library, drive: &Drive) -> Vec<u32> {
    let mut wanted: Vec<u32> = Vec::new();
    for name in &drive.playlist_names() {
        let Some(playlist) = library.playlists.iter().find(|p| p.name == *name) else { continue };
        for id in &playlist.tracks {
            if !wanted.contains(id) {
                wanted.push(*id);
            }
        }
    }
    wanted
}

/// What a sync would do to `drive`, given what is in its playlists now.
///
/// A track in two of the drive's playlists is one track on the drive, so the
/// wanted set is a union that keeps first-seen order: the same file copied
/// twice would be two rows on the player and twice the space.
pub fn plan(library: &Library, drive: &Drive) -> Plan {
    plan_also_rewriting(library, drive, &[])
}

/// The same, told about tracks the drive's own copy of is broken.
///
/// The prep fingerprint answers "has anything changed here since this went
/// on", which is the whole question only while the drive is holding what was
/// put on it. A file something else has damaged is a track whose prep has not
/// changed and whose copy on the stick is still wrong, and a comparison of
/// fingerprints will go on saying there is nothing to do for ever. So the
/// reasons to rewrite are two: the collection moved, or the drive did.
///
/// `broken` is from [`unreadable`], and is separate because [`plan`] is a
/// function of the collection and the drive's record, which a test can build,
/// and reading the stick is not.
pub fn plan_also_rewriting(library: &Library, drive: &Drive, broken: &[u32]) -> Plan {
    let wanted = wanted(library, drive);

    let mut plan = Plan::default();
    for id in &wanted {
        let Some(track) = library.get(*id) else { continue };
        match drive.written.iter().find(|w| w.id == *id) {
            None => {
                plan.add.push(*id);
                plan.add_bytes += track.bytes;
            }
            Some(written) => {
                let now = fingerprint(track);
                if now != written.prep {
                    plan.update.push((*id, changed_text(track)));
                } else if broken.contains(id) {
                    plan.update
                        .push((*id, "the drive's copy is not one a player can read".to_string()));
                } else if let Some(row) = &written.row {
                    let behind = crate::returned::labels_behind(track, row);
                    if !behind.is_empty() {
                        plan.relabel.push((*id, format!("new {}", behind.join(", "))));
                    }
                }
            }
        }
        if !drive.skip_stems {
            // A stem is already on the drive only if the drive's record names
            // that very file and its parent is not being written again — the
            // same two conditions `carry` decides by, asked here so the sheet
            // and the space check describe the write that is about to happen.
            let rewriting = plan.add.contains(id) || plan.update.iter().any(|(w, _)| w == id);
            let recorded = drive.written.iter().find(|w| w.id == *id);
            for (_, path) in track.stems.each() {
                let Some(path) = path else { continue };
                plan.stems.push((*id, path.clone()));
                let on_drive = !drive.is_image
                    && !rewriting
                    && recorded.is_some_and(|w| w.stems.iter().any(|(had, _)| had == path));
                if !on_drive {
                    plan.stem_bytes += std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                    plan.new_stems.push((*id, path.clone()));
                }
            }
        }
    }

    for written in &drive.written {
        if !wanted.contains(&written.id) {
            plan.remove.push(written.id);
        }
    }
    plan.settings = settings_steps(library, drive, None, false);
    plan
}

/// What a sync does with each My Settings file, when the collection has a set
/// to put on drives.
///
/// Asked of the stick when `root` is where it is mounted, and of the drive's
/// record otherwise. The plan is a function of the collection and the record,
/// so the dock can say settings are waiting without reading a stick on every
/// change; the sheet and the write ask the stick, which is the one that knows
/// whether a player has saved its own since.
///
/// `over` is somebody having said Booth's may go over the drive's own.
pub fn settings_steps(
    library: &Library,
    drive: &Drive,
    root: Option<&Path>,
    over: bool,
) -> Vec<SettingsStep> {
    let Some(set) = &library.settings else { return Vec::new() };
    Kind::ALL
        .into_iter()
        .map(|kind| {
            let ours = set.file(kind);
            let record = drive.settings.iter().find(|r| r.file == kind.file_name());
            let last = record.filter(|r| r.ours).map(|r| r.sha256.as_str());
            let theirs_or = |step: Step, sha256: Option<String>| SettingsStep {
                kind,
                step,
                theirs: (step == Step::Keep).then_some(sha256).flatten(),
            };
            match root {
                Some(root) => {
                    let at = root.join("PIONEER").join(kind.file_name());
                    match std::fs::read(&at) {
                        Ok(there) => theirs_or(
                            settings::step(ours, Some(&there), last, over),
                            Some(settings::digest(&there)),
                        ),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                            theirs_or(Step::Write, None)
                        }
                        // Not readable is not absent: whatever is there may
                        // be the drive's own, and a write over it would most
                        // likely fail as the read did.
                        Err(_) => theirs_or(if over { Step::Over } else { Step::Keep }, None),
                    }
                }
                None => match record {
                    None => theirs_or(Step::Write, None),
                    Some(r) if r.sha256 == ours.digest() => theirs_or(Step::Same, None),
                    Some(r) if r.ours => theirs_or(Step::Replace, None),
                    Some(_) if over => theirs_or(Step::Over, None),
                    Some(r) => theirs_or(Step::Keep, Some(r.sha256.clone())),
                },
            }
        })
        .collect()
}

/// What the drive's record says about its settings once a write has done
/// `steps` with `set`: Booth's file wherever one went on or was already there,
/// and the drive's own wherever it was kept.
pub fn settings_record(
    steps: &[SettingsStep],
    set: &settings::Settings,
    before: &[crate::library::SettingsOnDrive],
) -> Vec<crate::library::SettingsOnDrive> {
    steps
        .iter()
        .filter_map(|s| {
            let file = s.kind.file_name().to_string();
            match s.step {
                Step::Keep => match &s.theirs {
                    Some(sha256) => Some(crate::library::SettingsOnDrive {
                        file,
                        sha256: sha256.clone(),
                        ours: false,
                    }),
                    // Unreadable: whatever the record said before still
                    // stands, and nothing is claimed about it.
                    None => before.iter().find(|r| r.file == file).cloned(),
                },
                _ => Some(crate::library::SettingsOnDrive {
                    file,
                    sha256: set.file(s.kind).digest(),
                    ours: true,
                }),
            }
        })
        .collect()
}

/// What the next write hands the exporter: the rows it can carry rather than
/// make again, and the files it has to prepare.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carry {
    /// Rows already on the drive, each with the file it was made from. Handed
    /// straight to the exporter, which builds its database from these and what
    /// this run adds — so the database describes the whole drive rather than
    /// the last thing done to it.
    pub already: Vec<(PathBuf, booth_cli::export::pdb::Track)>,
    /// The tracks whose rows are being carried, so the drive's record can keep
    /// what it already knew about them.
    pub carried: Vec<u32>,
    /// Every file the exporter has to prepare: the tracks being written, then
    /// the stems going on with them.
    pub files: Vec<PathBuf>,
}

/// Work out what the next write to `drive` carries and what it prepares.
///
/// A drive is written once and then added to. Preparing a track means decoding
/// it, so the second write is given only what changed and the rest of the
/// database is carried through from what the last write recorded.
///
/// A stem carries on the same terms as its parent and never on its own. It
/// takes the parent's grid, cues, key and phrases rather than being listened to
/// alone, so a parent whose prep changed is a stem whose analysis is now wrong
/// — and carrying the stem's row while rewriting the parent's would put a row
/// on the drive describing a grid that is no longer there.
///
/// An image is made from nothing every time: there is no previous volume to add
/// to, so it carries nothing and prepares everything.
pub fn carry(library: &Library, drive: &Drive, plan: &Plan) -> Carry {
    let wanted = wanted(library, drive);
    let rewriting = plan.writes();

    let mut out = Carry::default();
    if !drive.is_image {
        for written in &drive.written {
            if !wanted.contains(&written.id) || rewriting.contains(&written.id) {
                continue;
            }
            // A row that was never recorded — an older collection, or a write
            // that failed — cannot be carried, so its file is prepared again.
            let (Some(track), Some(mut row)) = (library.get(written.id), written.row.clone())
            else {
                continue;
            };
            crate::returned::label(track, &mut row);
            out.already.push((track.path.clone(), row));
            out.carried.push(track.id);
            if drive.skip_stems {
                continue;
            }
            for (path, row) in &written.stems {
                if track.stems.has(path) {
                    out.already.push((path.clone(), row.clone()));
                }
            }
        }
    }

    out.files = wanted
        .iter()
        .filter(|id| !out.carried.contains(id))
        .filter_map(|id| library.get(*id))
        .map(|track| track.path.clone())
        .chain(
            plan.stems
                .iter()
                .filter(|(_, path)| !out.already.iter().any(|(carried, _)| carried == path))
                .map(|(_, path)| path.clone()),
        )
        .collect();
    out
}

/// A short account of what is different about a track's prep.
///
/// Deliberately vague about *which* cue moved: the sheet's job is to say that
/// something the player will notice has changed, and a diff of eight cue times
/// is not something anyone reads at five to midnight.
fn changed_text(track: &Track) -> String {
    let mut parts = Vec::new();
    if track.has_grid {
        parts.push(format!("{:.2} BPM", track.bpm));
    }
    if !track.key.is_empty() {
        parts.push(track.key.clone());
    }
    parts.push(format!("{} cues", track.cues.len()));
    parts.push(format!("{} phrases", track.phrases.len()));
    format!("prep changed — {}", parts.join(", "))
}

/// A stable summary of everything about a track that ends up on the drive.
///
/// FNV-1a over a canonical encoding rather than the standard library's hasher,
/// because this number is written to disk and compared against on a later run,
/// possibly by a differently built binary. A hash that is only stable within one
/// process would report the whole drive as changed after an upgrade.
pub fn fingerprint(track: &Track) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };

    eat(track.artist.as_bytes());
    eat(track.title.as_bytes());
    // To two decimals, which is the precision the format stores and the player
    // displays: a grid that differs below that is not a grid that changed.
    eat(format!("{:.2}", track.bpm).as_bytes());
    eat(track.key.as_bytes());
    eat(&[track.has_grid as u8]);
    // A bent grid goes on the drive beat for beat, so moving one beat is a
    // change the drive has not got — and the tempo alone will not show it,
    // since bending a grid need not change the tempo at all.
    for beat in &track.beat_ms {
        eat(&beat.to_le_bytes());
    }
    // Moving the one moves every bar line on the drive, and it can be moved
    // without the tempo or any cue changing.
    eat(&track.downbeat_ms.unwrap_or_default().to_le_bytes());
    for cue in &track.cues {
        eat(&[cue.letter]);
        eat(&cue.time_ms.to_le_bytes());
        // The name and the colour go on the drive too, so a cue renamed from
        // "drop" to the line that lands there is a change the drive has not
        // got yet. They were left out while the exporter measured its own
        // cues and neither ever reached a player.
        eat(cue.label.as_bytes());
        eat(&cue.color);
        // Only for a loop, so that every cue that is not one hashes as it did
        // before loops were kept: otherwise the first sync after this would
        // report every track on every drive as changed.
        if let Some(end_ms) = cue.loop_end_ms {
            eat(b"loop");
            eat(&end_ms.to_le_bytes());
        }
    }
    for phrase in &track.phrases {
        eat(&phrase.start_ms.to_le_bytes());
        eat(&phrase.end_ms.to_le_bytes());
        eat(phrase.kind.as_bytes());
    }
    // The words, as the comment they become rather than line by line: that is
    // the thing that actually goes on the drive, so hashing it is exactly
    // right — re-reading a track and getting the same words back is not a
    // change the drive is missing, and getting different ones is.
    eat(crate::library::words_as_comment(&track.lyrics, &track.refrains).as_bytes());
    // The genre, only where there is one. Hashing an empty genre too would
    // change every fingerprint the day the field appeared and mark every track
    // on every drive as needing writing again, for a row that would come out
    // the same; a track that has gained a genre is the one whose row has not.
    if !track.genre.is_empty() {
        eat(track.genre.as_bytes());
    }
    // The level, once Booth has set it. The copy keeps its name when it moves
    // to another one, so nothing else here would say that the audio on the
    // drive is not the audio in the collection any more. Only then, for the
    // same reason as the genre.
    if let Some(levelled) = &track.levelled {
        eat(format!("levelled {:.1}", levelled.lufs).as_bytes());
    }
    hash
}

/// What the collection knows about a track, for the exporter to write in place
/// of what it would measure.
///
/// The same fields [`fingerprint`] hashes, and deliberately so: the fingerprint
/// is what decides a track needs writing again, and this is what gets written.
/// If one covered something the other did not, an edit would either be written
/// without being noticed or noticed without being written.
pub fn prep(track: &Track) -> booth_cli::export::Prep {
    use booth_cli::export::{Cue, Part, Prep, Rgb};

    let cues = track
        .cues
        .iter()
        .map(|cue| {
            let [r, g, b] = cue.color;
            let placed = match cue.letter {
                0 => Cue::memory(cue.time_ms),
                letter => Cue::hot(letter, cue.time_ms),
            };
            // A loop goes back on the drive a loop. One that ends where it
            // starts, or before, is no loop a player can play, and goes on as
            // the cue it starts with.
            let placed = match cue.loop_end_ms {
                Some(end_ms) if end_ms > cue.time_ms => placed.looping(end_ms),
                _ => placed,
            };
            Cue {
                comment: (!cue.label.is_empty()).then(|| cue.label.clone()),
                color: Some(Rgb { r, g, b }),
                ..placed
            }
        })
        .collect();
    let parts = track
        .phrases
        .iter()
        .map(|phrase| Part {
            start_ms: phrase.start_ms,
            end_ms: phrase.end_ms,
            kind: phrase.kind.clone(),
        })
        .collect();

    Prep {
        cues,
        parts,
        // Only where there is a grid behind it. A tempo on a track nobody has
        // analysed is a guess off the file name, and handing a guess to the
        // beat tracker as a fact is how a drive ends up with a grid that is
        // confidently wrong rather than measured.
        bpm: (track.has_grid && track.bpm > 0.0).then_some(track.bpm),
        key: track.key.clone(),
        genre: track.genre.clone(),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        year: track.year,
        rating: crate::returned::rating(track),
        // Empty for almost every record, and that is the tracker's grid being
        // as good as the collection's. It fills in for a grid that bends,
        // which is the one case re-measuring would destroy.
        beat_ms: track.beat_ms.clone(),
        // Only where somebody has set it. A grid still hanging off its start
        // cue is the tracker's, and the tracker knows better than the cue.
        downbeat_ms: track.downbeat_ms.filter(|_| track.has_grid),
        // The one place in a booth where the words can be read. See
        // [`crate::library::words_as_comment`].
        comment: crate::library::words_as_comment(&track.lyrics, &track.refrains),
    }
}

// -- what the drive has been doing on its own ------------------------------

/// The three analysis files that sit beside a track on a drive, given the
/// `.DAT` path its database row names.
///
/// The row names one file and the player finds the other two by changing the
/// extension, which is why they are derived here rather than stored.
pub fn analysis_files(analyze_path: &str) -> [String; 3] {
    let stem = analyze_path.trim_start_matches('/');
    let stem = stem.strip_suffix(".DAT").unwrap_or(stem);
    [format!("{stem}.DAT"), format!("{stem}.EXT"), format!("{stem}.2EX")]
}

/// Every analysis file one written track owns on a drive: its own three, then
/// three for each stem that went on with it.
///
/// Each group of three comes back together so a caller that cares which track
/// a file belongs to still can; [`on_the_drive`] flattens them.
pub fn analysis_paths(written: &crate::library::Written) -> Vec<[String; 3]> {
    written
        .row
        .iter()
        .map(|row| &row.analyze_path)
        .chain(written.stems.iter().map(|(_, row)| &row.analyze_path))
        .map(|path| analysis_files(path))
        .collect()
}

/// The tracks whose analysis files on the drive are ones a player cannot read.
///
/// Not "files this program did not write". A player is allowed to write to a
/// stick — that is what [`on_the_drive`] exists to notice — and a file with a
/// deck's grid edit in it is work to be asked about, not damage to be
/// overwritten. This is the narrower question of whether the bytes still
/// describe a track at all, which is asked by
/// [`booth_cli::export::anlz::check`] and answered the same way for a file
/// this wrote badly and a file something else corrupted.
///
/// Only the `.DAT` is opened. It is the small one — ten kilobytes against a
/// hundred and fifty — and it is the one holding the beat grid, which is what
/// a player is reading when it dies. Opening all three of 165 tracks every
/// time the sheet opens would be fifty megabytes for the sake of the two.
///
/// Returns the reason as well as the id, because "the drive is holding
/// something broken" is only actionable if it says what.
pub fn unreadable(root: &Path, drive: &Drive) -> Vec<(u32, String)> {
    let mut broken = Vec::new();
    for written in &drive.written {
        for names in analysis_paths(written) {
            let at = root.join(&names[0]);
            let Ok(bytes) = std::fs::read(&at) else { continue };
            if let Err(why) = booth_cli::export::anlz::check(&bytes) {
                broken.push((written.id, format!("{}: {why:#}", names[0])));
            }
        }
    }
    broken
}

/// What the drive is holding for each of the tracks written to it.
///
/// Read fresh off the stick: the files as they are now, and the edit counters
/// the OneLibrary database keeps if there is one and the key opens it. A track
/// whose files are not there at all gets no stamp rather than an empty one —
/// nothing was found, which is different from finding nothing changed.
///
/// One walk and one query for the whole drive, because this runs every time the
/// sync sheet is opened and a drive holds thousands of files.
///
/// **A track's stems are stamped with it.** A stem has its own row and its own
/// analysis files, and for a long time only the parent's were looked at — so a
/// stem's files on a drive were never compared against anything, never
/// reported as changed, and never rewritten. A CDJ-3000 crashed on one stem of
/// one track for five days through four syncs, because the damage was in a
/// file nothing here was looking at. Everything a track owns on the drive goes
/// in one stamp.
pub fn on_the_drive(root: &Path, drive: &Drive, key: Option<&str>) -> HashMap<u32, Stamp> {
    let counters = onelibrary_counters(root, key);
    let mut found = HashMap::new();

    for written in &drive.written {
        let Some(row) = &written.row else { continue };
        let names: Vec<String> = analysis_paths(written).into_iter().flatten().collect();

        let mut files = Vec::new();
        let mut newest: Option<u64> = None;
        for name in &names {
            let Ok(meta) = std::fs::metadata(root.join(name)) else { continue };
            let at = meta
                .modified()
                .ok()
                .and_then(|when| when.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|since| since.as_secs())
                .unwrap_or(0);
            newest = Some(newest.map_or(at, |so_far: u64| so_far.max(at)));
            files.push(format!("{name}:{}:{at}", meta.len()));
        }

        // The row names the `.DAT`, with a leading slash, which is the form the
        // OneLibrary database stores too.
        let counts = counters
            .as_ref()
            .and_then(|by_path| by_path.get(row.analyze_path.as_str()).copied())
            .map(|four| four.to_vec())
            .unwrap_or_default();

        let stamp = Stamp { files, counts, at: newest };
        if !stamp.is_empty() {
            found.insert(written.id, stamp);
        }
    }
    found
}

/// The edit counters off the drive's OneLibrary database, by analysis path.
///
/// `None` when there is no such database, no key for it, or it would not open:
/// all three mean the question could not be asked, and a caller must not read
/// that as the answer being no.
fn onelibrary_counters(root: &Path, key: Option<&str>) -> Option<HashMap<String, [i64; 4]>> {
    let path = booth_cli::rekordbox::onelibrary::find(root)?;
    let key = booth_cli::rekordbox::onelibrary_key(key)?;
    let connection = match booth_cli::rekordbox::open(&path, &key) {
        Ok(connection) => connection,
        Err(e) => {
            crate::debug!("cannot read {} for what the player changed: {e:#}", path.display());
            return None;
        }
    };
    match booth_cli::rekordbox::onelibrary::edits(&connection) {
        Ok(rows) => {
            Some(rows.into_iter().map(|row| (row.analysis_path.clone(), row.counts())).collect())
        }
        Err(e) => {
            crate::debug!("cannot read the edit counters off {}: {e:#}", path.display());
            None
        }
    }
}

/// Read back what the player left, for a track whose drive copy is being kept.
///
/// `None` when the files are not there or will not parse — which is a real
/// answer and the caller has to have one for it: the drive's copy can still be
/// protected by leaving it alone, it just cannot be shown.
pub fn what_the_player_left(
    root: &Path,
    written: &crate::library::Written,
) -> Option<booth_cli::rekordbox::anlz::Analysis> {
    let row = written.row.as_ref()?;
    let names = analysis_files(&row.analyze_path);
    let dat = std::fs::read(root.join(&names[0])).ok()?;
    let ext = std::fs::read(root.join(&names[1])).ok();
    booth_cli::rekordbox::anlz::read_files(&dat, ext.as_deref()).ok()
}

/// Which copy of a track's prep to keep.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Side {
    /// The collection's.
    Mine,
    /// The drive's.
    Theirs,
}

/// A track that has been edited here and on the drive since the two last
/// agreed.
///
/// Nothing can settle this on its own. The times say which is the newer and
/// that is the one to keep — but a time is not a reason, and the one thing
/// worse than losing an edit is losing it silently, so this is put to the
/// person rather than decided for them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub id: u32,
    /// When the collection's copy was last edited, if it has ever said.
    pub mine: Option<u64>,
    /// When the drive's was, from the newest of its analysis files.
    pub theirs: Option<u64>,
}

impl Conflict {
    /// Which side the clocks say is right, or `None` when they cannot say —
    /// either because one side has no time, or because they are the same
    /// second and there is nothing to choose between them.
    pub fn newer(&self) -> Option<Side> {
        let (mine, theirs) = (self.mine?, self.theirs?);
        match mine.cmp(&theirs) {
            std::cmp::Ordering::Greater => Some(Side::Mine),
            std::cmp::Ordering::Less => Some(Side::Theirs),
            std::cmp::Ordering::Equal => None,
        }
    }

    /// What to do about it when nobody has said: keep the newer, and keep the
    /// collection's when the clocks will not choose.
    ///
    /// The collection wins a tie because it is the side already in front of
    /// whoever is being asked: nothing they can see changes without a reason.
    pub fn default_side(&self) -> Side {
        self.newer().unwrap_or(Side::Mine)
    }
}

/// Tracks both sides have changed since the last sync.
///
/// `found` is what the drive says now, from [`on_the_drive`]. A track with no
/// stamp on either side is not a conflict: no evidence is not evidence of a
/// change, and refusing to write on the strength of it would make a drive
/// written by an older build unwritable.
pub fn conflicts(library: &Library, drive: &Drive, found: &HashMap<u32, Stamp>) -> Vec<Conflict> {
    let mut clashing = Vec::new();
    for written in &drive.written {
        let Some(track) = library.get(written.id) else { continue };
        if fingerprint(track) == written.prep {
            continue;
        }
        let (Some(before), Some(now)) = (written.theirs.as_ref(), found.get(&written.id)) else {
            continue;
        };
        if before == now {
            continue;
        }
        clashing.push(Conflict { id: written.id, mine: track.edited, theirs: now.at });
    }
    clashing
}

/// How serious a preflight finding is.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Checked, and fine.
    Ok,
    /// It will be written, and something about it is worse than it should be.
    Warn,
    /// The writer will refuse this file. The rest of the drive still goes.
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub level: Level,
    pub text: String,
}

/// Everything checkable before the write starts.
///
/// Each of these is a state that looks fine in a file browser and fails in a
/// booth — which is the only reason any of them is worth a line on the screen.
pub fn preflight(
    library: &Library,
    plan: &Plan,
    destination: &Path,
    is_image: bool,
    player: booth_cli::compat::Player,
    // What the drive is formatted as, from `filesystem`. Passed in rather than
    // asked for here so that the check is a function of its arguments: one
    // that read whatever the developer's scratch directory happens to be
    // turned a test of the collection into a test of the machine.
    formatted: Option<&str>,
) -> Vec<Check> {
    let tracks: Vec<&Track> = plan.writes().iter().filter_map(|id| library.get(*id)).collect();
    let mut checks = Vec::new();

    // -- formats a player cannot open
    //
    // Two different outcomes, kept apart because what happens to the file is
    // different. A format nothing here decodes never reaches the drive: a WMA
    // with no ffmpeg installed. One this player does not open but that can be
    // decoded goes on as an mp3 — a FLAC bound for a nexus deck, and an Ogg,
    // an Opus or a WMA bound for anything — and the library keeps its file.
    let refused: Vec<&&Track> = tracks
        .iter()
        .filter(|t| !t.format.is_empty() && !booth_cli::discover::decodable(&t.format))
        .collect();
    let too_new: Vec<&&Track> = tracks
        .iter()
        .filter(|t| !t.format.is_empty())
        .filter(|t| booth_cli::discover::decodable(&t.format) && !player.opens(&t.format))
        .collect();
    checks.push(match refused.len() {
        0 => Check {
            level: Level::Ok,
            text: format!("{} files are formats a player opens", tracks.len()),
        },
        n => Check {
            level: Level::Bad,
            text: format!(
                "{n} files nothing here decodes ({}) \u{2014} they will be skipped{}",
                list(refused.iter().map(|t| t.format.as_str())),
                match refused.iter().any(|t| booth_cli::audio::ffmpeg::needed_for(&t.format)) {
                    true => "; installing ffmpeg brings WMA in",
                    false => "",
                },
            ),
        },
    });
    if !too_new.is_empty() {
        checks.push(Check {
            level: Level::Warn,
            text: format!(
                "{} files are formats a {} does not open ({}) \u{2014} they go on as {} kbps \
                 mp3, and stay as they are here",
                too_new.len(),
                player.name(),
                list(too_new.iter().map(|t| t.format.as_str())),
                booth_cli::compat::Player::MP3_KBPS,
            ),
        });
    }

    // -- 32-bit float WAVs
    let floats = tracks.iter().filter(|t| t.float_samples).count();
    if floats > 0 {
        checks.push(Check {
            level: Level::Warn,
            text: format!(
                "{floats} files are 32-bit float WAV — they copy, and a player will refuse to \
                 load them. Re-encode to 24-bit first."
            ),
        });
    }

    // -- sample rates
    //
    // Anything above this player's ceiling goes on as an mp3 at the most it
    // takes, LAME bringing it down on the way: 176.4 and 192 kHz as well as
    // 96, which LAME takes as readily, measured. A file above every player's
    // ceiling is also offered a conversion in the library, which this does
    // not wait for.
    let ceiling = player.max_sample_rate();
    let khz = ceiling as f64 / 1000.0;
    let over = tracks.iter().filter(|t| t.sample_rate > ceiling).count();
    checks.push(match over {
        0 => {
            Check { level: Level::Ok, text: format!("all sample rates are {khz:.0} kHz or below") }
        }
        n => Check {
            level: Level::Warn,
            text: format!(
                "{n} files are above the {khz:.0} kHz a {} will take \u{2014} they go on as \
                 mp3 at 44.1 or 48 kHz, and stay as they are here",
                player.name()
            ),
        },
    });

    // -- path lengths, worked out with the writer's own rule
    //
    // Stems are measured too, and against their parent's artist, because that
    // is the folder the writer puts them in. They are the ones this catches:
    // a stem's name is its parent's plus "-vocals", so a track whose path fits
    // can have three companions whose paths do not.
    let long = tracks.iter().filter(|track| too_long(&track.artist, &track.path)).count()
        + plan
            .stems
            .iter()
            .filter(|(parent, path)| {
                library.get(*parent).is_some_and(|track| too_long(&track.artist, path))
            })
            .count();
    checks.push(match long {
        0 => Check {
            level: Level::Ok,
            text: format!(
                "all paths are under {} characters",
                booth_cli::commands::MAX_ON_DRIVE_PATH
            ),
        },
        n => Check {
            level: Level::Bad,
            text: format!("{n} paths are longer than a player will follow"),
        },
    });

    // -- beat grids
    let ungridded = tracks.iter().filter(|t| !t.has_grid).count();
    if ungridded > 0 {
        checks.push(Check {
            level: Level::Warn,
            text: format!(
                "{ungridded} files have no beat grid — they will load, without sync or quantize"
            ),
        });
    }

    // -- the filesystem, for a drive that is really a drive
    //
    // An image is written as FAT32 by this program, so there is nothing to
    // ask; a mounted volume was formatted by somebody else.
    if let Some(kind) = formatted.filter(|_| !is_image) {
        checks.push(mountable(kind, player));
    }

    // -- files FAT32 cannot hold at all
    //
    // An image is always FAT32, and a stick usually is, because it is the one
    // format every deck since 2009 mounts. Its ceiling is a byte under 4 GiB a
    // file, and a 24-bit 96 kHz WAV of a long record, or a recorded set, is
    // past it. The copy fails a long way into the write, after the preparation
    // that cost the most; this says so before any of it.
    let fat32 = is_image || formatted.is_some_and(is_fat);
    if fat32 {
        let too_big: Vec<&&Track> = tracks.iter().filter(|t| t.bytes >= FAT32_FILE_LIMIT).collect();
        if !too_big.is_empty() {
            checks.push(Check {
                level: Level::Bad,
                text: format!(
                    "{} files are 4 GB or larger, which FAT32 cannot hold \u{2014} they will fail \
                     to copy. Re-encode them, or use an exFAT stick for a booth that mounts one",
                    too_big.len()
                ),
            });
        }
    }

    checks.push(space(plan, destination, is_image));
    checks
}

/// The first size FAT32 cannot hold: 4 GiB. A file has to be at least a byte
/// under it, because the size field in a directory entry is 32 bits, and that
/// is the whole of the reason.
pub const FAT32_FILE_LIMIT: u64 = 4 * 1024 * 1024 * 1024;

/// Whether a filesystem name, as [`filesystem`] reports one, is FAT.
fn is_fat(kind: &str) -> bool {
    let name = kind.to_ascii_lowercase();
    ["msdos", "vfat", "fat", "fat32", "fat16"].contains(&name.as_str())
}

/// Whether a file would land on a path a player will not follow, asked with the
/// writer's own rule so that the two cannot come to disagree.
fn too_long(artist: &str, path: &Path) -> bool {
    let filename = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    booth_cli::commands::on_drive_path(artist, &filename).len()
        > booth_cli::commands::MAX_ON_DRIVE_PATH
}

/// Whether what is being written will fit.
fn space(plan: &Plan, destination: &Path, is_image: bool) -> Check {
    let needed = plan.add_bytes + plan.stem_bytes + analysis_allowance(plan);
    if is_image {
        // An image is created at the size the write needs, so the question is
        // whether the disk under it has room, not whether the image does.
        return Check {
            level: Level::Ok,
            text: format!("a {} image will be created", bytes(needed)),
        };
    }
    match free_space(destination) {
        None => Check {
            level: Level::Warn,
            text: format!("{} to write; free space on the drive is unknown", bytes(needed)),
        },
        Some(free) if free > needed => Check {
            level: Level::Ok,
            text: format!("{} to write, {} free after it", bytes(needed), bytes(free - needed)),
        },
        Some(free) => Check {
            level: Level::Bad,
            text: format!("{} to write and only {} free", bytes(needed), bytes(free)),
        },
    }
}

/// Room for the analysis files, which are written per file and are not part of
/// any file's size on disk: [`ANALYSIS_ALLOWANCE`] each.
///
/// Stems count. Each one is a row on the player with its own grid, waveform and
/// cues, so a drive carrying them needs four times this, not one.
fn analysis_allowance(plan: &Plan) -> u64 {
    (plan.writes().len() + plan.new_stems.len()) as u64 * ANALYSIS_ALLOWANCE
}

/// What the drive is formatted as, in the name its own operating system uses.
///
/// `None` when it cannot be found out, which is treated as not knowing rather
/// than as a pass — a check that invents an answer here is worse than one that
/// admits it has none.
#[cfg(target_os = "linux")]
pub fn filesystem(path: &Path) -> Option<String> {
    // The mount table, longest matching mount point first: a stick under
    // /media/dj/STICK is matched by that line and not by the "/" above it.
    let at = nearest_existing(path)?;
    let mounts = std::fs::read_to_string("/proc/self/mounts").ok()?;
    let mut best: Option<(usize, String)> = None;
    for line in mounts.lines() {
        let mut fields = line.split_whitespace().skip(1);
        let point = fields.next()?;
        let kind = fields.next()?;
        if !at.starts_with(point) {
            continue;
        }
        if best.as_ref().is_none_or(|(len, _)| point.len() > *len) {
            best = Some((point.len(), kind.to_string()));
        }
    }
    best.map(|(_, kind)| kind)
}

#[cfg(target_os = "macos")]
pub fn filesystem(path: &Path) -> Option<String> {
    use std::ffi::{CStr, CString};
    use std::os::unix::ffi::OsStrExt;

    let at = nearest_existing(path)?;
    let c_path = CString::new(at.as_os_str().as_bytes()).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::statfs(c_path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return None;
    }
    let stat = unsafe { stat.assume_init() };
    let name = unsafe { CStr::from_ptr(stat.f_fstypename.as_ptr()) };
    Some(name.to_string_lossy().into_owned())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn filesystem(_path: &Path) -> Option<String> {
    None
}

/// Whether a player will mount a drive formatted this way.
///
/// The one failure here that is not a player ignoring a file it does not know
/// about: a drive it will not mount is a drive with nothing on it, however
/// perfectly everything was written. exFAT arrived with the CDJ-3000 line, so
/// a stick somebody formatted on a modern Mac is a stick a nexus deck shows as
/// empty. NTFS no player has ever read.
///
/// Named rather than matched exactly, because each platform spells these
/// differently — "msdos" and "vfat" are both FAT32, "exfat" and "exFAT" are
/// both exFAT — and an unfamiliar name is reported as unknown rather than
/// guessed at.
fn mountable(kind: &str, player: booth_cli::compat::Player) -> Check {
    let name = kind.to_ascii_lowercase();
    let fat = is_fat(kind);
    let hfs = name.starts_with("hfs") || name == "apfs";
    let exfat = name.contains("exfat");
    let ntfs = name.contains("ntfs");

    if ntfs {
        return Check {
            level: Level::Bad,
            text: "the drive is NTFS, which no player mounts \u{2014} reformat it as FAT32, \
                   or nothing written to it will be seen"
                .to_string(),
        };
    }
    if exfat && !player.reads_exfat() {
        return Check {
            level: Level::Bad,
            text: format!(
                "the drive is exFAT, which a {} will not mount \u{2014} reformat it as FAT32, \
                 or the drive will read as empty",
                player.name()
            ),
        };
    }
    if exfat {
        return Check {
            level: Level::Ok,
            text: format!("the drive is exFAT, which a {} mounts", player.name()),
        };
    }
    // APFS is here with HFS+ because a player that reads one reads the other,
    // and because a Mac-formatted stick is the common case for both.
    if fat || hfs {
        return Check {
            level: Level::Ok,
            text: format!("the drive is {kind}, which players mount"),
        };
    }
    Check {
        level: Level::Warn,
        text: format!("the drive is {kind}; whether a player mounts one is not known here"),
    }
}

/// A few of something, and then "+n".
fn list<'a>(items: impl Iterator<Item = &'a str>) -> String {
    let mut seen: Vec<&str> = items.collect();
    seen.sort_unstable();
    seen.dedup();
    match seen.len() {
        0..=3 => seen.join(", "),
        n => format!("{}, +{}", seen[..3].join(", "), n - 3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{CueMark, Phrase, Playlist, Written};

    fn library_with(tracks: usize) -> (Library, Vec<u32>) {
        let mut library = Library::new();
        let mut ids = Vec::new();
        for i in 0..tracks {
            let id = library.add(Path::new(&format!("/music/track{i}.flac")));
            let track = library.get_mut(id).unwrap();
            track.artist = format!("Artist {i}");
            track.title = format!("Track {i}");
            track.bytes = 40 * 1024 * 1024;
            track.bpm = 128.0;
            track.key = "8A".into();
            track.has_grid = true;
            track.analyzed = true;
            track.sample_rate = 44_100;
            ids.push(id);
        }
        library.playlists.push(Playlist {
            name: "peak".into(),
            folder: "Sat".into(),
            tracks: ids.clone(),
        });
        (library, ids)
    }

    #[test]
    fn a_drive_written_before_playlists_were_recorded_claims_only_the_collections_own() {
        let mut library = Library::default();
        library.add_playlist("Peak", "Sat").unwrap();
        let row = booth_cli::export::pdb::Track {
            file_path: "/Contents/a.mp3".into(),
            ..Default::default()
        };
        let written = vec![Written { id: 1, row: Some(row), ..Default::default() }];
        let drive = Drive { written, ..Default::default() };
        let put = put_there(&library, &drive);
        assert_eq!(put.len(), 1);
        assert_eq!((put[0].folder.as_str(), put[0].name.as_str()), ("Sat", "Peak"));
        assert_eq!(put[0].files, ["/Contents/a.mp3"]);
        // A stick this computer has never written: nothing on it is its own.
        assert!(put_there(&library, &Drive::default()).is_empty());
    }

    fn drive_for(library: &Library, written: &[u32]) -> Drive {
        Drive {
            label: "SANDISK-64".into(),
            path: PathBuf::from("/Volumes/SANDISK-64"),
            playlist: "peak".into(),
            written: written
                .iter()
                .map(|id| Written {
                    id: *id,
                    prep: fingerprint(library.get(*id).unwrap()),
                    ..Written::default()
                })
                .collect(),
            ..Drive::default()
        }
    }

    fn field(id: &str) -> &'static booth_cli::export::settings::Field {
        booth_cli::export::settings::FIELDS.iter().find(|f| f.id == id).unwrap()
    }

    fn steps_of(steps: &[SettingsStep]) -> Vec<(Kind, Step)> {
        steps.iter().map(|s| (s.kind, s.step)).collect()
    }

    #[test]
    fn a_track_moved_to_another_level_is_written_to_the_drive_again() {
        // The copy keeps its name, its cues and its grid, so without the level
        // the drive would go on playing the old audio and be called up to date.
        let mut library = Library::default();
        let id = library.add(Path::new("/music/a.flac"));
        let at = |library: &mut Library, lufs| {
            let track = library.get_mut(id).unwrap();
            track.levelled = Some(crate::library::Levelled { lufs, ..Default::default() });
            fingerprint(track)
        };
        let never = fingerprint(library.get(id).unwrap());
        let quiet = at(&mut library, -18.0);
        assert_ne!(never, quiet);
        assert_ne!(quiet, at(&mut library, -12.0));
        assert_eq!(quiet, at(&mut library, -18.0));
    }

    #[test]
    fn a_collection_with_no_settings_puts_none_on_a_drive_and_the_plan_says_nothing_of_them() {
        let (library, ids) = library_with(2);
        let drive = drive_for(&library, &ids);
        assert!(settings_steps(&library, &drive, None, false).is_empty());
        assert_eq!(plan(&library, &drive).delta(), "up to date");
    }

    #[test]
    fn settings_a_drive_has_never_had_wait_until_a_write_records_them_as_booths() {
        let (mut library, ids) = library_with(2);
        library.settings = Some(settings::Settings::rekordbox());
        let mut drive = drive_for(&library, &ids);
        let waiting = plan(&library, &drive);
        assert_eq!(waiting.delta(), "settings");
        assert!(waiting.settings.iter().all(|s| s.step == Step::Write));

        let set = library.settings.clone().unwrap();
        drive.settings = settings_record(&waiting.settings, &set, &drive.settings);
        assert!(drive.settings.iter().all(|r| r.ours));
        assert_eq!(plan(&library, &drive).delta(), "up to date");

        library.settings.as_mut().unwrap().set(field("quantize"), 0x80);
        let changed = plan(&library, &drive);
        assert_eq!(changed.delta(), "settings");
        assert_eq!(changed.settings[0].step, Step::Replace);
        assert!(changed.settings[1..].iter().all(|s| s.step == Step::Same));
    }

    #[test]
    fn a_drive_keeps_settings_a_player_saved_and_booths_own_are_replaced_when_they_change() {
        let root = std::env::temp_dir().join(format!("booth-my-settings-{}", std::process::id()));
        let pioneer = root.join("PIONEER");
        std::fs::create_dir_all(&pioneer).unwrap();
        let (mut library, ids) = library_with(1);
        let mut set = settings::Settings::rekordbox();
        let mut drive = drive_for(&library, &ids);
        drive.path = root.clone();

        // The last write put Booth's set on. Since then a player has saved its
        // own player settings over MYSETTING2, and the mixer's file is gone.
        library.settings = Some(set.clone());
        let first = settings_steps(&library, &drive, Some(&root), false);
        drive.settings = settings_record(&first, &set, &[]);
        for file in set.files() {
            std::fs::write(pioneer.join(file.kind().file_name()), file.bytes()).unwrap();
        }
        let mut saved = set.file(Kind::Player2).clone();
        saved.set(field("beat_jump_beat_value").at, 0x87);
        std::fs::write(pioneer.join("MYSETTING2.DAT"), saved.bytes()).unwrap();
        std::fs::remove_file(pioneer.join("DJMMYSETTING.DAT")).unwrap();

        set.set(field("tempo_range"), 0x83);
        set.set(field("jog_display_mode"), 0x83);
        library.settings = Some(set.clone());
        let now = settings_steps(&library, &drive, Some(&root), false);
        assert_eq!(
            steps_of(&now),
            [
                (Kind::Player, Step::Replace),
                (Kind::Player2, Step::Keep),
                (Kind::Mixer, Step::Write),
                (Kind::General, Step::Same),
            ]
        );
        assert_eq!(now[1].theirs.as_deref(), Some(saved.digest().as_str()));
        let asked = settings_steps(&library, &drive, Some(&root), true);
        assert_eq!(asked[1].step, Step::Over);

        // Once written, it is the drive's own in the record, and the plan
        // drawn from the record alone does not go on asking to write it.
        drive.settings = settings_record(&now, &set, &drive.settings);
        let kept = drive.settings.iter().find(|r| r.file == "MYSETTING2.DAT").unwrap();
        assert!(!kept.ours);
        let later = plan(&library, &drive);
        assert_eq!(later.settings[1].step, Step::Keep);
        assert_eq!(later.delta(), "up to date");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_empty_drive_is_all_additions() {
        let (library, ids) = library_with(3);
        let drive = drive_for(&library, &[]);
        let plan = plan(&library, &drive);

        assert_eq!(plan.add, ids);
        assert!(plan.update.is_empty() && plan.remove.is_empty());
        assert_eq!(plan.add_bytes, 3 * 40 * 1024 * 1024);
        assert_eq!(plan.delta(), "3 to add");
    }

    #[test]
    fn a_drive_that_matches_the_playlist_has_nothing_to_do() {
        let (library, ids) = library_with(3);
        let drive = drive_for(&library, &ids);
        let plan = plan(&library, &drive);

        assert!(plan.is_empty());
        assert_eq!(plan.delta(), "up to date");
    }

    #[test]
    fn moving_a_cue_makes_a_track_an_update_rather_than_an_addition() {
        let (mut library, ids) = library_with(3);
        let drive = drive_for(&library, &ids);

        library.get_mut(ids[1]).unwrap().cues.push(CueMark {
            letter: 3,
            time_ms: 64_000,
            label: "drop".into(),
            color: [0, 0, 0],
            loop_end_ms: None,
            yours: false,
        });

        let plan = plan(&library, &drive);
        assert!(plan.add.is_empty(), "the file is already there");
        assert_eq!(plan.update.len(), 1);
        assert_eq!(plan.update[0].0, ids[1]);
        assert!(plan.update[0].1.contains("1 cues"), "{}", plan.update[0].1);
        assert_eq!(plan.delta(), "1 changed");
    }

    #[test]
    fn a_track_taken_out_of_the_playlist_is_a_removal() {
        let (mut library, ids) = library_with(3);
        let drive = drive_for(&library, &ids);
        library.playlists[0].tracks.retain(|id| *id != ids[0]);

        let plan = plan(&library, &drive);
        assert_eq!(plan.remove, vec![ids[0]]);
        assert!(plan.add.is_empty());
    }

    #[test]
    fn the_fingerprint_notices_prep_and_ignores_the_rest() {
        let (mut library, ids) = library_with(1);
        let before = fingerprint(library.get(ids[0]).unwrap());

        // Things the player will see.
        library.get_mut(ids[0]).unwrap().bpm = 130.0;
        assert_ne!(fingerprint(library.get(ids[0]).unwrap()), before);
        library.get_mut(ids[0]).unwrap().bpm = 128.0;
        assert_eq!(fingerprint(library.get(ids[0]).unwrap()), before);

        library.get_mut(ids[0]).unwrap().phrases.push(Phrase {
            start_ms: 0,
            end_ms: 1_000,
            kind: "intro".into(),
        });
        assert_ne!(fingerprint(library.get(ids[0]).unwrap()), before);
        library.get_mut(ids[0]).unwrap().phrases.clear();

        // Things it will not: play counts, tags, when it was added.
        let track = library.get_mut(ids[0]).unwrap();
        track.play_count += 7;
        track.tags.push("peak".into());
        track.last_played = Some(1);
        assert_eq!(
            fingerprint(library.get(ids[0]).unwrap()),
            before,
            "a play count should not rewrite the drive"
        );
    }

    /// Which copy of a track to keep, when both have moved.
    mod when_the_player_has_been_at_it {
        use super::*;
        use booth_cli::export::pdb;

        /// A drive holding one track, with a row naming its analysis file and
        /// a record of what that file looked like at the time.
        fn drive_holding(library: &Library, id: u32, theirs: Option<Stamp>) -> Drive {
            let mut drive = drive_for(library, &[id]);
            drive.written[0].row = Some(pdb::Track {
                analyze_path: "/PIONEER/USBANLZ/P016/0000c1b2/ANLZ0000.DAT".into(),
                ..pdb::Track::default()
            });
            drive.written[0].theirs = theirs;
            drive
        }

        fn stamp(size: u64, at: u64) -> Stamp {
            Stamp {
                files: vec![format!("PIONEER/USBANLZ/P016/0000c1b2/ANLZ0000.DAT:{size}:{at}")],
                counts: vec![0, 0, 0, 0],
                at: Some(at),
            }
        }

        /// What the drive says now, as [`on_the_drive`] would return it.
        fn now(id: u32, stamp: Stamp) -> HashMap<u32, Stamp> {
            HashMap::from([(id, stamp)])
        }

        #[test]
        fn a_track_changed_in_both_places_is_a_question() {
            let (mut library, ids) = library_with(1);
            let drive = drive_holding(&library, ids[0], Some(stamp(4_000, 100)));
            // Edited here since the write.
            let track = library.get_mut(ids[0]).unwrap();
            track.bpm = 130.0;
            track.edited = Some(300);

            let clashing = conflicts(&library, &drive, &now(ids[0], stamp(4_200, 200)));
            assert_eq!(clashing.len(), 1, "{clashing:?}");
            assert_eq!(clashing[0].mine, Some(300));
            assert_eq!(clashing[0].theirs, Some(200));
            // Ours is the later of the two, so that is what it starts on.
            assert_eq!(clashing[0].newer(), Some(Side::Mine));
        }

        #[test]
        fn a_track_only_the_player_touched_is_not_a_question() {
            // Nothing here changed, so nothing here is going to be written
            // over it. There is nothing to ask.
            let (library, ids) = library_with(1);
            let drive = drive_holding(&library, ids[0], Some(stamp(4_000, 100)));
            assert!(conflicts(&library, &drive, &now(ids[0], stamp(4_200, 200))).is_empty());
        }

        #[test]
        fn a_track_only_we_touched_is_not_a_question_either() {
            let (mut library, ids) = library_with(1);
            let drive = drive_holding(&library, ids[0], Some(stamp(4_000, 100)));
            library.get_mut(ids[0]).unwrap().bpm = 130.0;
            // The drive is exactly as it was left.
            assert!(conflicts(&library, &drive, &now(ids[0], stamp(4_000, 100))).is_empty());
        }

        #[test]
        fn a_drive_that_was_never_stamped_is_never_refused() {
            // Written by a build from before any of this existed. No evidence
            // is not evidence of a change, and treating it as one would make
            // every older drive unwritable.
            let (mut library, ids) = library_with(1);
            let drive = drive_holding(&library, ids[0], None);
            library.get_mut(ids[0]).unwrap().bpm = 130.0;
            assert!(conflicts(&library, &drive, &now(ids[0], stamp(9_999, 999))).is_empty());
        }

        #[test]
        fn a_counter_moving_is_a_change_even_when_the_files_have_not() {
            // The columns the format keeps for exactly this. What a player
            // writes into them is undocumented, so they are read as evidence
            // and never as proof of the negative — but evidence is evidence.
            let (mut library, ids) = library_with(1);
            let drive = drive_holding(&library, ids[0], Some(stamp(4_000, 100)));
            library.get_mut(ids[0]).unwrap().bpm = 130.0;

            let bumped = Stamp { counts: vec![1, 2, 0, 0], ..stamp(4_000, 100) };
            assert_eq!(conflicts(&library, &drive, &now(ids[0], bumped)).len(), 1);
        }

        #[test]
        fn the_later_edit_is_the_one_a_row_starts_on() {
            let later_there = Conflict { id: 1, mine: Some(100), theirs: Some(200) };
            assert_eq!(later_there.default_side(), Side::Theirs);

            let later_here = Conflict { id: 1, mine: Some(300), theirs: Some(200) };
            assert_eq!(later_here.default_side(), Side::Mine);

            // Where the clocks will not choose, the collection keeps it: it is
            // the side somebody can look at and correct afterwards.
            let same = Conflict { id: 1, mine: Some(200), theirs: Some(200) };
            assert_eq!(same.newer(), None);
            assert_eq!(same.default_side(), Side::Mine);

            let unknown = Conflict { id: 1, mine: None, theirs: Some(200) };
            assert_eq!(unknown.newer(), None);
            assert_eq!(unknown.default_side(), Side::Mine);
        }

        #[test]
        fn the_three_files_beside_a_track_are_found_from_the_one_the_row_names() {
            assert_eq!(
                analysis_files("/PIONEER/USBANLZ/P016/0000c1b2/ANLZ0000.DAT"),
                [
                    "PIONEER/USBANLZ/P016/0000c1b2/ANLZ0000.DAT".to_string(),
                    "PIONEER/USBANLZ/P016/0000c1b2/ANLZ0000.EXT".to_string(),
                    "PIONEER/USBANLZ/P016/0000c1b2/ANLZ0000.2EX".to_string(),
                ]
            );
        }

        #[test]
        fn reading_a_real_drive_notices_a_file_that_changed_and_nothing_else() {
            let root =
                std::env::temp_dir().join(format!("booth-drive-edits-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let folder = root.join("PIONEER/USBANLZ/P016/0000c1b2");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("ANLZ0000.DAT"), b"cues as written").unwrap();
            std::fs::write(folder.join("ANLZ0000.EXT"), b"named cues").unwrap();

            let (library, ids) = library_with(1);
            let drive = drive_holding(&library, ids[0], None);

            let before = on_the_drive(&root, &drive, None);
            let before = before.get(&ids[0]).expect("nothing found for a track that is there");
            assert_eq!(before.files.len(), 2, "the .2EX is not there and is not invented");
            assert!(before.at.is_some());
            // No OneLibrary database to read, which is not the same as four
            // zeroes and must not read as them.
            assert!(before.counts.is_empty());

            // What a deck doing something to the track looks like from here.
            std::fs::write(folder.join("ANLZ0000.EXT"), b"named cues, one of them moved").unwrap();
            let after = on_the_drive(&root, &drive, None);
            assert_ne!(after.get(&ids[0]), Some(before), "an edited file read as unchanged");

            // And reading it twice without touching it does not.
            assert_eq!(on_the_drive(&root, &drive, None), after);

            std::fs::remove_dir_all(&root).unwrap();
        }

        #[test]
        fn a_track_whose_files_are_gone_is_not_stamped_as_empty() {
            // Nothing found is not the same as finding nothing, and an empty
            // stamp compared against a real one would read as a change on
            // every sync.
            let (library, ids) = library_with(1);
            let drive = drive_holding(&library, ids[0], None);
            let found = on_the_drive(Path::new("/nowhere-at-all"), &drive, None);
            assert!(found.is_empty(), "{found:?}");
        }

        /// The path a stem's analysis files sit at, which is nowhere near its
        /// parent's: the directory is hashed from the audio path.
        const STEM_DAT: &str = "/PIONEER/USBANLZ/P030/00006710/ANLZ0000.DAT";

        /// The same drive, with a stem on it as well.
        fn drive_holding_a_stem(library: &Library, id: u32) -> Drive {
            let mut drive = drive_holding(library, id, None);
            drive.written[0].stems = vec![(
                PathBuf::from("/music/a-drums.mp3"),
                pdb::Track { analyze_path: STEM_DAT.into(), ..pdb::Track::default() },
            )];
            drive
        }

        #[test]
        fn a_stems_analysis_files_are_stamped_with_its_parents() {
            // They were not, for a long time, and a CDJ-3000 crashed on a
            // stem for five days through four syncs because of it: the file
            // was damaged, nothing here was looking at it, and every
            // comparison of what the drive held went on saying there was
            // nothing to do. A stem has its own row, its own directory and
            // its own three files, and all of it belongs to the track.
            let root =
                std::env::temp_dir().join(format!("booth-stem-stamp-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            for dat in ["PIONEER/USBANLZ/P016/0000c1b2", "PIONEER/USBANLZ/P030/00006710"] {
                std::fs::create_dir_all(root.join(dat)).unwrap();
                std::fs::write(root.join(dat).join("ANLZ0000.DAT"), b"a grid and cues").unwrap();
            }

            let (library, ids) = library_with(1);
            let drive = drive_holding_a_stem(&library, ids[0]);
            let found = on_the_drive(&root, &drive, None);
            let before = found.get(&ids[0]).expect("nothing found for a track that is there");
            assert_eq!(before.files.len(), 2, "the stem's file is not in the stamp: {before:?}");

            // The thing that was invisible: the stem's file changes and the
            // parent's does not.
            std::fs::write(
                root.join("PIONEER/USBANLZ/P030/00006710/ANLZ0000.DAT"),
                b"a grid the deck rewrote",
            )
            .unwrap();
            let after = on_the_drive(&root, &drive, None);
            assert_ne!(
                after.get(&ids[0]),
                Some(before),
                "a stem's analysis file changed underneath and read as unchanged"
            );

            std::fs::remove_dir_all(&root).unwrap();
        }

        #[test]
        fn a_file_a_player_cannot_read_is_written_again_without_being_asked() {
            // A damaged file is not a conflict. There is nothing on the drive
            // worth keeping, the collection's copy is the only good one, and
            // the prep fingerprint — which only ever answers "has anything
            // changed here" — will say there is nothing to do for ever.
            let root =
                std::env::temp_dir().join(format!("booth-unreadable-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let folder = root.join("PIONEER/USBANLZ/P030/00006710");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("ANLZ0000.DAT"), b"not an analysis file at all").unwrap();

            let (library, ids) = library_with(1);
            let drive = drive_holding_a_stem(&library, ids[0]);

            let broken = unreadable(&root, &drive);
            assert_eq!(broken.len(), 1, "{broken:?}");
            assert_eq!(broken[0].0, ids[0]);
            assert!(broken[0].1.contains("ANLZ0000.DAT"), "{}", broken[0].1);

            // Nothing has changed in the collection, so the plan on its own
            // has nothing to say — which is exactly the state the stick was
            // stuck in.
            assert!(plan(&library, &drive).update.is_empty());
            let told = plan_also_rewriting(&library, &drive, &[ids[0]]);
            assert_eq!(told.update.len(), 1, "{told:?}");

            std::fs::remove_dir_all(&root).unwrap();
        }

        #[test]
        fn a_drive_holding_what_was_written_to_it_has_nothing_to_rewrite() {
            let root = std::env::temp_dir().join(format!("booth-readable-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let folder = root.join("PIONEER/USBANLZ/P016/0000c1b2");
            std::fs::create_dir_all(&folder).unwrap();

            let grid = booth_cli::export::BeatGrid::constant(128.0, 0, 3_000);
            let waveforms = booth_cli::export::waveform::WaveformData::silent(3.0);
            let dat = booth_cli::export::anlz::Analysis {
                on_drive_path: "/Contents/a.flac",
                grid: &grid,
                cues: &[],
                waveforms: &waveforms,
                structure: None,
                vbr: None,
            }
            .dat();
            std::fs::write(folder.join("ANLZ0000.DAT"), &dat).unwrap();

            let (library, ids) = library_with(1);
            let drive = drive_holding(&library, ids[0], None);
            assert!(unreadable(&root, &drive).is_empty());

            std::fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn everything_the_fingerprint_watches_is_something_the_prep_carries() {
        // The two have to cover the same ground. Something in the prep that is
        // not in the fingerprint is an edit written without being noticed, and
        // so never written at all; something in the fingerprint that is not in
        // the prep is a track rewritten with the same contents for ever.
        let (mut library, ids) = library_with(1);
        let id = ids[0];
        library.get_mut(id).unwrap().cues.push(crate::library::CueMark {
            letter: 1,
            time_ms: 4_000,
            label: "drop".into(),
            color: [1, 2, 3],
            loop_end_ms: None,
            yours: false,
        });
        library.get_mut(id).unwrap().phrases.push(Phrase {
            start_ms: 0,
            end_ms: 8_000,
            kind: "intro".into(),
        });

        let before = (fingerprint(library.get(id).unwrap()), prep(library.get(id).unwrap()));

        // A cue renamed. It goes on the drive, so it has to count as a change.
        library.get_mut(id).unwrap().cues[0].label = "hold me closer now".into();
        let after = (fingerprint(library.get(id).unwrap()), prep(library.get(id).unwrap()));
        assert_ne!(after.0, before.0, "renaming a cue left the drive thinking it was up to date");
        assert_ne!(after.1, before.1);

        // And recoloured.
        library.get_mut(id).unwrap().cues[0].color = [9, 9, 9];
        assert_ne!(fingerprint(library.get(id).unwrap()), after.0);

        // A play count is neither.
        let unchanged = (fingerprint(library.get(id).unwrap()), prep(library.get(id).unwrap()));
        library.get_mut(id).unwrap().play_count += 1;
        assert_eq!(
            (fingerprint(library.get(id).unwrap()), prep(library.get(id).unwrap())),
            unchanged
        );
    }

    #[test]
    fn a_loop_in_the_collection_goes_on_the_drive_a_loop_and_moving_its_end_is_a_change() {
        use booth_cli::export::CueKind;
        let (mut library, ids) = library_with(1);
        let id = ids[0];
        library.get_mut(id).unwrap().cues.push(crate::library::CueMark {
            letter: 3,
            time_ms: 12_000,
            label: "roll".into(),
            color: [1, 2, 3],
            loop_end_ms: Some(13_875),
            yours: false,
        });
        let written = prep(library.get(id).unwrap());
        assert_eq!(written.cues[0].kind, CueKind::Loop { end_ms: 13_875 });

        let before = fingerprint(library.get(id).unwrap());
        library.get_mut(id).unwrap().cues[0].loop_end_ms = Some(15_750);
        assert_ne!(fingerprint(library.get(id).unwrap()), before, "the drive has the old end");

        // An end that is not after the start is no loop a player can play.
        library.get_mut(id).unwrap().cues[0].loop_end_ms = Some(12_000);
        assert_eq!(prep(library.get(id).unwrap()).cues[0].kind, CueKind::Point);
    }

    #[test]
    fn a_track_nobody_has_analysed_hands_the_exporter_no_tempo_to_trust() {
        // A tempo with no grid behind it is a guess off a file name, and the
        // beat tracker given a guess as a fact produces a grid that is
        // confidently wrong rather than measured.
        let (mut library, ids) = library_with(1);
        library.get_mut(ids[0]).unwrap().has_grid = false;
        assert_eq!(prep(library.get(ids[0]).unwrap()).bpm, None);

        library.get_mut(ids[0]).unwrap().has_grid = true;
        assert_eq!(prep(library.get(ids[0]).unwrap()).bpm, Some(128.0));
    }

    #[test]
    fn a_tempo_below_the_stored_precision_is_not_a_change() {
        let (mut library, ids) = library_with(1);
        let before = fingerprint(library.get(ids[0]).unwrap());
        // The format stores hundredths, so anything under that is not visible
        // to the player and must not mark the track for rewriting.
        library.get_mut(ids[0]).unwrap().bpm = 128.0001;
        assert_eq!(fingerprint(library.get(ids[0]).unwrap()), before);
    }

    #[test]
    fn a_drive_plans_across_every_playlist_it_carries() {
        let (mut library, ids) = library_with(4);
        // Two lists that overlap: a track in both is one track on the drive.
        library.playlists[0].tracks = vec![ids[0], ids[1]];
        library.playlists.push(Playlist {
            name: "warm".into(),
            folder: "Sat".into(),
            tracks: vec![ids[1], ids[2]],
        });
        let drive =
            Drive { playlists: vec!["peak".into(), "warm".into()], ..drive_for(&library, &[]) };

        let plan = plan(&library, &drive);
        assert_eq!(plan.add, vec![ids[0], ids[1], ids[2]], "the union, in first-seen order");
        assert_eq!(plan.add_bytes, 3 * 40 * 1024 * 1024, "the shared track is not paid for twice");
        assert!(!plan.add.contains(&ids[3]), "a track in neither list stays off");
    }

    #[test]
    fn taking_a_playlist_off_a_drive_marks_what_only_it_wanted_for_removal() {
        let (mut library, ids) = library_with(2);
        library.playlists[0].tracks = vec![ids[0]];
        library.playlists.push(Playlist {
            name: "warm".into(),
            folder: String::new(),
            tracks: vec![ids[1]],
        });

        // Both were written; now only one list is carried.
        let drive = Drive { playlists: vec!["peak".into()], ..drive_for(&library, &ids) };
        let plan = plan(&library, &drive);
        assert_eq!(plan.remove, vec![ids[1]]);
        assert!(plan.add.is_empty());
    }

    #[test]
    fn a_rendered_kit_goes_on_unless_the_drive_is_told_not_to() {
        let (mut library, ids) = library_with(1);
        let track = library.get_mut(ids[0]).unwrap();
        track.stems.vocals = Some("/stems/a-vocals.wav".into());
        track.stems.melody = Some("/stems/a-melody.wav".into());
        track.stems.drums = Some("/stems/a-drums.wav".into());

        let mut drive = drive_for(&library, &[]);
        assert_eq!(plan(&library, &drive).stems.len(), 3, "a rendered kit was left behind");

        drive.skip_stems = true;
        assert!(plan(&library, &drive).stems.is_empty());
    }

    #[test]
    fn stems_already_on_the_drive_do_not_keep_it_looking_out_of_date() {
        // Carrying kits by default is only bearable if a drive that has them
        // says so. Counting every stem as work would put "3 stems" on the dock
        // for ever and copy them again on every write.
        let (mut library, ids) = library_with(1);
        give_stems(&mut library, ids[0]);
        let drive = written_drive(&library, &ids, true);

        let plan = plan(&library, &drive);
        assert_eq!(plan.stems.len(), 3, "the drive is still meant to hold them");
        assert!(plan.new_stems.is_empty(), "they would be copied again: {:?}", plan.new_stems);
        assert!(plan.is_empty(), "{}", plan.delta());
        assert_eq!(plan.stem_bytes, 0, "space was reserved for files already there");
    }

    #[test]
    fn the_preflight_asks_the_booth_the_drive_is_going_to() {
        use booth_cli::compat::Player;
        let (mut library, ids) = library_with(1);
        {
            let track = library.get_mut(ids[0]).unwrap();
            track.format = "flac".into();
            track.sample_rate = 96_000;
        }
        let drive = drive_for(&library, &[]);
        let plan = plan(&library, &drive);
        let said = |player| {
            preflight(&library, &plan, Path::new("/tmp"), false, player, None)
                .iter()
                .map(|check| format!("{:?} {}", check.level, check.text))
                .collect::<Vec<_>>()
                .join("\n")
        };

        let now = said(Player::Cdj3000);
        assert!(now.contains("all sample rates are 96 kHz or below"), "{now}");
        assert!(!now.contains("will not load"), "nothing is wrong with this track: {now}");

        // Same file, older booth. The track still goes on, as an mp3 the deck
        // can play, and the collection's own FLAC is left where it is — so
        // this is a note about what the drive will carry, not a refusal.
        let older = said(Player::Cdj2000Nxs2);
        assert!(
            older.contains("Warn") && older.contains("48 kHz a CDJ-2000NXS2 will take"),
            "{older}"
        );
        assert!(older.contains("go on as mp3 at 44.1 or 48 kHz"), "{older}");
        assert!(older.contains("stay as they are here"), "{older}");

        // A generation back it is the format, and the same thing happens to
        // it. "They will be skipped" is what is said about a file the writer
        // refuses, and a FLAC is not one.
        let oldest = said(Player::Cdj2000Nexus);
        assert!(oldest.contains("a CDJ-2000NXS does not open"), "{oldest}");
        assert!(oldest.contains("go on as 320 kbps mp3"), "{oldest}");
        assert!(
            !oldest.contains("they will be skipped"),
            "a FLAC is not skipped by the writer, and saying so would be a lie: {oldest}"
        );
    }

    #[test]
    fn a_drive_an_older_deck_will_not_mount_is_the_one_thing_that_cannot_be_ignored() {
        use booth_cli::compat::Player;
        // Everything else a generation does not understand, it skips. A drive
        // it will not mount is a drive with nothing on it, however perfectly
        // everything was written — so this is the check that has to know which
        // booth the stick is going to.
        assert_eq!(mountable("exfat", Player::Cdj3000).level, Level::Ok);
        let older = mountable("exfat", Player::Cdj2000Nxs2);
        assert_eq!(older.level, Level::Bad);
        assert!(older.text.contains("CDJ-2000NXS2 will not mount"), "{}", older.text);
        assert!(older.text.contains("FAT32"), "and say what to do about it: {}", older.text);

        // NTFS is nobody's, whichever generation is asked.
        for player in Player::ALL {
            let ntfs = mountable("ntfs3", player);
            assert_eq!(ntfs.level, Level::Bad, "{}", player.name());
            assert!(ntfs.text.contains("no player mounts"), "{}", ntfs.text);
        }

        // Spelled however the platform spells it.
        for name in ["msdos", "vfat", "FAT32", "hfs", "apfs"] {
            assert_eq!(mountable(name, Player::Cdj2000Nexus).level, Level::Ok, "{name}");
        }

        // And something nobody here has heard of is admitted to rather than
        // guessed at in either direction.
        let unknown = mountable("btrfs", Player::Cdj3000);
        assert_eq!(unknown.level, Level::Warn);
        assert!(unknown.text.contains("not known here"), "{}", unknown.text);
    }

    #[test]
    fn a_format_nothing_decodes_is_skipped_and_one_no_player_opens_goes_on_as_mp3() {
        // What nothing here decodes never reaches the drive, whichever booth
        // is being targeted, and "they will be skipped" is the true thing to
        // say about it. An Ogg is decoded, and goes on as an mp3 everywhere.
        let (mut library, ids) = library_with(2);
        library.get_mut(ids[0]).unwrap().format = "ape".into();
        library.get_mut(ids[1]).unwrap().format = "ogg".into();
        let drive = drive_for(&library, &[]);
        let plan = plan(&library, &drive);
        for player in booth_cli::compat::Player::ALL {
            let checks = preflight(&library, &plan, Path::new("/tmp"), false, player, None);
            let skipped =
                checks.iter().find(|c| c.level == Level::Bad && c.text.contains("be skipped"));
            assert!(
                skipped.is_some_and(|c| c.text.starts_with("1 files") && c.text.contains("ape")),
                "{}: {checks:#?}",
                player.name()
            );
            assert!(
                checks.iter().any(|c| c.level == Level::Warn
                    && c.text.contains("(ogg)")
                    && c.text.contains("go on as 320 kbps mp3")),
                "{}: {checks:#?}",
                player.name()
            );
        }
    }

    #[test]
    fn a_stem_whose_path_is_too_long_is_caught_before_the_write() {
        let (mut library, ids) = library_with(1);
        // The track's own path is short. Its stem's is not: a stem is named
        // after its parent plus the part it is, so a track that fits can carry
        // three companions that do not, and the folder the length is measured
        // against is the parent's.
        library.get_mut(ids[0]).unwrap().stems.vocals =
            Some(PathBuf::from(format!("/stems/{}-vocals.wav", "B".repeat(240))));

        let drive = drive_for(&library, &[]);
        let plan = plan(&library, &drive);
        let checks = preflight(
            &library,
            &plan,
            Path::new("/tmp"),
            false,
            booth_cli::compat::Player::default(),
            None,
        );
        assert!(
            checks.iter().any(|c| c.level == Level::Bad && c.text.contains("longer")),
            "a stem the writer will refuse passed the preflight: {checks:#?}"
        );
    }

    #[test]
    fn the_room_left_for_analysis_counts_the_stems_as_well() {
        let (mut library, ids) = library_with(1);
        let track = library.get_mut(ids[0]).unwrap();
        track.stems.vocals = Some("/stems/a-vocals.wav".into());
        track.stems.drums = Some("/stems/a-drums.wav".into());
        track.stems.melody = Some("/stems/a-melody.wav".into());

        let bare = analysis_allowance(&plan(
            &library,
            &Drive { skip_stems: true, ..drive_for(&library, &[]) },
        ));
        let carrying = analysis_allowance(&plan(&library, &drive_for(&library, &[])));
        // Each stem is a row on the player, with a grid, a waveform and cues of
        // its own on the drive. A drive carrying them needs four times the room
        // for analysis, not the same amount.
        assert_eq!(carrying, bare * 4, "a stem was not given room to be analysed");
    }

    /// Give a track a whole kit, named the way the renderer names one.
    fn give_stems(library: &mut Library, id: u32) {
        let track = library.get_mut(id).unwrap();
        let name = track.path.file_stem().unwrap().to_string_lossy().into_owned();
        track.stems.vocals = Some(PathBuf::from(format!("/stems/{name}-vocals.wav")));
        track.stems.drums = Some(PathBuf::from(format!("/stems/{name}-drums.wav")));
        track.stems.melody = Some(PathBuf::from(format!("/stems/{name}-melody.wav")));
    }

    /// A drive that has been written, with a row recorded for each track on it
    /// and — when it carries them — one for each stem that went on with it.
    fn written_drive(library: &Library, ids: &[u32], with_stems: bool) -> Drive {
        let mut next = 0u32;
        let mut row = || {
            next += 1;
            booth_cli::export::pdb::Track { id: next, ..Default::default() }
        };
        let mut written = Vec::new();
        for id in ids {
            let track = library.get(*id).unwrap();
            let mut parent = row();
            crate::returned::label(track, &mut parent);
            let mut stems = Vec::new();
            if with_stems {
                for (_, path) in track.stems.each() {
                    let Some(path) = path else { continue };
                    stems.push((path.clone(), row()));
                }
            }
            written.push(Written {
                id: *id,
                prep: fingerprint(track),
                row: Some(parent),
                stems,
                theirs: None,
                ..Default::default()
            });
        }
        Drive { skip_stems: !with_stems, written, ..drive_for(library, &[]) }
    }

    #[test]
    fn a_carried_track_brings_its_stem_rows_with_it() {
        let (mut library, ids) = library_with(2);
        for id in &ids {
            give_stems(&mut library, *id);
        }
        // The first track is on the drive with its kit; the second is new.
        let drive = written_drive(&library, &ids[..1], true);
        let carry = carry(&library, &drive, &plan(&library, &drive));

        assert_eq!(carry.carried, vec![ids[0]]);
        assert_eq!(carry.already.len(), 4, "the track and its three stems: {:?}", carry.already);

        // Not one of the four is decoded a second time.
        let first = library.get(ids[0]).unwrap();
        assert!(!carry.files.contains(&first.path), "the track was prepared again");
        for (part, path) in first.stems.each() {
            assert!(!carry.files.contains(path.unwrap()), "{part} was prepared again");
        }
        assert_eq!(carry.files.len(), 4, "only the new track and its kit: {:?}", carry.files);
    }

    #[test]
    fn a_track_written_again_takes_its_stems_with_it() {
        let (mut library, ids) = library_with(1);
        give_stems(&mut library, ids[0]);
        let drive = written_drive(&library, &ids, true);

        // A cue moves. A stem takes its cues from its parent, so a parent whose
        // prep changed is three stems whose analysis is now wrong — carrying
        // their rows would leave the drive describing a grid that is not there.
        library.get_mut(ids[0]).unwrap().cues.push(CueMark {
            letter: 1,
            time_ms: 32_000,
            label: "drop".into(),
            color: [0, 0, 0],
            loop_end_ms: None,
            yours: false,
        });

        let plan = plan(&library, &drive);
        assert_eq!(plan.update.len(), 1, "the track should read as changed");
        let carry = carry(&library, &drive, &plan);
        assert!(carry.already.is_empty(), "nothing can be carried: {:?}", carry.already);
        assert_eq!(carry.files.len(), 4, "the track and all three stems go again");
    }

    #[test]
    fn a_stem_the_kit_no_longer_names_is_not_carried() {
        let (mut library, ids) = library_with(1);
        give_stems(&mut library, ids[0]);
        let drive = written_drive(&library, &ids, true);

        // One part re-rendered to another format: the same sound, a different
        // file, and a row that now describes something not on the drive.
        let again = PathBuf::from("/stems/track0-vocals.mp3");
        library.get_mut(ids[0]).unwrap().stems.vocals = Some(again.clone());

        let carry = carry(&library, &drive, &plan(&library, &drive));
        assert_eq!(
            carry.already.len(),
            3,
            "the track and the two parts still named: {:?}",
            carry.already
        );
        assert_eq!(carry.files, vec![again], "only the re-rendered part is made again");
    }

    #[test]
    fn a_drive_that_no_longer_carries_stems_carries_none_of_their_rows() {
        let (mut library, ids) = library_with(1);
        give_stems(&mut library, ids[0]);
        let drive = Drive { skip_stems: true, ..written_drive(&library, &ids, true) };

        let carry = carry(&library, &drive, &plan(&library, &drive));
        assert_eq!(carry.already.len(), 1, "only the track's own row: {:?}", carry.already);
        assert!(carry.files.is_empty(), "{:?}", carry.files);
    }

    #[test]
    fn an_image_carries_nothing_and_prepares_everything() {
        let (mut library, ids) = library_with(1);
        give_stems(&mut library, ids[0]);
        let drive = Drive { is_image: true, ..written_drive(&library, &ids, true) };

        // An image is made from nothing every time: there is no previous volume
        // to add to, so a row recorded against one cannot be carried into it.
        let carry = carry(&library, &drive, &plan(&library, &drive));
        assert!(carry.already.is_empty() && carry.carried.is_empty());
        assert_eq!(carry.files.len(), 4);
    }

    #[test]
    fn a_collection_written_before_stem_rows_were_kept_makes_them_again() {
        let (mut library, ids) = library_with(1);
        give_stems(&mut library, ids[0]);
        let mut drive = written_drive(&library, &ids, true);
        // What an older build recorded: the track's row and nothing about its
        // stems. The track still carries; the stems are prepared afresh.
        drive.written[0].stems.clear();

        let kept = carry(&library, &drive, &plan(&library, &drive));
        assert_eq!(kept.already.len(), 1, "{:?}", kept.already);
        assert_eq!(kept.files.len(), 3, "its stems are made again: {:?}", kept.files);

        // And a stem row cannot be carried without its parent's, because the
        // parent is then what is being written again.
        drive.written[0].row = None;
        let rowless = carry(&library, &drive, &plan(&library, &drive));
        assert!(rowless.already.is_empty());
        assert_eq!(rowless.files.len(), 4);
    }

    #[test]
    fn a_record_from_an_older_build_reads_without_its_stems() {
        // The collection on disk is JSON, and one written before stems were
        // recorded has no such field. It has to load as a track with none
        // rather than fail the whole collection.
        let older = r#"{"id": 7, "prep": 12345, "row": null}"#;
        let written: Written = serde_json::from_str(older).expect("an older record should load");
        assert_eq!(written.id, 7);
        assert!(written.stems.is_empty());
    }

    #[test]
    fn a_clean_collection_passes_every_check() {
        let (library, _) = library_with(2);
        let drive = drive_for(&library, &[]);
        let plan = plan(&library, &drive);

        let checks = preflight(
            &library,
            &plan,
            Path::new("/tmp"),
            false,
            booth_cli::compat::Player::default(),
            None,
        );
        let worst = checks.iter().map(|c| c.level).max().unwrap();
        assert_eq!(worst, Level::Ok, "{checks:#?}");
    }

    #[test]
    fn the_things_that_fail_silently_in_a_booth_each_get_a_line() {
        let (mut library, ids) = library_with(4);
        library.get_mut(ids[0]).unwrap().float_samples = true;
        library.get_mut(ids[1]).unwrap().sample_rate = 192_000;
        library.get_mut(ids[2]).unwrap().has_grid = false;
        // A file nothing here decodes.
        library.get_mut(ids[3]).unwrap().format = "ape".into();

        let drive = drive_for(&library, &[]);
        let plan = plan(&library, &drive);
        let checks = preflight(
            &library,
            &plan,
            Path::new("/tmp"),
            false,
            booth_cli::compat::Player::default(),
            None,
        );
        let text = checks.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n");

        assert!(text.contains("float"), "{text}");
        assert!(text.contains("96 kHz"), "{text}");
        assert!(text.contains("beat grid"), "{text}");
        assert!(text.contains("nothing here decodes"), "{text}");
        assert_eq!(checks.iter().map(|c| c.level).max().unwrap(), Level::Bad);
    }

    #[test]
    fn a_file_fat32_cannot_hold_is_refused_before_the_write_rather_than_during_it() {
        use booth_cli::compat::Player;
        const FAT32_SAYS: &str = "which FAT32 cannot hold";
        // A recorded set as a 24-bit WAV: past the 4 GiB a FAT32 directory
        // entry can describe. On a FAT32 stick the copy fails after the
        // preparation; this is the line that saves the preparation.
        let (mut library, ids) = library_with(2);
        library.get_mut(ids[0]).unwrap().bytes = FAT32_FILE_LIMIT + 1;
        let drive = drive_for(&library, &[]);
        let plan = plan(&library, &drive);
        let said = |is_image: bool, formatted: Option<&str>| {
            preflight(&library, &plan, Path::new("/tmp"), is_image, Player::Cdj3000, formatted)
                .iter()
                // By what the check says rather than by "4 GB", which the
                // free-space line can say too: "64.4 GB free" did, on a CI
                // runner.
                .filter(|check| check.text.contains(FAT32_SAYS))
                .map(|check| format!("{:?} {}", check.level, check.text))
                .collect::<Vec<_>>()
                .join("\n")
        };

        // On a FAT32 stick, and in an image, which is always FAT32.
        let stick = said(false, Some("vfat"));
        assert!(stick.starts_with("Bad 1 files are 4 GB or larger"), "{stick}");
        assert!(stick.contains("exFAT"), "and say what would hold it: {stick}");
        assert_eq!(said(true, None), stick, "an image is FAT32 whatever the host is");

        // exFAT holds it, and a CDJ-3000 mounts exFAT: nothing to say.
        assert_eq!(said(false, Some("exfat")), "", "exFAT has no such ceiling");
        // A stick whose format is not known is not accused of one.
        assert_eq!(said(false, None), "");

        // The ceiling is the ceiling: a file one byte under it goes on.
        library.get_mut(ids[0]).unwrap().bytes = FAT32_FILE_LIMIT - 1;
        let smaller = super::plan(&library, &drive);
        let under =
            preflight(&library, &smaller, Path::new("/tmp"), false, Player::Cdj3000, Some("vfat"));
        assert!(under.iter().all(|check| !check.text.contains(FAT32_SAYS)), "{under:#?}");
    }

    #[test]
    fn a_long_path_is_predicted_with_the_writers_own_rule() {
        let (mut library, ids) = library_with(1);
        let track = library.get_mut(ids[0]).unwrap();
        // Long enough that /Contents/<artist>/<file> runs past what a player
        // will follow, even after the writer truncates the artist folder.
        track.artist = "A".repeat(200);
        track.path = PathBuf::from(format!("/music/{}.flac", "B".repeat(200)));

        let drive = drive_for(&library, &[]);
        let plan = plan(&library, &drive);
        let checks = preflight(
            &library,
            &plan,
            Path::new("/tmp"),
            false,
            booth_cli::compat::Player::default(),
            None,
        );
        assert!(
            checks.iter().any(|c| c.level == Level::Bad && c.text.contains("longer")),
            "{checks:#?}"
        );
    }

    #[test]
    fn an_image_is_sized_to_the_write_rather_than_checked_against_a_disk() {
        let (library, _) = library_with(2);
        let drive = drive_for(&library, &[]);
        let plan = plan(&library, &drive);

        let checks = preflight(
            &library,
            &plan,
            Path::new("/tmp/drive.img"),
            true,
            booth_cli::compat::Player::default(),
            None,
        );
        let space = checks.last().unwrap();
        assert_eq!(space.level, Level::Ok);
        assert!(space.text.contains("image will be created"), "{}", space.text);
    }

    #[test]
    fn a_write_that_will_not_fit_is_a_blocker() {
        let (mut library, ids) = library_with(2);
        for id in &ids {
            // Larger than any disk this will run on.
            library.get_mut(*id).unwrap().bytes = 900 * 1024 * 1024 * 1024;
        }
        let drive = drive_for(&library, &[]);
        let plan = plan(&library, &drive);

        let checks = preflight(
            &library,
            &plan,
            Path::new("."),
            false,
            booth_cli::compat::Player::default(),
            None,
        );
        let space = checks.last().unwrap();
        if free_space(Path::new(".")).is_some() {
            assert_eq!(space.level, Level::Bad, "{}", space.text);
            assert!(space.text.contains("only"), "{}", space.text);
        }
    }
}
