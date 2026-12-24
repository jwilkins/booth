//! Bringing a track, and the stems cut from it, to the level somebody chose.
//!
//! One flat gain a file and nothing else: no limiter, no compressor. A track
//! whose peaks leave no room for the gain a loud level asks for is given what
//! room there is and stays quieter, because the alternative is reshaping the
//! music to win a number.
//!
//! **The file somebody handed over is never written to.** The first run makes
//! a copy beside it and the collection follows the copy. A run at another
//! level moves that same copy rather than making a third file, which is safe
//! for two reasons: the copy is Booth's own, and it is a flat gain at 24 bits
//! that never clipped, so it can go down to -24 and back up without losing
//! anything a player could reproduce.

use std::path::{Path, PathBuf};

use anyhow::Context;
use booth_cli::audio::decode::decode_file;
use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
use booth_cli::audio::Audio;
use booth_cli::loudness::{self, Loudness};
use booth_cli::normalize::replaygain::{write_tags, ReplayGain};
use booth_cli::normalize::{self, PeakPolicy, Settings};
use booth_cli::stems::Stem;

use crate::config::Normalize;
use crate::library::{Levelled, StemKit};

/// The highest true peak anything is raised to, in dBTP. The usual allowance
/// for what a lossy encoder or a converter adds between the samples.
const CEILING_DBTP: f64 = -1.0;

/// A difference nobody can hear and no file is worth rewriting for.
const NOTHING_DB: f64 = 0.05;

/// How far a kit may sit from a track that is already where it should be
/// before the kit alone is worth writing again. Wider than [`NOTHING_DB`]
/// because a separation does not sum back to its record to the hundredth.
const KIT_NOTHING_DB: f64 = 0.5;

/// A track to bring to the level, with the stems that go with it.
#[derive(Clone, Debug)]
pub struct Levelable {
    pub id: u32,
    pub path: PathBuf,
    pub stems: StemKit,
    /// The copies an earlier run made, which are the only files a run may
    /// write over.
    pub ours: Option<Levelled>,
}

impl Levelable {
    /// Every file this could write into, for the queue to keep others off.
    pub fn files(&self) -> impl Iterator<Item = &PathBuf> {
        let ours = self.ours.iter().flat_map(|ours| parts(&ours.stems));
        std::iter::once(&self.path).chain(parts(&self.stems).chain(ours).map(|(_, path)| path))
    }
}

/// What became of one track.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Gain tags were written into the files that were already there.
    Tagged,
    /// Everything was already at the level, so nothing was written.
    Already,
    /// The collection should follow these files from now on.
    Written(Box<Copies>),
}

/// The files a track is made of once it has been levelled.
#[derive(Clone, Debug, PartialEq)]
pub struct Copies {
    pub path: PathBuf,
    pub stems: StemKit,
    /// Which of those are Booth's own, for the next run.
    pub ours: Levelled,
    /// What the track measures now.
    pub peak_dbtp: f64,
}

fn parts(kit: &StemKit) -> impl Iterator<Item = (Stem, &PathBuf)> {
    [(Stem::Vocals, &kit.vocals), (Stem::Drums, &kit.drums), (Stem::Melody, &kit.melody)]
        .into_iter()
        .filter_map(|(stem, path)| Some((stem, path.as_ref()?)))
}

fn slot(kit: &mut StemKit, stem: Stem) -> &mut Option<PathBuf> {
    match stem {
        Stem::Vocals => &mut kit.vocals,
        Stem::Drums => &mut kit.drums,
        Stem::Melody => &mut kit.melody,
    }
}

/// The gain that gets `measured` to `target`, or as near as its peaks allow.
fn gain_within_peaks(measured_lufs: f64, peak_db: f64, target: f64) -> f64 {
    match measured_lufs.is_finite() {
        true => (target - measured_lufs).min(CEILING_DBTP - peak_db),
        false => 0.0,
    }
}

/// A kit, decoded, and how loud it is as a whole.
struct Kit {
    parts: Vec<(Stem, PathBuf, Audio, Loudness)>,
    /// What the parts measure played together. `None` where that says nothing
    /// about the record: a part missing, or nothing but silence.
    together: Option<f64>,
}

impl Kit {
    fn read(stems: &StemKit) -> anyhow::Result<Self> {
        let mut found = Vec::new();
        for (stem, path) in parts(stems).filter(|(_, path)| path.exists()) {
            let audio =
                decode_file(path).with_context(|| format!("reading the {} stem", stem.name()))?;
            let measured = loudness::measure(&audio)?;
            found.push((stem, path.clone(), audio, measured));
        }
        let together = match found.len() == Stem::ALL.len() {
            true => Self::sum(&found),
            false => None,
        };
        Ok(Self { parts: found, together })
    }

