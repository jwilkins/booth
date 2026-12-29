//! Playing a recording from the best file there is of it.
//!
//! The collection often has one recording in several files, and they are not
//! all as good: a WAV beside the FLAC made from it, a 128 kbps MP3 beside a
//! 320, a FLAC somebody made from an MP3 beside a real one. This finds them by
//! their sound ([`booth_cli::recording`]), judges each by its sound
//! ([`booth_cli::quality`]), and offers to have the track play from the better
//! one.
//!
//! # What is offered
//!
//! Only what cannot make the collection worse. A smaller file is offered only
//! when its samples are the same to the last bit, so nothing is lost by it. A
//! better one is offered only when it is measurably better. Two files that
//! cannot be told apart are left alone.
//!
//! # What a swap does
//!
//! The track keeps its place, its names, its playlists and its cues, and takes
//! the other file. No file is renamed, moved or deleted: the old one stays
//! where it is until somebody sends it to the trash, and until then
//! [`undo`] puts everything back.
//!
//! An MP3 starts up to 50 ms later than what it was made from, which is a beat
//! grid audibly out. So the two are laid over each other first ([`align`]) and
//! everything placed in time moves with the sound.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use booth_cli::audio::{decode::decode_file, resample::resample, Audio};
use booth_cli::quality::{Low, Quality};
use booth_cli::recording::{Same, Summary, LENGTH_ROOM};
use serde::{Deserialize, Serialize};

use crate::library::{now, plural, Field, Library, Role, Side, StemKit, Track, Written};
use crate::links::Extra;
use crate::missing::{settle, Gap, Wanted};

/// What listening to a track's file found, and which file that was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Heard {
    /// The encoded audio that was listened to: a tag written since changes
    /// nothing here, and another file does.
    pub audio_hash: String,
    pub secs: f64,
    pub quality: Quality,
}

impl Track {
    /// How good its file is, where it has been listened to since it last
    /// changed.
    pub fn quality(&self) -> Option<&Quality> {
        let heard = self.heard.as_deref()?;
        (!self.audio_hash.is_empty() && heard.audio_hash == self.audio_hash)
            .then_some(&heard.quality)
    }

    /// Its bitrate: as measured, or else from its size and length, or 0.
    pub fn kbps(&self) -> u32 {
        match self.quality() {
            Some(quality) => quality.kbps,
            None if self.bitrate_kbps > 0 => self.bitrate_kbps,
            None if self.duration_secs > 0.0 => {
                (self.bytes as f64 * 8.0 / 1000.0 / self.duration_secs).round() as u32
            }
            None => 0,
        }
    }

    /// Why its file is a low-quality one, if it is. Before it has been
    /// listened to, only its bitrate can say so.
    pub fn low_quality(&self) -> Option<Low> {
        if self.role != Role::Track {
            return None;
        }
        match self.quality() {
            Some(quality) => quality.low(&self.format),
            // A stream has no file to be poor or to find a better one for.
            None => booth_cli::quality::low_by_bitrate(&self.format, self.kbps())
                .filter(|_| !self.path.to_str().is_some_and(crate::missing::is_stream)),
        }
    }

    /// What the Quality column says.
    pub fn quality_text(&self) -> String {
        let format = self.format.to_uppercase();
        match (self.quality_note(), self.low_quality()) {
            (Some(note), Some(Low::MadeFrom { .. } | Low::SampleRate { .. })) => {
                format!("{format}, {note}")
            }
            (Some(kbps), _) => format!("{kbps} {format}"),
            (None, _) => format,
        }
    }

    /// The same without the format, for beside something that names it. There
    /// is nothing to add about a lossless file that sounds like one.
    pub fn quality_note(&self) -> Option<String> {
        if let Some(low @ (Low::MadeFrom { .. } | Low::SampleRate { .. })) = self.low_quality() {
            return Some(low.short());
        }
        let lossless = match self.quality() {
            Some(quality) => quality.lossless,
            None => matches!(self.format.as_str(), "flac" | "wav" | "wave" | "aif" | "aiff"),
        };
        let kbps = booth_cli::quality::named_bitrate(self.kbps());
        (!lossless && kbps > 0).then(|| format!("{kbps} kbps"))
    }

    /// For putting files in order of quality: roughly the bitrate of the MP3
    /// each is as good as.
    pub fn quality_rank(&self) -> u32 {
        match self.quality() {
            Some(quality) if quality.lossless && quality.cutoff_hz.is_none() => 10_000,
            Some(quality) => quality.worth(),
            None => self.kbps(),
        }
    }
}

/// Where the summaries of what files sound like are kept. By their audio's
/// hash rather than by track, so that one is good for as long as the sound is.
fn folder() -> PathBuf {
    crate::library::data_dir().join("sounds")
}

/// Judge an already decoded file, and keep the summary of its sound for
/// [`find`].
pub fn hear(path: &Path, audio: &Audio) -> Result<Heard> {
    let audio_hash = booth_cli::hash::audio_sha256(path)?;
    keep(&folder().join(format!("{audio_hash}.json")), &Summary::of_audio(audio))?;
    Ok(Heard { audio_hash, secs: audio.duration_secs(), quality: Quality::of(path, audio) })
}

fn keep(at: &Path, what: &impl Serialize) -> Result<()> {
    std::fs::create_dir_all(at.parent().unwrap_or(at))?;
    // By way of another name, so that a crash leaves no half of one. Two
    // threads may be keeping the same sound out of two files.
    let temporary = at.with_extension(format!("{:?}.new", std::thread::current().id()));
    std::fs::write(&temporary, serde_json::to_string(what)?)
        .with_context(|| format!("writing {}", at.display()))?;
    std::fs::rename(&temporary, at).with_context(|| format!("writing {}", at.display()))
}

fn kept<T: serde::de::DeserializeOwned>(at: &Path) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(at).ok()?).ok()
}

/// One file, as [`find`] needs to know it.
#[derive(Clone, Debug)]
pub struct Copy {
    pub id: u32,
    pub path: PathBuf,
    pub bytes: u64,
    pub heard: Heard,
    /// Whether a player opens it.
    pub plays: bool,
}

/// The files that could be swapped: listened to, and this computer's own. A
/// drive's copy goes when the drive does. A levelled one is a file Booth made
/// at the level somebody asked for, and no other copy is at that level.
pub fn copies(library: &Library, library_path: &Path) -> Vec<Copy> {
    let volumes = crate::backup::volumes();
    library
        .tracks
        .iter()
        .filter(|track| track.role == Role::Track && track.levelled.is_none())
        .filter(|track| track.quality().is_some())
        .filter(|track| {
            track.path.starts_with(library_path) || !crate::backup::under_any(&track.path, &volumes)
        })
        .filter_map(|track| {
            Some(Copy {
                id: track.id,
                path: track.path.clone(),
                bytes: track.bytes,
                heard: *track.heard.clone()?,
                plays: track.incompatibility().is_none(),
            })
        })
        .collect()
}

