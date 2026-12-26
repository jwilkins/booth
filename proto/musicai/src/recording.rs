//! Whether two files are the same recording.
//!
//! The audio is what a track is. Its name, its tags and so its size are things
//! people and programs change. [`crate::hash::audio_sha256`] settles most of
//! it, since retagging a file leaves its encoded audio as it was, but not a
//! conversion: a WAV made into a FLAC is the same music with nothing in common
//! byte for byte.
//!
//! So where the hashes differ the two are decoded. A lossless conversion has
//! the same samples. A lossy one has the same length and very nearly the same
//! spectrum, a second at a time, which is what separates it from another mix
//! of the same record: that agrees for most of its length too.

use std::f32::consts::TAU;
use std::path::Path;

use anyhow::Result;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::audio::{decode, Audio};

/// How two files came to be the same recording.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Same {
    /// The same encoded audio. Only what surrounds it can differ.
    Encoding,
    /// Different encodings of the same samples: WAV and FLAC.
    Samples,
    /// The same length and the same spectrum, or nearly: one is a lossy copy
    /// of the other, or of what the other came from.
    Spectrum,
}

/// The most two lengths can differ by, in seconds. An MP3 is a whole number of
/// 26 ms frames with up to two more in front, and not every decoder takes
/// them off again.
pub const LENGTH_ROOM: f64 = 0.1;

/// How far apart two copies may be, in decibels: the middle second and the
/// worst.
///
/// Measured on the tests' synthetic music: MP3s from 96 to 320 kbps came to
/// at most 0.8 and 1.2, a version with two seconds of the lead taken out to 0
/// and 4.3, and another tune over the same drums to 6.3 and 11.9.
const MIDDLE_DB: f32 = 1.5;
const WORST_DB: f32 = 2.5;

/// The bands a [`Summary`] is taken in, between [`LOW`] and [`HIGH`].
const BANDS: usize = 16;
/// Above the bottom of a kick, and below where a low-bitrate MP3 stops.
const LOW: f64 = 50.0;
const HIGH: f64 = 10_000.0;
/// What is this far under the loudest band in the track is not heard, and is
/// where an encoder saves its bits.
const FLOOR_DB: f32 = 50.0;

/// What there is to know about a recording to tell another copy of it: small
/// enough to keep for a whole collection, so that a file is decoded once and
/// not once for every other file it is set against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub frames: u64,
    pub sample_rate: u32,
    /// SHA-256 of the samples, which a lossless conversion leaves alone.
    pub samples: String,
    /// The level of each band in each second, in half decibels, as base64.
    /// Sixteen bytes a second.
    pub spectrum: String,
}

impl Summary {
    /// Of a file, which means decoding it.
    pub fn of(path: &Path) -> Result<Self> {
        Ok(Self::of_audio(&decode::decode_file(path)?))
    }

    pub fn of_audio(audio: &Audio) -> Self {
        let mut hasher = Sha256::new();
        let mut block = Vec::with_capacity(4 * 4_096);
        for plane in &audio.planes {
            for some in plane.chunks(4_096) {
                block.clear();
                // To 24 bits, which is all a float holds and all a lossless
                // file has.
                block.extend(some.iter().flat_map(|x| ((x * 8_388_608.0) as i32).to_le_bytes()));
                hasher.update(&block);
            }
        }
        Self {
            frames: audio.frames() as u64,
            sample_rate: audio.sample_rate,
            samples: hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect(),
            spectrum: STANDARD.encode(spectrum(&audio.to_mono(), audio.sample_rate)),
        }
    }

    pub fn duration_secs(&self) -> f64 {
        self.frames as f64 / f64::from(self.sample_rate.max(1))
    }

    /// Whether the other is a copy of this, and how. Never
    /// [`Same::Encoding`]: that is a question for the files.
    pub fn same_as(&self, other: &Self) -> Option<Same> {
        if self.frames == 0 || (self.duration_secs() - other.duration_secs()).abs() > LENGTH_ROOM {
            return None;
        }
        if self.samples == other.samples {
            return Some(Same::Samples);
        }
        let (middle, worst) = self.apart(other)?;
        (middle <= MIDDLE_DB && worst <= WORST_DB).then_some(Same::Spectrum)
    }