    fn sum(found: &[(Stem, PathBuf, Audio, Loudness)]) -> Option<f64> {
        let mut sum = found[0].2.clone();
        for (_, _, audio, _) in &found[1..] {
            sum.add_assign(audio).ok()?;
        }
        let lufs = loudness::measure(&sum).ok()?.integrated_lufs;
        lufs.is_finite().then_some(lufs)
    }

    /// The one gain for every part, so the balance between them is untouched.
    ///
    /// Measured from the parts played together against where the track ended
    /// up, rather than taken from the track's own gain. A kit need not be at
    /// the level its track is: one cut before the track was first levelled is
    /// at the old level, one cut since is at the new, and a separation is
    /// pulled down when a stem peaks over the mix. Nothing recorded says which,
    /// and the audio does.
    fn gain(&self, track_lufs: f64, track_gain: f64) -> f64 {
        let peak = self
            .parts
            .iter()
            .map(|(.., measured)| measured.true_peak_db())
            .fold(f64::NEG_INFINITY, f64::max);
        let wanted = match self.together {
            Some(lufs) if track_lufs.is_finite() => track_lufs - lufs,
            _ => track_gain,
        };
        wanted.min(CEILING_DBTP - peak)
    }
}

/// Bring one track and its stems to `target`, and say how many dB short of it
/// the track's peaks left it.
pub fn level(track: &Levelable, how: Normalize, target: f64) -> anyhow::Result<(Outcome, f64)> {
    match how {
        // The window does not queue this, but a job that did something else if
        // it were queued is worse than one that does nothing.
        Normalize::Off => Ok((Outcome::Already, 0.0)),
        Normalize::Tags => tag(track, target),
        Normalize::Reencode => rewrite(track, target),
    }
}

fn tag(track: &Levelable, target: f64) -> anyhow::Result<(Outcome, f64)> {
    let measured = loudness::measure(&decode_file(&track.path)?)?;
    let kit = Kit::read(&track.stems)?;
    let gain = gain_within_peaks(measured.integrated_lufs, measured.true_peak_db(), target);
    write_tags(&track.path, &figures(&measured, gain, target))?;
    crate::info!("tagged {} at {gain:+.2} dB", track.path.display());

    let kit_gain = kit.gain(measured.integrated_lufs + gain, gain);
    for (_, path, _, measured) in &kit.parts {
        // A wav has nowhere to put the tag. Said and passed over rather than
        // failed: the track itself was tagged.
        if matches!(Codec::from_path(path), Some(Codec::Mp3 | Codec::Flac)) {
            write_tags(path, &figures(measured, kit_gain, target))?;
        } else {
            crate::warn!("{} cannot carry a gain tag", path.display());
        }
    }
    Ok((Outcome::Tagged, short_of(&measured, gain, target)))
}

fn figures(measured: &Loudness, gain: f64, target: f64) -> ReplayGain {
    ReplayGain { track_gain_db: gain, ..ReplayGain::for_track(measured, target) }
}

fn short_of(before: &Loudness, gain: f64, target: f64) -> f64 {
    match before.is_silent() {
        true => 0.0,
        false => (target - before.integrated_lufs - gain).max(0.0),
    }
}