/// Why the other file is worth having instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    /// The same samples in less room.
    Smaller,
    Better,
    /// The other file is not there, and this one is: a missing track joined to
    /// the copy of it the collection has. See [`join`].
    Missing,
    /// An extra copy of the same file, made another name for the one kept. See
    /// [`crate::links`].
    Linked,
}

/// How one file sits against another in time, and how loud the other is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Laid {
    /// How much later the sound comes in the new file.
    pub later_ms: f64,
    pub lufs: f64,
    pub peak_dbtp: f64,
}

/// One swap that could be made.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    /// The track whose file would go, and the file.
    pub from: (u32, PathBuf),
    /// The track whose file would stay, and the file.
    pub to: (u32, PathBuf),
    pub why: Why,
    /// Absent where the samples are the same: nothing moves.
    pub laid: Option<Laid>,
}

/// Every swap worth offering among these files, at most one for each file that
/// would go. `None` if stopped part-way.
pub fn find(mut copies: Vec<Copy>, stopped: &dyn Fn() -> bool) -> Option<Vec<Offer>> {
    copies.retain(|copy| copy.path.exists());
    copies.sort_by(|a, b| a.heard.secs.total_cmp(&b.heard.secs));

    let mut summaries: HashMap<&str, Option<Summary>> = HashMap::new();
    // For each file that could go, the files it could go for.
    let mut could: Vec<(usize, usize, Why)> = Vec::new();
    for (n, a) in copies.iter().enumerate() {
        if stopped() {
            return None;
        }
        let near = copies[n + 1..]
            .iter()
            .enumerate()
            .take_while(|(_, b)| b.heard.secs - a.heard.secs <= LENGTH_ROOM);
        for (after, b) in near {
            if a.heard.audio_hash == b.heard.audio_hash {
                // The same encoding: an ordinary duplicate, with nothing to
                // choose between.
                continue;
            }
            let (qa, qb) = (&a.heard.quality, &b.heard.quality);
            let lossless = qa.lossless && qb.lossless;
            if !lossless && !qa.better_than(qb) && !qb.better_than(qa) {
                continue;
            }
            for copy in [a, b] {
                summaries.entry(&copy.heard.audio_hash).or_insert_with(|| {
                    kept(&folder().join(format!("{}.json", copy.heard.audio_hash)))
                });
            }
            let sound = |copy: &Copy| summaries[copy.heard.audio_hash.as_str()].as_ref();
            let (Some(sa), Some(sb)) = (sound(a), sound(b)) else { continue };
            let (a_at, b_at) = (n, n + 1 + after);
            let (from, to, why) = match sa.same_as(sb) {
                Some(Same::Samples) if lossless && a.bytes > b.bytes => (a_at, b_at, Why::Smaller),
                Some(Same::Samples) if lossless && a.bytes < b.bytes => (b_at, a_at, Why::Smaller),
                Some(Same::Spectrum) if qa.better_than(qb) => (b_at, a_at, Why::Better),
                Some(Same::Spectrum) if qb.better_than(qa) => (a_at, b_at, Why::Better),
                _ => continue,
            };
            // A file no player opens is no improvement on one they all do.
            if copies[to].plays || !copies[from].plays {
                could.push((from, to, why));
            }
        }
    }

    let mut best: HashMap<usize, (usize, Why)> = HashMap::new();
    for (from, to, why) in could {
        let held = best.entry(from).or_insert((to, why));
        let (old, new) = (&copies[held.0], &copies[to]);
        let (qo, qn) = (&old.heard.quality, &new.heard.quality);
        if qn.better_than(qo) || (!qo.better_than(qn) && new.bytes < old.bytes) {
            *held = (to, why);
        }
    }
    let mut chosen: Vec<(usize, usize, Why)> = best
        .iter()
        // Onto a file that is itself to go would be two swaps for one. Its
        // turn comes when this is worked out again after the first.
        .filter(|(_, (to, _))| !best.contains_key(to))
        .map(|(from, (to, why))| (*from, *to, *why))
        .collect();
    chosen.sort_unstable_by_key(|(from, ..)| copies[*from].id);

    let mut offers = Vec::new();
    for (from, to, why) in chosen {
        if stopped() {
            return None;
        }
        let (from, to) = (&copies[from], &copies[to]);
        let laid = match why {
            Why::Smaller | Why::Missing | Why::Linked => None,
            Why::Better => match lay(from, to) {
                Ok(laid) => Some(laid),
                Err(e) => {
                    crate::info!(
                        "not offering {} for {}: {e:#}",
                        to.path.display(),
                        from.path.display()
                    );
                    continue;
                }
            },
        };
        offers.push(Offer {
            from: (from.id, from.path.clone()),
            to: (to.id, to.path.clone()),
            why,
            laid,
        });
    }
    Some(offers)
}

/// [`align`] for two files, kept so that it is done once for each pair.
fn lay(from: &Copy, to: &Copy) -> Result<Laid> {
    let short = |copy: &Copy| copy.heard.audio_hash.chars().take(24).collect::<String>();
    let at = folder().join(format!("{}-{}.laid", short(from), short(to)));
    // `None` in there is a pair that would not line up, which it still will not.
    let laid: Option<Laid> = match kept(&at) {
        Some(laid) => laid,
        None => {
            let (old, new) = (decode_file(&from.path)?, decode_file(&to.path)?);
            let laid = match align(&old, &new) {
                Some(later_ms) => {
                    let loudness = booth_cli::loudness::measure(&new)?;
                    Some(Laid {
                        later_ms,
                        lufs: loudness.integrated_lufs,
                        peak_dbtp: 20.0 * loudness.true_peak.max(1e-9).log10(),
                    })
                }
                None => None,
            };
            keep(&at, &laid)?;
            laid
        }
    };
    laid.context("they do not line up, so they are not the same recording throughout")
}