    /// How far apart the two sound in their middle second and in their worst,
    /// level aside, in decibels. `None` when there is too little to say.
    pub fn apart(&self, other: &Self) -> Option<(f32, f32)> {
        let read = |spectrum: &str| -> Option<Vec<f32>> {
            let levels = STANDARD.decode(spectrum).ok()?;
            Some(levels.into_iter().map(|level| f32::from(level) / 2.0).collect())
        };
        let (a, b) = (read(&self.spectrum)?, read(&other.spectrum)?);
        let peak = |all: &[f32]| all.iter().copied().fold(0.0, f32::max);
        let (quiet_a, quiet_b) = (peak(&a) - FLOOR_DB, peak(&b) - FLOOR_DB);
        let heard = |x: &f32, y: &f32| *x > quiet_a || *y > quiet_b;

        // One of the two may have been levelled, which makes no other
        // recording of it.
        let pairs = a.iter().zip(&b).filter(|(x, y)| heard(x, y));
        let gain = middle(&mut pairs.map(|(x, y)| x - y).collect::<Vec<_>>())?;
        let mut seconds: Vec<f32> = a
            .chunks_exact(BANDS)
            .zip(b.chunks_exact(BANDS))
            .filter_map(|(a, b)| {
                let apart: Vec<f32> = a
                    .iter()
                    .zip(b)
                    .filter(|(x, y)| heard(x, y))
                    // No quieter than the floor, or a band with next to
                    // nothing in it counts by how near to silent it is.
                    .map(|(x, y)| (x.max(quiet_a) - (y + gain).max(quiet_a)).abs())
                    .collect();
                (!apart.is_empty()).then(|| apart.iter().sum::<f32>() / apart.len() as f32)
            })
            .collect();
        let worst = peak(&seconds);
        Some((middle(&mut seconds)?, worst))
    }
}

/// Whether `a` and `b` are the same recording, and how.
pub fn compare(a: &Path, b: &Path) -> Result<Option<Same>> {
    if crate::hash::audio_sha256(a)? == crate::hash::audio_sha256(b)? {
        return Ok(Some(Same::Encoding));
    }
    // A header costs a seek where decoding costs the whole file, so two that
    // are plainly not as long as each other are not decoded to find out.
    if let (Some(long), Some(other)) = (decode::header_secs(a), decode::header_secs(b)) {
        if (long - other).abs() > LENGTH_ROOM {
            return Ok(None);
        }
    }
    Ok(Summary::of(a)?.same_as(&Summary::of(b)?))
}

fn middle(values: &mut [f32]) -> Option<f32> {
    let at = values.len() / 2;
    (!values.is_empty()).then(|| *values.select_nth_unstable_by(at, f32::total_cmp).1)
}