fn rewrite(track: &Levelable, target: f64) -> anyhow::Result<(Outcome, f64)> {
    let mut audio = decode_file(&track.path)?;
    let report = normalize::apply(
        &mut audio,
        &Settings {
            target_lufs: target,
            ceiling_dbtp: CEILING_DBTP,
            peak_policy: PeakPolicy::Attenuate,
            ..Settings::default()
        },
    )?;
    let short = short_of(&report.before, report.gain_db, target);
    let mut kit = Kit::read(&track.stems)?;
    let kit_gain = kit.gain(report.after.integrated_lufs, report.gain_db);

    let moving = report.gain_db.abs() >= NOTHING_DB;
    let kit_moving = !kit.parts.is_empty()
        && kit_gain.is_finite()
        && kit_gain.abs() >= if moving { NOTHING_DB } else { KIT_NOTHING_DB };
    if !moving && !kit_moving {
        return Ok((Outcome::Already, short));
    }

    let ours = track.ours.clone().unwrap_or_default();
    let is_ours = ours.track.as_ref() == Some(&track.path);
    let to = match (moving, is_ours) {
        (true, false) => free_name(&track.path, &kit),
        _ => track.path.clone(),
    };

    let mut landing = Landing::default();
    if moving {
        landing.write(&track.path, &to, &audio, None)?;
    }
    let mut stems = track.stems.clone();
    let mut our_stems = ours.stems.clone();
    if kit_moving {
        for (stem, path, audio, _) in &mut kit.parts {
            audio.scale(booth_cli::dsp::db_to_linear(kit_gain) as f32);
            let slot_of_ours = slot(&mut our_stems, *stem);
            // An earlier copy is written over even where the kit has been cut
            // again since and points elsewhere: it is Booth's own, and a
            // second one beside it would be a file nothing refers to.
            let to = slot_of_ours
                .clone()
                .unwrap_or_else(|| crate::job::unused_path(&stem_beside(path, &to, *stem)));
            landing.write(path, &to, audio, Some(*stem))?;
            *slot(&mut stems, *stem) = Some(to.clone());
            *slot_of_ours = Some(to);
        }
    }
    landing.land()?;

    crate::info!(
        "levelled {} into {} at {:+.2} dB ({:.1} LUFS), its stems at {:+.2} dB",
        track.path.display(),
        to.display(),
        report.gain_db,
        report.after.integrated_lufs,
        if kit_moving { kit_gain } else { 0.0 },
    );
    let copies = Copies {
        ours: Levelled {
            track: (moving || is_ours).then(|| to.clone()),
            stems: our_stems,
            lufs: report.after.integrated_lufs,
        },
        path: to,
        stems,
        peak_dbtp: report.after.true_peak_db(),
    };
    Ok((Outcome::Written(Box::new(copies)), short))
}

/// Where a stem's copy goes: beside the stem it is made from, and named after
/// the track's copy, which is how a kit is recognised as that track's.
fn stem_beside(stem_file: &Path, track: &Path, stem: Stem) -> PathBuf {
    let name = track.file_stem().unwrap_or_default().to_string_lossy();
    stem_file.with_file_name(format!("{name}-{}.flac", stem.name()))
}

/// A name for the first copy that nothing has, with none of its stems' names
/// taken either.
///
/// Both, because a kit is found by its track's name: `Sirens.flac` made from
/// `Sirens.mp3` would claim the `Sirens-vocals.flac` already there for the
/// original.
fn free_name(path: &Path, kit: &Kit) -> PathBuf {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    std::iter::once(path.with_file_name(format!("{name}.flac")))
        .chain((2..1_000).map(|n| path.with_file_name(format!("{name} ({n}).flac"))))
        .find(|to| {
            !to.exists()
                && kit.parts.iter().all(|(stem, at, ..)| !stem_beside(at, to, *stem).exists())
        })
        .unwrap_or_else(|| crate::job::unused_path(&path.with_extension("flac")))
}

/// Files written under temporary names and put in place together.
///
/// The copy being replaced is the one the collection plays, so a run stopped
/// by a full disk has to leave the last good one, and a track must not move
/// without its stems because the third of them would not encode.
#[derive(Default)]
struct Landing {
    waiting: Vec<(PathBuf, PathBuf)>,
}

impl Landing {
    fn write(
        &mut self,
        from: &Path,
        to: &Path,
        audio: &Audio,
        stem: Option<Stem>,
    ) -> anyhow::Result<()> {
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        let partial = to.with_file_name(format!(".levelling-{name}"));
        self.waiting.push((partial.clone(), to.to_path_buf()));
        // 24 bits whatever it came from. A track turned down to -24 and later
        // up to -9 brings its rounding up fifteen dB with it, which 16 bits
        // does not have to spare.
        let options = EncodeOptions { bit_depth: 24, ..Default::default() };
        write_file(&partial, audio, Codec::Flac, &options)?;
        // From the file being replaced, not from the original: tags edited
        // since the last run live there and nowhere else.
        if let Err(e) = booth_cli::tag::copy::copy_for_levelled(from, &partial, stem) {
            // A file with unreadable tags is levelled without them the first
            // time, the same as a conversion. Written over, they would be lost.
            anyhow::ensure!(from != to, "its tags could not be carried over: {e:#}");
            crate::warn!("no tags carried from {}: {e:#}", from.display());
        }
        Ok(())
    }

    fn land(mut self) -> anyhow::Result<()> {
        for (partial, to) in std::mem::take(&mut self.waiting) {
            if let Err(e) = std::fs::rename(&partial, &to) {
                let _ = std::fs::remove_file(&partial);
                return Err(e).with_context(|| format!("putting {} in place", to.display()));
            }
        }
        Ok(())
    }
}