/// How much later the sound of `a` comes in `b`, in milliseconds.
///
/// Compared at five places through the track. They have to agree: a copy that
/// is early at the start and late at the end was played at another speed, and
/// no one shift would put its cues right. `None` then, and where too little of
/// it matches.
pub fn align(a: &Audio, b: &Audio) -> Option<f64> {
    /// Enough for a tenth of a millisecond, and nothing in it that a low
    /// bitrate throws away.
    const RATE: u32 = 11_025;
    const REACH: usize = RATE as usize * 15 / 100;
    const LOOK_SECS: f64 = 2.0;
    /// Two encodings of one recording came to 0.98 and more; see the test.
    const ALIKE: f64 = 0.9;
    const AGREE_MS: f64 = 1.0;

    let slice = |audio: &Audio, from: f64, secs: f64| -> Option<Vec<f32>> {
        let rate = f64::from(audio.sample_rate);
        let start = (from * rate).round() as usize;
        let end = start + (secs * rate).round() as usize;
        let mut mono = vec![0f32; end - start];
        for plane in &audio.planes {
            for (sum, sample) in mono.iter_mut().zip(plane.get(start..end)?) {
                *sum += sample;
            }
        }
        Some(resample(&mono, audio.sample_rate, RATE))
    };
    let reach_secs = REACH as f64 / f64::from(RATE);
    let secs = a.duration_secs().min(b.duration_secs());
    let look = LOOK_SECS.min(secs / 4.0);
    let mut found: Vec<f64> = Vec::new();
    for place in 1..=5 {
        let from = secs * f64::from(place) / 6.0;
        if from < reach_secs || from + look + reach_secs > secs {
            continue;
        }
        let (Some(piece), Some(around)) =
            (slice(a, from, look), slice(b, from - reach_secs, look + 2.0 * reach_secs))
        else {
            continue;
        };
        // Running totals, so that each place tried costs one pass and not two.
        let mut sums = vec![0f64];
        for sample in &around {
            sums.push(sums[sums.len() - 1] + f64::from(*sample).powi(2));
        }
        let own: f64 = piece.iter().map(|x| f64::from(*x).powi(2)).sum();
        // A quiet passage lines up with any other.
        if own / (piece.len().max(1) as f64) < 1e-6 {
            continue;
        }
        let best = around
            .windows(piece.len())
            .enumerate()
            .map(|(at, other)| {
                let dot: f32 = piece.iter().zip(other).map(|(x, y)| x * y).sum();
                let theirs = sums[at + piece.len()] - sums[at];
                (at, f64::from(dot) / (own * theirs).sqrt().max(1e-12))
            })
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((at, alike)) = best {
            if alike < ALIKE {
                return None;
            }
            found.push((at as f64 - REACH as f64) * 1000.0 / f64::from(RATE));
        }
    }
    if found.len() < 2 {
        return None;
    }
    found.sort_by(f64::total_cmp);
    (found[found.len() - 1] - found[0] <= AGREE_MS).then(|| found[found.len() / 2])
}

/// A swap that was made, with what it takes to unmake it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Done {
    pub at: u64,
    pub why: Why,
    /// The track that is left. The other's id is the other of the two below.
    pub kept: u32,
    /// Both tracks as they were.
    pub from: Track,
    pub to: Track,
    pub later_ms: f64,
    /// Where the track that went was in playlists: the list, its place, and
    /// whether the one that is left took that place.
    places: Vec<(String, usize, bool)>,
    /// What drives were recorded as holding of it.
    written: Vec<(PathBuf, Written)>,
    /// Stems cut from the old file, let go of because they no longer line up.
    pub stems: StemKit,
    /// Whether the old file has been sent to the trash since.
    #[serde(default)]
    pub trashed: bool,
    /// For two tracks joined into one: the track that was left, as the
    /// joining left it, which is how what has been changed since is told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<Box<Track>>,
    /// The streamed record that was joined, where it was one of those and
    /// never a track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wanted: Option<Box<Wanted>>,
}

impl Done {
    /// Whether the track that was left still plays from the file it was given.
    pub fn stands(&self, library: &Library) -> bool {
        library.get(self.kept).is_some_and(|track| match self.why {
            // Joined, perhaps, before anybody had taken its signature.
            Why::Missing if track.path == self.to.path => true,
            _ => !self.to.audio_hash.is_empty() && track.audio_hash == self.to.audio_hash,
        })
    }

    fn gone(&self) -> &Track {
        if self.kept == self.from.id {
            &self.to
        } else {
            &self.from
        }
    }
}

/// A shift smaller than this is not one anybody hears or a player stores.
const STILL_MS: f64 = 1.0;

/// Move everything placed in time.
fn shift(track: &mut Track, later_ms: f64) {
    if later_ms.abs() < STILL_MS {
        return;
    }
    let moved = |ms: &mut u32| *ms = (f64::from(*ms) + later_ms).round().max(0.0) as u32;
    track.beat_ms.iter_mut().chain(&mut track.beat_marks).for_each(moved);
    track.downbeat_ms.iter_mut().for_each(moved);
    for phrase in &mut track.phrases {
        moved(&mut phrase.start_ms);
        moved(&mut phrase.end_ms);
    }
    for cue in &mut track.cues {
        moved(&mut cue.time_ms);
        cue.loop_end_ms.iter_mut().for_each(moved);
    }
    for line in &mut track.lyrics {
        moved(&mut line.start_ms);
        moved(&mut line.end_ms);
    }
    track.refrains.iter_mut().flat_map(|refrain| &mut refrain.at).for_each(moved);
    for (start, end) in &mut track.sounds {
        moved(start);
        moved(end);
    }
}

/// Give a track another's file: what the file is, and nothing about the
/// record.
fn take_file(track: &mut Track, from: &Track) {
    track.path.clone_from(&from.path);
    track.format.clone_from(&from.format);
    track.bytes = from.bytes;
    track.file_hash.clone_from(&from.file_hash);
    track.audio_hash.clone_from(&from.audio_hash);
    track.bitrate_kbps = from.kbps();
    track.sample_rate = match from.quality() {
        Some(quality) => quality.sample_rate,
        None => from.sample_rate,
    };
    track.float_samples = from.float_samples;
    track.protected = from.protected;
    track.file_said.clone_from(&from.file_said);
    track.heard.clone_from(&from.heard);
    if from.duration_secs > 0.0 {
        track.duration_secs = from.duration_secs;
    }
}

/// Bring across what folding duplicates together leaves out: the words, the
/// remixer, the genre, and a grid or phrases that somebody settled.
///
/// `was` is the track that stays as it was before the folding, which is what
/// says whether it had any of its own.
fn carry(track: &mut Track, was: &Track, goes: &Track) {
    if track.remixer.trim().is_empty() {
        track.remixer.clone_from(&goes.remixer);
    }
    // One somebody chose beats one that was heard or read.
    let chosen = goes.genre_chosen && !was.genre_chosen;
    if !goes.genre.trim().is_empty() && (was.genre.trim().is_empty() || chosen) {
        track.genre.clone_from(&goes.genre);
        track.genre_confidence = goes.genre_confidence;
        track.genre_chosen = goes.genre_chosen;
    }
    let by_hand = |t: &Track| t.words_from == crate::library::WordsFrom::ByHand;
    if !goes.lyrics.is_empty() && (was.lyrics.is_empty() || (by_hand(goes) && !by_hand(was))) {
        track.lyrics.clone_from(&goes.lyrics);
        track.refrains.clone_from(&goes.refrains);
        track.sounds.clone_from(&goes.sounds);
        track.lyrics_aligned = goes.lyrics_aligned;
        track.words_from = goes.words_from;
        track.heard_surely = goes.heard_surely;
        track.language.clone_from(&goes.language);
        track.instrumental = goes.instrumental;
    }
    // Set on a beat by hand, or brought from rekordbox.
    let settled = |t: &Track| {
        t.has_grid && (t.from_rekordbox.grid || t.downbeat_ms.is_some() || !t.beat_marks.is_empty())
    };
    if goes.has_grid && (!was.has_grid || (settled(goes) && !settled(was))) {
        track.bpm = goes.bpm;
        track.has_grid = true;
        track.grid_confidence = goes.grid_confidence;
        track.beats = goes.beats;
        track.beat_ms.clone_from(&goes.beat_ms);
        track.downbeat_ms = goes.downbeat_ms;
        track.beat_marks.clone_from(&goes.beat_marks);
        track.tempo_octave.clone_from(&goes.tempo_octave);
        track.from_rekordbox.grid = goes.from_rekordbox.grid;
    }
    let theirs = goes.from_rekordbox.phrases && !was.from_rekordbox.phrases;
    if !goes.phrases.is_empty() && (was.phrases.is_empty() || theirs) {
        track.phrases.clone_from(&goes.phrases);
        track.from_rekordbox.phrases = goes.from_rekordbox.phrases;
    }
    if track.cues == goes.cues {
        track.from_rekordbox.cues |= goes.from_rekordbox.cues;
    }
}