/// The level in each band, once a second, in half decibels.
///
/// Each second is faded in from the one before it and out into the next. An
/// encoder starts a file up to fifty milliseconds late, and with hard edges a
/// kick on one of them would be in one second of the original and in another
/// of the copy.
///
/// Bands are in hertz and steps in seconds, so that a file resampled on the
/// way is still set against the same thing.
fn spectrum(mono: &[f32], rate: u32) -> Vec<u8> {
    const STEPS: usize = 20;
    let rate = f64::from(rate);
    let size = (0.09 * rate) as usize;
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(size.max(2));
    let (mut input, mut output) = (fft.make_input_vec(), fft.make_output_vec());
    let fade = |at: usize, of: usize| 0.5 - 0.5 * (TAU * at as f32 / of as f32).cos();
    let window: Vec<f32> = (0..size).map(|i| fade(i, size)).collect();
    let edge = |band: usize| {
        let hertz = LOW * (HIGH / LOW).powf(band as f64 / BANDS as f64);
        (hertz * size as f64 / rate) as usize
    };
    let mut steps: Vec<[f32; BANDS]> = Vec::new();
    for step in 0.. {
        let at = (step as f64 / STEPS as f64 * rate).round() as usize;
        let Some(frame) = mono.get(at..at + size) else { break };
        input.iter_mut().zip(frame.iter().zip(&window)).for_each(|(i, (x, w))| *i = x * w);
        if fft.process(&mut input, &mut output).is_err() {
            break;
        }
        steps.push(std::array::from_fn(|band| {
            let (from, to) = (edge(band), edge(band + 1).max(edge(band) + 1));
            let bins = &output[from.min(output.len())..to.min(output.len())];
            bins.iter().map(|bin| bin.norm_sqr()).sum::<f32>() / size as f32
        }));
    }
    let mut levels = Vec::new();
    for steps in steps.windows(2 * STEPS).step_by(STEPS) {
        for band in 0..BANDS {
            let power: f32 =
                steps.iter().enumerate().map(|(i, step)| step[band] * fade(i, 2 * STEPS)).sum();
            // Ninety decibels down is silence and nothing at all is zero.
            let decibels = 10.0 * (power / STEPS as f32 + 1e-9).log10() + 90.0;
            levels.push((decibels * 2.0).round().clamp(0.0, 255.0) as u8);
        }
    }
    levels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::encode::{write_file, Codec, EncodeOptions};
    use std::path::PathBuf;

    const RATE: usize = 44_100;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let at = std::env::temp_dir().join(format!("recording-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&at).unwrap();
            Self(at)
        }

        fn write(&self, name: &str, audio: &Audio, opts: &EncodeOptions) -> PathBuf {
            let at = self.0.join(name);
            write_file(&at, audio, Codec::from_path(&at).unwrap(), opts).unwrap();
            at
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Something with drums, a bass line, chords and hats in it, and a lead
    /// over the seconds asked for. `seed` changes the notes and not the beat.
    fn music(seed: u32, lead: std::ops::Range<usize>) -> Audio {
        let mut noise = 0x1234_5678u32;
        let mut hiss = || {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            noise as f32 / u32::MAX as f32 * 2.0 - 1.0
        };
        let note = |n: u32| 55.0 * 2f32.powf((n % 24) as f32 / 12.0);
        let plane: Vec<f32> = (0..RATE * 24)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let tone = |hertz: f32| (std::f32::consts::TAU * hertz * t).sin();
                let beat = t * 2.0;
                let (into, bar) = (beat.fract(), beat as u32 / 4);
                let kick = 0.5 * (-14.0 * into).exp() * tone(52.0);
                let hat = 0.12 * (-40.0 * (into - 0.5).abs()).exp() * hiss();
                let root = note(bar * 5 + seed * 7);
                let saw =
                    |hertz: f32| (1..9).map(|h| tone(hertz * h as f32) / h as f32).sum::<f32>();
                let chord = 0.05 * (saw(root * 4.0) + saw(root * 5.04) + saw(root * 5.99));
                let sung = match lead.contains(&(t as usize)) {
                    true => 0.12 * saw(note(beat as u32 * 3 + 1) * 8.0),
                    false => 0.0,
                };
                (kick + hat + 0.15 * tone(root) + chord + sung).clamp(-0.99, 0.99)
            })
            .collect();
        Audio::new(RATE as u32, vec![plane.clone(), plane]).unwrap()
    }

    #[test]
    fn a_wav_and_the_flac_made_from_it_are_the_same_samples() {
        let folder = Folder::new("lossless");
        let audio = music(1, 0..0);
        let wav = folder.write("a.wav", &audio, &EncodeOptions::default());
        let flac = folder.write("a.flac", &audio, &EncodeOptions::default());
        assert_eq!(compare(&wav, &flac).unwrap(), Some(Same::Samples));
        assert_eq!(compare(&wav, &wav).unwrap(), Some(Same::Encoding));
    }

    #[test]
    fn an_mp3_is_the_same_recording_as_what_it_was_made_from_at_any_bitrate() {
        let folder = Folder::new("lossy");
        let audio = music(1, 8..16);
        let flac = folder.write("a.flac", &audio, &EncodeOptions::default());
        let original = Summary::of(&flac).unwrap();
        for kbps in [96, 128, 192, 320] {
            let opts = EncodeOptions { mp3_bitrate: kbps, ..Default::default() };
            let mp3 = folder.write(&format!("{kbps}.mp3"), &audio, &opts);
            let apart = original.apart(&Summary::of(&mp3).unwrap());
            println!("{kbps} kbps: {apart:?}");
            assert_eq!(compare(&flac, &mp3).unwrap(), Some(Same::Spectrum), "{kbps} kbps");
        }
        // Turned down as well, as Normalize volume does.
        let mut quiet = audio.clone();
        quiet.scale(0.4);
        let opts = EncodeOptions { mp3_bitrate: 128, ..Default::default() };
        let mp3 = folder.write("quiet.mp3", &quiet, &opts);
        assert_eq!(compare(&flac, &mp3).unwrap(), Some(Same::Spectrum));
    }

    #[test]
    fn another_mix_of_the_same_length_is_another_recording() {
        let sung = Summary::of_audio(&music(1, 8..16));
        for (what, other) in [
            ("the instrumental", music(1, 0..0)),
            ("one line taken out", music(1, 10..16)),
            ("another tune on the same beat", music(2, 8..16)),
        ] {
            let other = Summary::of_audio(&other);
            println!("{what}: {:?}", sung.apart(&other));
            assert_eq!(sung.same_as(&other), None, "{what}");
        }
    }

    #[test]
    fn a_copy_that_starts_fifty_milliseconds_late_is_still_the_same_recording() {
        let audio = music(1, 8..16);
        let late = audio.planes.iter().map(|plane| {
            let mut late = vec![0.0; RATE / 20];
            late.extend(plane);
            late
        });
        let late = Audio::new(RATE as u32, late.collect()).unwrap();
        let (audio, late) = (Summary::of_audio(&audio), Summary::of_audio(&late));
        println!("late: {:?}", audio.apart(&late));
        assert_eq!(audio.same_as(&late), Some(Same::Spectrum));
    }

    #[test]
    fn a_summary_of_five_minutes_is_a_few_kilobytes() {
        let audio = Audio::new(8_000, vec![vec![0.1; 8_000 * 300]]).unwrap();
        let kept = serde_json::to_string(&Summary::of_audio(&audio)).unwrap();
        assert!(kept.len() < 7_000, "{}", kept.len());
    }
}