impl Drop for Landing {
    fn drop(&mut self) {
        for (partial, _) in &self.waiting {
            let _ = std::fs::remove_file(partial);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 44_100;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("booth-level-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Two seconds of a tone, with a click in it where `click` is not zero.
    fn tone(hz: f32, amplitude: f32, click: f32) -> Audio {
        let mut plane: Vec<f32> = (0..RATE * 2)
            .map(|i| amplitude * (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin())
            .collect();
        if click > 0.0 {
            plane[RATE] = click;
        }
        Audio::new(RATE as u32, vec![plane.clone(), plane]).unwrap()
    }

    fn write(path: &Path, audio: &Audio) {
        let codec = Codec::from_path(path).unwrap();
        write_file(path, audio, codec, &EncodeOptions::default()).unwrap();
    }

    fn lufs(path: &Path) -> f64 {
        loudness::measure(&decode_file(path).unwrap()).unwrap().integrated_lufs
    }

    fn together(kit: &StemKit) -> f64 {
        Kit::read(kit).unwrap().together.unwrap()
    }

    /// A record in three parts that sum to it, with the kit `kit_gain` away
    /// from the record's own level.
    fn record(dir: &Path, extension: &str, kit_gain: f32) -> Levelable {
        let parts =
            [(Stem::Vocals, 700.0, 0.05), (Stem::Drums, 90.0, 0.1), (Stem::Melody, 300.0, 0.08)];
        let mut mix: Option<Audio> = None;
        let mut stems = StemKit::default();
        for (stem, hz, amplitude) in parts {
            let mut audio = tone(hz, amplitude, 0.0);
            match &mut mix {
                Some(mix) => mix.add_assign(&audio).unwrap(),
                None => mix = Some(audio.clone()),
            }
            audio.scale(kit_gain);
            let path = dir.join(format!("Sirens-{}.{extension}", stem.name()));
            write(&path, &audio);
            *slot(&mut stems, stem) = Some(path);
        }
        let path = dir.join(format!("Sirens.{extension}"));
        write(&path, &mix.unwrap());
        Levelable { id: 1, path, stems, ours: None }
    }

    fn written(track: &Levelable, target: f64) -> Copies {
        match level(track, Normalize::Reencode, target).unwrap() {
            (Outcome::Written(copies), _) => *copies,
            (other, _) => panic!("nothing was written: {other:?}"),
        }
    }

    fn after(copies: &Copies) -> Levelable {
        Levelable {
            id: 1,
            path: copies.path.clone(),
            stems: copies.stems.clone(),
            ours: Some(copies.ours.clone()),
        }
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_track_and_its_stems_land_on_the_level_and_the_originals_are_untouched() {
        let dir = scratch("lands");
        let track = record(&dir, "wav", 1.0);
        let before: Vec<Vec<u8>> = track.files().map(|path| std::fs::read(path).unwrap()).collect();

        let copies = written(&track, -18.0);

        assert!((lufs(&copies.path) + 18.0).abs() < 0.1, "{}", lufs(&copies.path));
        assert!((together(&copies.stems) + 18.0).abs() < 0.1, "{}", together(&copies.stems));
        let now: Vec<Vec<u8>> = track.files().map(|path| std::fs::read(path).unwrap()).collect();
        assert!(before == now, "an original was written to");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn another_level_moves_the_same_files_and_leaves_no_more_behind() {
        let dir = scratch("moves");
        let copies = written(&record(&dir, "wav", 1.0), -24.0);
        let had = files(&dir);

        let moved = written(&after(&copies), -14.0);

        assert_eq!(moved.path, copies.path);
        assert_eq!(moved.stems, copies.stems);
        assert_eq!(files(&dir), had, "a second run left files behind");
        assert!((lufs(&moved.path) + 14.0).abs() < 0.1, "{}", lufs(&moved.path));
        assert!((together(&moved.stems) + 14.0).abs() < 0.1, "{}", together(&moved.stems));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_same_level_again_writes_nothing() {
        let dir = scratch("again");
        let copies = written(&record(&dir, "wav", 1.0), -18.0);
        let bytes = std::fs::read(&copies.path).unwrap();

        let (outcome, _) = level(&after(&copies), Normalize::Reencode, -18.0).unwrap();

        assert_eq!(outcome, Outcome::Already);
        assert!(std::fs::read(&copies.path).unwrap() == bytes);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stems_left_at_an_old_level_are_brought_to_where_the_track_is() {
        // What a collection normalized before stems were included holds: a
        // track moved, and a kit still at the level it was cut at.
        let dir = scratch("left-behind");
        let track = record(&dir, "wav", 0.4);
        let level_now = lufs(&track.path);

        let copies = written(&track, level_now);

        assert_eq!(copies.path, track.path, "the track was already there and was copied");
        assert_eq!(copies.ours.track, None, "somebody's own file was claimed as Booth's");
        assert!((together(&copies.stems) - level_now).abs() < 0.1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_balance_between_stems_is_kept() {
        let dir = scratch("balance");
        let track = record(&dir, "wav", 1.0);
        let copies = written(&track, -15.0);
        let apart =
            |kit: &StemKit| lufs(kit.vocals.as_ref().unwrap()) - lufs(kit.drums.as_ref().unwrap());
        assert!((apart(&track.stems) - apart(&copies.stems)).abs() < 0.05);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_track_with_high_peaks_stays_quieter_and_its_shape_is_untouched() {
        // The promise is that nothing is limited, so the claim is not only
        // that it is under the level but that every sample moved by one gain.
        let dir = scratch("peaks");
        let path = dir.join("clicks.wav");
        write(&path, &tone(440.0, 0.05, 0.8));
        let track = Levelable { id: 1, path: path.clone(), stems: StemKit::default(), ours: None };

        let (outcome, short) = level(&track, Normalize::Reencode, -9.0).unwrap();

        let Outcome::Written(copies) = outcome else { panic!("nothing was written") };
        assert!(short > 5.0, "it did not say how far short it fell: {short}");
        assert!(copies.peak_dbtp <= CEILING_DBTP + 0.01, "{}", copies.peak_dbtp);
        let (was, now) = (decode_file(&path).unwrap(), decode_file(&copies.path).unwrap());
        let gain = now.planes[0][RATE] / was.planes[0][RATE];
        for (was, now) in was.planes[0].iter().zip(&now.planes[0]) {
            assert!((was * gain - now).abs() < 1e-4, "{was} became {now} at a gain of {gain}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tags_edited_since_the_last_run_survive_the_next() {
        let dir = scratch("tags");
        let copies = written(&record(&dir, "flac", 1.0), -20.0);
        let mut tag = metaflac::Tag::read_from_path(&copies.path).unwrap();
        tag.set_vorbis("MOOD", vec!["late"]);
        tag.add_picture("image/png", metaflac::block::PictureType::CoverFront, vec![1, 2, 3]);
        tag.save().unwrap();

        let moved = written(&after(&copies), -16.0);

        let tag = metaflac::Tag::read_from_path(&moved.path).unwrap();
        assert_eq!(tag.get_vorbis("MOOD").and_then(|mut v| v.next()), Some("late"));
        assert_eq!(tag.pictures().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_copy_never_takes_a_name_whose_stems_are_somebody_elses() {
        // `Sirens (2)` and not `Sirens`, because `Sirens-vocals.flac` is the
        // original's stem and would be found as the copy's.
        let dir = scratch("names");
        let mut track = record(&dir, "flac", 1.0);
        let wav = dir.join("Sirens.wav");
        write(&wav, &decode_file(&track.path).unwrap());
        std::fs::remove_file(&track.path).unwrap();
        track.path = wav;

        let copies = written(&track, -18.0);

        assert_eq!(copies.path, dir.join("Sirens (2).flac"));
        assert_eq!(copies.stems.vocals, Some(dir.join("Sirens (2)-vocals.flac")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_stem_that_will_not_decode_moves_nothing() {
        let dir = scratch("broken");
        let track = record(&dir, "wav", 1.0);
        std::fs::write(track.stems.drums.as_ref().unwrap(), b"not a wav").unwrap();
        let had = files(&dir);

        let error = level(&track, Normalize::Reencode, -18.0).unwrap_err();

        assert!(format!("{error:#}").contains("drums"), "{error:#}");
        assert_eq!(files(&dir), had);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tags_carry_the_level_asked_for_on_the_track_and_on_its_stems() {
        let dir = scratch("gain-tags");
        let track = record(&dir, "flac", 1.0);
        let gain = |path: &Path| -> f64 {
            let tag = metaflac::Tag::read_from_path(path).unwrap();
            let text = tag.get_vorbis("REPLAYGAIN_TRACK_GAIN").unwrap().next().unwrap().to_string();
            text.trim_end_matches(" dB").parse().unwrap()
        };
        for target in [-18.0, -20.0] {
            assert_eq!(level(&track, Normalize::Tags, target).unwrap().0, Outcome::Tagged);
            let wanted = target - lufs(&track.path);
            assert!((gain(&track.path) - wanted).abs() < 0.02);
            for (_, stem) in parts(&track.stems) {
                assert!((gain(stem) - wanted).abs() < 0.1, "{}", stem.display());
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