/// Make a swap in the collection. No file is touched.
///
/// The track that knows the most about the record is the one that stays, as
/// it is for any duplicate, with what only the other knew folded in and the
/// better file under it.
pub fn swap(library: &mut Library, library_path: &Path, offer: &Offer) -> Result<Done> {
    let find =
        |(id, path): &(u32, PathBuf)| library.get(*id).filter(|track| track.path == *path).cloned();
    // Between the offer and the answer either may have been removed, or
    // given another file by another swap.
    let (Some(from), Some(to)) = (find(&offer.from), find(&offer.to)) else {
        bail!("{} has changed since", offer.from.1.display());
    };
    if !to.path.exists() {
        bail!("{} is not there", to.path.display());
    }
    let kept = library.pick_keeper(&[from.id, to.id], library_path);
    Ok(fold(library, offer, (from, to), kept, HashMap::new()))
}

/// The swapping itself, once it is known which of the two tracks stays and
/// what somebody has said where they disagree.
fn fold(
    library: &mut Library,
    offer: &Offer,
    (from, to): (Track, Track),
    kept: u32,
    mut picks: HashMap<Field, Side>,
) -> Done {
    let gone = if kept == from.id { to.id } else { from.id };
    let later_ms = offer.laid.map_or(0.0, |laid| laid.later_ms);

    let places = library
        .playlists
        .iter()
        .flat_map(|list| {
            let stands_in = !list.tracks.contains(&kept);
            let at = list.tracks.iter().position(|id| *id == gone)?;
            Some((list.name.clone(), at, stands_in))
        })
        .collect();
    let written = library
        .drives
        .iter()
        .flat_map(|drive| {
            let of_it = drive.written.iter().filter(|written| written.id == gone);
            of_it.map(|written| (drive.path.clone(), written.clone()))
        })
        .collect();

    // Both on the new file's clock before either takes anything from the other.
    if let Some(track) = library.get_mut(from.id) {
        shift(track, later_ms);
    }
    let mut stems = StemKit::default();
    if later_ms.abs() >= STILL_MS {
        if let Some(track) = library.get_mut(from.id) {
            stems = std::mem::take(&mut track.stems);
        }
    }
    // Cues somebody set beat cues that this program placed, whichever track
    // they are on.
    let yours =
        |id: u32| library.get(id).is_some_and(|track| track.cues.iter().any(|cue| cue.yours));
    if yours(gone) && !yours(kept) {
        picks.entry(Field::Cues).or_insert(Side::Other);
    }
    let (stays, goes) = (library.get(kept).cloned(), library.get(gone).cloned());
    library.merge_copy(kept, gone, &picks);
    if let (Some(track), Some(was), Some(goes)) = (library.get_mut(kept), stays, goes) {
        carry(track, &was, &goes);
    }
    library.remove(gone);
    if let Some(track) = library.get_mut(kept) {
        take_file(track, &to);
        if let Some(laid) = offer.laid {
            track.loudness_lufs = Some(laid.lufs);
            track.peak_dbtp = Some(laid.peak_dbtp);
        }
        track.edited = Some(now());
    }
    // A drive holding the poorer file is to be given the better one, which
    // nothing it goes by would say: the cues and the names are the same.
    if offer.why == Why::Better {
        written_again(library, kept);
    }
    Done {
        at: now(),
        why: offer.why,
        kept,
        from,
        to,
        later_ms,
        places,
        written,
        stems,
        trashed: false,
        after: None,
        wanted: None,
    }
}

/// Make one track of two whose files have been made one, with what both knew.
///
/// `tags` is what the track is to be tagged, where somebody has said. The two
/// paths are the same file now, so the track goes by the better of them: the
/// one in the library folder, or else the one no copier numbered.
pub fn link(
    library: &mut Library,
    library_path: &Path,
    extra: &Extra,
    tags: Option<&[String]>,
) -> Result<Done> {
    let find =
        |(id, path): &(u32, PathBuf)| library.get(*id).filter(|track| track.path == *path).cloned();
    let (Some(from), Some(to)) = (find(&extra.copy), find(&extra.kept)) else {
        bail!("{} has changed since", extra.copy.1.display());
    };
    let kept = to.id;
    let picks = extra.picks.iter().copied().collect();
    let offer =
        Offer { from: extra.copy.clone(), to: extra.kept.clone(), why: Why::Linked, laid: None };
    let mut done = fold(library, &offer, (from, to), kept, picks);
    if let Some(track) = library.get_mut(kept) {
        if let Some(tags) = tags {
            track.tags = tags.to_vec();
        }
        let good = |path: &Path| {
            (
                path.starts_with(library_path),
                crate::library::name_without_copy_number(path).is_none(),
            )
        };
        if good(&extra.copy.1) > good(&track.path) {
            track.path.clone_from(&extra.copy.1);
        }
    }
    done.after = library.get(kept).cloned().map(Box::new);
    Ok(done)
}

/// Join a missing track to the track that plays from a copy of its file: one
/// track, with what both knew, where there would be two of one file.
pub fn join(library: &mut Library, library_path: &Path, missing: u32, here: u32) -> Result<Done> {
    let path = |id: u32| library.get(id).map(|t| t.path.clone()).context("it has been removed");
    let offer = Offer {
        from: (missing, path(missing)?),
        to: (here, path(here)?),
        why: Why::Missing,
        laid: None,
    };
    let mut done = swap(library, library_path, &offer)?;
    done.after = library.get(done.kept).cloned().map(Box::new);
    Ok(done)
}

/// The same for a record that was only ever streamed, or is in a cloud: its
/// place in [`Library::wanted`], and the track that plays from a file of it.
pub fn join_wanted(library: &mut Library, at: usize, here: u32) -> Result<Done> {
    let to = library.get(here).context("it has been removed")?.clone();
    let wanted = library.wanted.get(at).context("it has been found already")?.clone();
    if !to.path.exists() {
        bail!("{} is not there", to.path.display());
    }
    let lists: HashMap<String, bool> =
        library.playlists.iter().map(|l| (l.name.clone(), l.tracks.contains(&here))).collect();
    settle(library, Gap::Wanted(at), &to.path);
    let joined = library.playlists.iter().filter(|l| l.tracks.contains(&here));
    // Each list it is new in, and whether the list was there.
    let places = joined
        .filter(|l| lists.get(&l.name) != Some(&true))
        .map(|l| (l.name.clone(), 0, lists.contains_key(&l.name)))
        .collect();
    let mut from = Track::placeholder(0);
    from.path = PathBuf::from(&wanted.was);
    (from.artist, from.title) = (wanted.artist.clone(), wanted.title.clone());
    Ok(Done {
        at: now(),
        why: Why::Missing,
        kept: here,
        from,
        to,
        later_ms: 0.0,
        places,
        written: Vec::new(),
        stems: StemKit::default(),
        trashed: false,
        after: library.get(here).cloned().map(Box::new),
        wanted: Some(Box::new(wanted)),
    })
}

/// Whether both of two tracks have cues somebody set, and not the same ones:
/// joining them keeps one set, and which is for a person to say.
pub fn cues_differ(a: &Track, b: &Track) -> bool {
    let places = |t: &Track| -> Vec<_> {
        t.cues.iter().map(|c| (c.letter, c.time_ms, c.loop_end_ms, c.label.clone())).collect()
    };
    let yours = |t: &Track| t.cues.iter().any(|cue| cue.yours);
    yours(a) && yours(b) && places(a) != places(b)
}

/// The track as it was before a joining, but for whatever has been changed
/// since, field by field.
fn before_joining(now: &Track, after: &Track, before: &Track) -> Result<Track> {
    use serde_json::Value;
    // A number read back from the file it was kept in can be out in its last
    // digit.
    let same = |a: Option<&Value>, b: Option<&Value>| match (a, b) {
        (Some(Value::Number(a)), Some(Value::Number(b))) => {
            let (a, b) = (a.as_f64().unwrap_or(0.0), b.as_f64().unwrap_or(0.0));
            (a - b).abs() <= 1e-6 * a.abs().max(b.abs())
        }
        (a, b) => a == b,
    };
    let fields = |track: &Track| match serde_json::to_value(track) {
        Ok(Value::Object(fields)) => Ok(fields),
        Ok(_) => bail!("a track is not a set of fields"),
        Err(e) => Err(e.into()),
    };
    let (mut is, after, was) = (fields(now)?, fields(after)?, fields(before)?);
    let names: std::collections::BTreeSet<&String> = after.keys().chain(was.keys()).collect();
    for name in names {
        if !same(is.get(name), after.get(name)) {
            continue;
        }
        match was.get(name) {
            Some(value) => is.insert(name.clone(), value.clone()),
            None => is.remove(name),
        };
    }
    Ok(serde_json::from_value(Value::Object(is))?)
}

/// Have the next sync write this track to every drive that carries it.
fn written_again(library: &mut Library, id: u32) {
    for written in library.drives.iter_mut().flat_map(|drive| &mut drive.written) {
        if written.id == id {
            written.prep = 0;
        }
    }
}

/// Whether the collection is still as a swap left it, so far as undoing it goes.
pub fn can_undo(library: &Library, done: &Done) -> Result<()> {
    let track = library.get(done.kept).context("the track has been removed since")?;
    if !done.stands(library) {
        bail!("the track has been given another file since");
    }
    if library.get(done.gone().id).is_some() {
        bail!("the other track is in the collection already");
    }
    // The track is to go back to the name it had, which has to be there.
    if done.why == Why::Linked && track.path == done.from.path && !done.to.path.exists() {
        bail!("{} is not there", done.to.path.display());
    }
    Ok(())
}

/// Take a swap back: the track plays from the file it had, and the one it was
/// swapped for is a track of its own again.
///
/// What has been done to the track since stays done. A cue set after the swap
/// moves back with the sound rather than going.
///
/// For a linked copy the file itself has to have been put back first: see
/// [`crate::links::restore`].
pub fn undo(library: &mut Library, done: &Done) -> Result<()> {
    can_undo(library, done)?;
    let now_at = library.get(done.kept).context("the track has been removed since")?;
    // One that was missing goes back to being missing.
    if done.why != Why::Missing && !done.from.path.exists() {
        bail!("{} is not there", done.from.path.display());
    }
    let gone = done.gone().clone();
    let restored = match &done.after {
        Some(after) => {
            let before = if done.kept == done.from.id { &done.from } else { &done.to };
            Some(before_joining(now_at, after, before)?)
        }
        None => None,
    };
    if let (Some(wanted), Some(restored)) = (&done.wanted, &restored) {
        if let Some(track) = library.get_mut(done.kept) {
            *track = restored.clone();
        }
        for (name, _, was_there) in &done.places {
            if let Some(list) = library.playlists.iter_mut().find(|list| list.name == *name) {
                list.tracks.retain(|id| *id != done.kept);
            }
            library.playlists.retain(|l| *was_there || l.name != *name || !l.tracks.is_empty());
        }
        library.wanted.push(*wanted.clone());
        return Ok(());
    }
    let Some(track) = library.get_mut(done.kept) else { return Ok(()) };
    // Where the one left was the better file's own track, it keeps that file,
    // and what it was given is already on that file's clock.
    if let Some(restored) = restored {
        *track = restored;
    } else if done.kept == done.from.id {
        // What has not been touched since goes back to exactly what it was,
        // which a second shift would not do for what the first one stopped at
        // the start of the track.
        let mut moved = done.from.clone();
        shift(&mut moved, done.later_ms);
        let left = track.clone();
        shift(track, -done.later_ms);
        macro_rules! as_it_was {
            ($($field:ident)*) => {$(
                if left.$field == moved.$field {
                    track.$field.clone_from(&done.from.$field);
                }
            )*};
        }
        as_it_was!(beat_ms beat_marks downbeat_ms phrases cues lyrics refrains sounds);
        take_file(track, &done.from);
        track.loudness_lufs = done.from.loudness_lufs;
        track.peak_dbtp = done.from.peak_dbtp;
        if track.stems.is_empty() {
            track.stems = done.stems.clone();
        }
        track.edited = Some(now());
    }

    // Imported again meanwhile, by its file: the one with the work on it is
    // the one that was here.
    let again: Vec<u32> =
        library.tracks.iter().filter(|t| t.path == gone.path).map(|t| t.id).collect();
    again.into_iter().for_each(|id| library.remove(id));
    let (id, at) = (gone.id, library.tracks.partition_point(|t| t.id < gone.id));
    library.tracks.insert(at, gone);
    for (name, at, stood_in) in &done.places {
        let Some(list) = library.playlists.iter_mut().find(|list| list.name == *name) else {
            continue;
        };
        match list.tracks.iter().position(|t| *t == done.kept).filter(|_| *stood_in) {
            Some(at) => list.tracks[at] = id,
            None if *stood_in => {}
            None => list.tracks.insert((*at).min(list.tracks.len()), id),
        }
    }
    for (path, written) in &done.written {
        if let Some(drive) = library.drives.iter_mut().find(|drive| drive.path == *path) {
            drive.written.push(written.clone());
        }
    }
    if done.why == Why::Better {
        written_again(library, done.kept);
    }
    Ok(())
}

/// How many swaps can be taken back. Picked by reasoning: a whole collection's
/// WAVs in one go, and a file of a few megabytes.
const MOST: usize = 2_000;

/// Where the swaps made are kept, for the collection at `library`.
pub fn file(library: &Path) -> PathBuf {
    library.with_file_name("swaps.json")
}

pub fn read(at: &Path) -> Result<Vec<Done>> {
    let text = match std::fs::read_to_string(at) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        read => read.with_context(|| format!("reading {}", at.display()))?,
    };
    serde_json::from_str(&text).with_context(|| format!("reading {}", at.display()))
}

pub fn write(at: &Path, done: &mut Vec<Done>) -> Result<()> {
    // Never a linked copy: what was in its file and nowhere else is only kept
    // for as long as this says whose it is.
    let mut over = done.len().saturating_sub(MOST);
    done.retain(|one| {
        let goes = over > 0 && one.why != Why::Linked;
        over -= usize::from(goes);
        !goes
    });
    keep(at, done)
}

/// The files swaps have left behind that nothing plays from: what can go to
/// the trash. Only where the file that replaced it is there.
pub fn left_behind<'a>(library: &Library, done: &'a [Done]) -> Vec<&'a Done> {
    done.iter()
        // A missing track's file was never left behind by anybody. It may be
        // on a drive that is plugged in again, and is that drive's.
        // And a linked copy's is the very file the track plays.
        .filter(|done| !done.trashed && !matches!(done.why, Why::Missing | Why::Linked))
        .filter(|done| {
            done.stands(library) && library.get(done.kept).is_some_and(|t| t.path.exists())
        })
        .filter(|done| {
            done.from.path.exists() && !library.tracks.iter().any(|t| t.path == done.from.path)
        })
        .collect()
}

/// What the offer comes to, for its row.
pub fn describe(offer: &Offer, from: &Track, to: &Track) -> String {
    match offer.why {
        Why::Smaller => format!(
            "the same sound to the last bit, {} smaller",
            crate::sync::bytes(from.bytes.saturating_sub(to.bytes))
        ),
        Why::Better => match from.low_quality() {
            Some(low @ Low::MadeFrom { .. }) => {
                format!("better: the old file {}", low.short())
            }
            _ => format!("better: {} instead of {}", to.quality_text(), from.quality_text()),
        },
        Why::Missing => "the file it had is missing".to_string(),
        Why::Linked => "another copy of the same file".to_string(),
    }
}

/// "3 files", for the buttons.
pub fn files(n: usize) -> String {
    plural(n, "file")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{CueMark, Phrase};
    use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};

    const RATE: usize = 44_100;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let at = std::env::temp_dir().join(format!("booth-swap-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&at);
            std::fs::create_dir_all(&at).unwrap();
            Self(at)
        }

        /// Write a file and add it to the collection, listened to.
        fn add(&self, library: &mut Library, name: &str, audio: &Audio, kbps: u32) -> u32 {
            let at = self.0.join(name);
            let opts = EncodeOptions { mp3_bitrate: kbps, ..Default::default() };
            write_file(&at, audio, Codec::from_path(&at).unwrap(), &opts).unwrap();
            let id = library.add(&at);
            let heard = hear(&at, &decode_file(&at).unwrap()).unwrap();
            let track = library.get_mut(id).unwrap();
            track.format = at.extension().unwrap().to_string_lossy().into();
            track.bytes = std::fs::metadata(&at).unwrap().len();
            track.audio_hash.clone_from(&heard.audio_hash);
            track.duration_secs = heard.secs;
            track.heard = Some(Box::new(heard));
            id
        }

        fn offers(&self, library: &Library) -> Vec<Offer> {
            find(copies(library, &self.0), &|| false).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Drums, a tune that never repeats, and hiss up to the top.
    fn music(seed: u32, secs: usize) -> Audio {
        let mut noise = 0x1234_5678u32 ^ seed;
        let plane: Vec<f32> = (0..RATE * secs)
            .map(|i| {
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let hiss = noise as f32 / u32::MAX as f32 * 2.0 - 1.0;
                let t = i as f32 / RATE as f32;
                let into = (t * 2.0).fract();
                let beat = (t * 2.0) as u32;
                let note = 110.0 * 2f32.powf(((beat * 7 + seed * 5) % 24) as f32 / 12.0);
                let tone = |hertz: f32| (std::f32::consts::TAU * hertz * t).sin();
                0.4 * (-14.0 * into).exp() * tone(55.0)
                    + 0.15 * (tone(note) + 0.5 * tone(note * 3.0))
                    + hiss * (0.02 + 0.1 * (-40.0 * (into - 0.5).abs()).exp())
            })
            .collect();
        Audio::new(RATE as u32, vec![plane.clone(), plane]).unwrap()
    }

    fn later(audio: &Audio, frames: usize) -> Audio {
        let planes =
            audio.planes.iter().map(|plane| [vec![0.0; frames], plane.clone()].concat()).collect();
        Audio::new(audio.sample_rate, planes).unwrap()
    }

    #[test]
    fn a_file_is_laid_over_another_to_the_millisecond() {
        let audio = music(1, 9);
        let found = align(&audio, &later(&audio, 1_323)).unwrap();
        assert!((found - 30.0).abs() < 0.2, "{found}");
        let found = align(&later(&audio, 441), &audio).unwrap();
        assert!((found + 10.0).abs() < 0.2, "{found}");
        assert_eq!(align(&audio, &music(2, 9)), None, "another tune over the same drums");
    }

    #[test]
    fn a_copy_that_runs_at_another_speed_does_not_line_up() {
        // Half a percent, which at 9 seconds is 45 ms by the end.
        let audio = music(1, 9);
        let fast = |plane: &Vec<f32>| -> Vec<f32> {
            (0..(plane.len() as f64 / 1.005) as usize)
                .map(|i| plane[(i as f64 * 1.005) as usize])
                .collect()
        };
        let fast = Audio::new(RATE as u32, audio.planes.iter().map(fast).collect()).unwrap();
        assert_eq!(align(&audio, &fast), None);
    }

    #[test]
    fn a_wav_is_offered_its_flac_and_an_mp3_a_better_one_and_nothing_the_other_way() {
        let folder = Folder::new("offers");
        let mut library = Library::new();
        let audio = music(3, 9);
        let wav = folder.add(&mut library, "a.wav", &audio, 0);
        let flac = folder.add(&mut library, "a.flac", &audio, 0);
        let poor = folder.add(&mut library, "a.mp3", &audio, 128);
        // As big as the real one, and made from the 128.
        let from_it = decode_file(&folder.0.join("a.mp3")).unwrap();
        let fake = folder.add(&mut library, "fake.flac", &from_it, 0);
        // Another record of the same length.
        folder.add(&mut library, "other.wav", &music(4, 9), 0);

        let offers = folder.offers(&library);
        let said: Vec<_> = offers.iter().map(|o| (o.from.0, o.to.0, o.why)).collect();
        assert_eq!(
            said,
            [(wav, flac, Why::Smaller), (poor, flac, Why::Better), (fake, flac, Why::Better)]
        );
        assert_eq!(offers[0].laid, None, "the same samples have nothing to line up");

        // With only the 128 and what was made from it, there is nothing to
        // gain either way.
        library.tracks.retain(|t| [poor, fake].contains(&t.id));
        assert_eq!(folder.offers(&library), []);
    }

    #[test]
    fn a_fake_flac_is_offered_a_real_320() {
        let folder = Folder::new("fake");
        let mut library = Library::new();
        let audio = music(5, 9);
        folder.add(&mut library, "poor.mp3", &audio, 128);
        let from_it = decode_file(&folder.0.join("poor.mp3")).unwrap();
        let fake = folder.add(&mut library, "fake.flac", &from_it, 0);
        let good = folder.add(&mut library, "good.mp3", &audio, 320);
        let offers = folder.offers(&library);
        assert!(offers.iter().any(|o| (o.from.0, o.to.0) == (fake, good)), "{offers:?}");
        assert!(offers.iter().all(|o| o.to.0 == good), "{offers:?}");
    }

    /// The MP3 is the one with the work on it, and the FLAC a bare file.
    fn prepared(folder: &Folder) -> (Library, u32, u32, Offer) {
        let mut library = Library::new();
        let audio = music(6, 3);
        let mp3 = folder.add(&mut library, "a.mp3", &audio, 128);
        let flac = folder.add(&mut library, "a.flac", &audio, 0);
        let track = library.get_mut(mp3).unwrap();
        (track.artist, track.title) = ("Batu".into(), "Reez".into());
        track.tags = vec!["peak".into()];
        track.downbeat_ms = Some(1_000);
        track.beat_marks = vec![2_000];
        track.phrases = vec![Phrase { start_ms: 0, end_ms: 8_000, kind: "intro".into() }];
        track.cues = vec![CueMark {
            letter: 1,
            time_ms: 4_000,
            label: "in".into(),
            color: [1, 2, 3],
            loop_end_ms: Some(6_000),
            yours: true,
        }];
        track.stems.vocals = Some("/stems/a-vocals.flac".into());
        for name in ["one", "two"] {
            library.add_playlist(name, "").unwrap();
        }
        library.playlists[0].tracks = vec![flac];
        library.playlists[1].tracks = vec![flac, mp3];
        library.drives.push(crate::library::Drive {
            path: "/media/usb".into(),
            written: vec![Written { id: mp3, prep: 9, ..Default::default() }],
            ..Default::default()
        });
        let offer = Offer {
            from: (mp3, folder.0.join("a.mp3")),
            to: (flac, folder.0.join("a.flac")),
            why: Why::Better,
            laid: Some(Laid { later_ms: -25.0, lufs: -9.0, peak_dbtp: -1.0 }),
        };
        (library, mp3, flac, offer)
    }

    #[test]
    fn a_swap_keeps_the_track_and_its_work_and_moves_the_cues_with_the_sound() {
        let folder = Folder::new("swap");
        let (mut library, mp3, flac, offer) = prepared(&folder);
        let done = swap(&mut library, &folder.0, &offer).unwrap();
        assert_eq!(done.kept, mp3);
        assert!(library.get(flac).is_none());
        let track = library.get(mp3).unwrap();
        assert_eq!((track.path.as_path(), track.format.as_str()), (offer.to.1.as_path(), "flac"));
        assert_eq!((track.artist.as_str(), track.low_quality()), ("Batu", None));
        assert_eq!((track.cues[0].time_ms, track.cues[0].loop_end_ms), (3_975, Some(5_975)));
        assert_eq!((track.downbeat_ms, track.beat_marks[0]), (Some(975), 1_975));
        assert_eq!((track.phrases[0].start_ms, track.phrases[0].end_ms), (0, 7_975));
        assert!(track.stems.is_empty(), "stems 25 ms out of step were kept");
        assert_eq!(library.playlists[0].tracks, [mp3]);
        assert_eq!(library.playlists[1].tracks, [mp3]);
        assert_eq!(library.drives[0].written[0].prep, 0, "the drive keeps the poor file");
        assert!(offer.from.1.exists() && offer.to.1.exists(), "a swap touched a file");
    }

    #[test]
    fn a_swap_taken_back_leaves_everything_as_it_was_but_for_what_was_done_since() {
        let folder = Folder::new("undo");
        let (mut library, mp3, flac, offer) = prepared(&folder);
        let before = library.clone();
        let done = swap(&mut library, &folder.0, &offer).unwrap();
        // Through the file it is kept in, and with a cue set in between.
        let at = folder.0.join("swaps.json");
        write(&at, &mut vec![done]).unwrap();
        let done = read(&at).unwrap().remove(0);
        let mut later = library.get(mp3).unwrap().cues[0].clone();
        (later.letter, later.time_ms, later.loop_end_ms) = (2, 9_975, None);
        library.get_mut(mp3).unwrap().cues.push(later);

        undo(&mut library, &done).unwrap();
        let track = library.get_mut(mp3).unwrap();
        assert_eq!(track.cues.pop().unwrap().time_ms, 10_000);
        // Two things differ and should: when it was last changed, and that the
        // drive is to be given the file again.
        track.edited = None;
        library.drives[0].written[0].prep = 9;
        // The file keeps a length to one digit fewer than it was measured to.
        let text = serde_json::to_string(&before).unwrap();
        let mut before: Library = serde_json::from_str(&text).unwrap();
        // Measured bitrate stands in for one nobody had worked out.
        before.get_mut(mp3).unwrap().bitrate_kbps = before.get(mp3).unwrap().kbps();
        before.get_mut(mp3).unwrap().sample_rate = 44_100;
        assert_eq!(library.get(mp3), before.get(mp3));
        assert_eq!(library.get(flac), before.get(flac));
        assert_eq!(library.playlists, before.playlists);
        assert_eq!(library.drives, before.drives);
    }

    /// A missing track with prep and a playlist, and a track with the file.
    fn missing_and_here(folder: &Folder) -> (Library, u32, u32) {
        let mut library = Library::new();
        let gone = library.add(Path::new("/Volumes/AWAY/a.mp3"));
        let at = folder.0.join("a.mp3");
        std::fs::write(&at, b"the file").unwrap();
        let here = library.add(&at);
        let track = library.get_mut(gone).unwrap();
        (track.artist, track.tags) = ("Batu".into(), vec!["peak".into()]);
        (track.play_count, track.audio_hash) = (3, "same".into());
        track.cues = vec![CueMark {
            letter: 1,
            time_ms: 4_000,
            label: "in".into(),
            color: [1, 2, 3],
            loop_end_ms: None,
            yours: true,
        }];
        let track = library.get_mut(here).unwrap();
        (track.play_count, track.audio_hash) = (2, "same".into());
        library.add_playlist("one", "").unwrap();
        library.playlists[0].tracks = vec![gone];
        (library, gone, here)
    }

    #[test]
    fn a_missing_track_joined_to_the_one_with_its_file_is_one_track_and_can_be_two_again() {
        // Whichever of the two knows more, and so is the one left.
        for more_known in [false, true] {
            let folder = Folder::new(&format!("join-{more_known}"));
            let (mut library, gone, here) = missing_and_here(&folder);
            if more_known {
                let track = library.get_mut(here).unwrap();
                (track.artist, track.album) = ("Batu".into(), "X".into());
                (track.year, track.analyzed, track.bpm) = (Some(2016), true, 131.7);
                track.tags = vec!["a".into(), "b".into(), "c".into()];
            }
            let before = library.clone();
            let done = join(&mut library, &folder.0, gone, here).unwrap();
            assert_eq!(done.kept, if more_known { here } else { gone });
            assert_eq!(library.tracks.len(), 1);
            let track = &library.tracks[0];
            assert_eq!(track.path, folder.0.join("a.mp3"));
            assert_eq!((track.play_count, track.cues.len()), (5, 1));
            assert!(track.tags.contains(&"peak".to_string()));
            assert_eq!(library.playlists[0].tracks, [done.kept]);

            // Its drive is not something to throw files off.
            assert!(left_behind(&library, std::slice::from_ref(&done)).is_empty());

            let at = folder.0.join("swaps.json");
            write(&at, &mut vec![done]).unwrap();
            let done = read(&at).unwrap().remove(0);
            library.get_mut(done.kept).unwrap().words_decided = vec!["since".into()];
            undo(&mut library, &done).unwrap();
            let track = library.get_mut(done.kept).unwrap();
            assert_eq!(track.words_decided, ["since"], "what was done since stays");
            track.words_decided.clear();
            assert_eq!(library.tracks, before.tracks);
            assert_eq!(library.playlists, before.playlists);
        }
    }

    #[test]
    fn a_streamed_record_joined_to_a_track_can_be_a_streamed_record_again() {
        let folder = Folder::new("join-wanted");
        let (mut library, _, here) = missing_and_here(&folder);
        library.wanted.push(Wanted {
            artist: "Batu".into(),
            title: "Marius".into(),
            was: "tidal:tracks:1".into(),
            tags: vec!["warmup".into()],
            playlists: vec![("".into(), "one".into()), ("".into(), "new".into())],
            ..Default::default()
        });
        let before = library.clone();
        let done = join_wanted(&mut library, 0, here).unwrap();
        assert!(library.wanted.is_empty());
        assert_eq!(library.get(here).unwrap().tags, ["warmup"]);
        assert_eq!(library.playlists.len(), 2);
        undo(&mut library, &done).unwrap();
        assert_eq!(library.wanted, before.wanted);
        assert_eq!(library.tracks, before.tracks);
        assert_eq!(library.playlists, before.playlists);
    }

    #[test]
    fn cues_set_by_hand_on_the_poorer_file_are_kept_when_the_better_ones_track_stays() {
        let folder = Folder::new("cues");
        let (mut library, mp3, flac, offer) = prepared(&folder);
        // The FLAC knows more, and its cues are only this program's.
        let placed = CueMark {
            yours: false,
            label: "ours".into(),
            ..library.get(mp3).unwrap().cues[0].clone()
        };
        let track = library.get_mut(flac).unwrap();
        (track.artist, track.title, track.album) = ("Batu".into(), "Reez".into(), "X".into());
        (track.year, track.tags, track.analyzed) = (Some(2016), vec!["a".into(), "b".into()], true);
        track.cues = vec![placed];
        let done = swap(&mut library, &folder.0, &offer).unwrap();
        assert_eq!(done.kept, flac);
        let cues = &library.get(flac).unwrap().cues;
        assert_eq!((cues[0].label.as_str(), cues[0].time_ms), ("in", 3_975));
        undo(&mut library, &done).unwrap();
        assert_eq!(library.get(mp3).unwrap().cues[0].time_ms, 4_000);
        assert_eq!(library.get(flac).unwrap().path, offer.to.1);
    }

    #[test]
    fn what_only_the_track_that_goes_knew_is_on_the_one_that_stays() {
        let folder = Folder::new("carry");
        let (mut library, mp3, flac, offer) = prepared(&folder);
        let track = library.get_mut(mp3).unwrap();
        (track.remixer, track.genre, track.genre_chosen) = ("Kowton".into(), "Techno".into(), true);
        track.lyrics =
            vec![crate::library::Lyric { start_ms: 500, end_ms: 900, text: "hey".into() }];
        (track.has_grid, track.bpm) = (true, 130.0);
        // The FLAC knows more, was analysed, and heard another genre.
        let track = library.get_mut(flac).unwrap();
        (track.artist, track.title, track.album) = ("Batu".into(), "Reez".into(), "X".into());
        (track.year, track.tags, track.analyzed) = (Some(2016), vec!["a".into(), "b".into()], true);
        (track.genre, track.has_grid, track.bpm) = ("House".into(), true, 65.0);
        let done = swap(&mut library, &folder.0, &offer).unwrap();
        assert_eq!(done.kept, flac);
        let track = library.get(flac).unwrap();
        assert_eq!((track.remixer.as_str(), track.genre.as_str()), ("Kowton", "Techno"));
        assert_eq!((track.lyrics[0].start_ms, track.lyrics[0].end_ms), (475, 875));
        // The downbeat was set by hand, so the grid under it goes with it.
        assert_eq!((track.bpm, track.downbeat_ms), (130.0, Some(975)));
    }

    #[test]
    fn a_better_file_that_is_not_there_is_not_swapped_to() {
        let folder = Folder::new("absent");
        let (mut library, ..) = prepared(&folder);
        let (_, _, _, offer) = prepared(&folder);
        std::fs::remove_file(&offer.to.1).unwrap();
        let before = library.clone();
        assert!(swap(&mut library, &folder.0, &offer).is_err());
        assert_eq!(library.tracks, before.tracks);
    }

    #[test]
    fn only_a_file_nothing_plays_from_is_left_behind() {
        let folder = Folder::new("left");
        let (mut library, mp3, _, offer) = prepared(&folder);
        let done = vec![swap(&mut library, &folder.0, &offer).unwrap()];
        assert_eq!(left_behind(&library, &done).len(), 1);
        // Imported again on its own.
        let again = library.add(&offer.from.1);
        assert!(left_behind(&library, &done).is_empty());
        library.remove(again);
        // The better file has gone: the old one is all there is.
        std::fs::remove_file(&offer.to.1).unwrap();
        assert!(left_behind(&library, &done).is_empty());
        assert!(undo(&mut library, &done[0]).is_ok());
        assert_eq!(library.get(mp3).unwrap().path, offer.from.1);
    }

    #[test]
    fn a_track_is_judged_again_once_its_file_is_another() {
        let mut library = Library::new();
        let id = library.add(Path::new("/music/a.mp3"));
        let track = library.get_mut(id).unwrap();
        (track.format, track.bitrate_kbps) = ("mp3".into(), 128);
        assert!(track.low_quality().is_some(), "a low bitrate shows before it is listened to");
        track.audio_hash = "one".into();
        let quality =
            Quality { kbps: 320, sample_rate: 44_100, cutoff_hz: Some(16_750), lossless: false };
        track.heard = Some(Box::new(Heard { audio_hash: "one".into(), secs: 60.0, quality }));
        track.bitrate_kbps = 320;
        assert_eq!(track.quality_text(), "MP3, sounds like 128 kbps");
        track.audio_hash = "another".into();
        assert_eq!((track.quality(), track.low_quality()), (None, None));
    }
}
