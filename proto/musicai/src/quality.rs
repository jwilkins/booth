//! How good a file really is, which is not always what its name says.
//!
//! A FLAC made from a 128 kbps MP3 is as big as any other FLAC and as good as
//! that MP3. The container cannot say so, but the sound can: a lossy encoder
//! filters out everything above a frequency that depends on its bitrate, and
//! nothing done to the file afterwards puts it back. So a file is judged by
//! where its sound stops ([`Quality::cutoff_hz`]) as well as by its format.
//!
//! # What was measured
//!
//! Eight half-minute mixes with sound up to 21 kHz, through ffmpeg's encoders,
//! the level at the top of the spectrum averaged over the file. Every encoder
//! that filters leaves a cliff: the level falls by 40 dB or more inside a
//! kilohertz and stays down. The unencoded mixes never fell by more than
//! 12 dB in a kilohertz below 20.4 kHz.
//!
//! | made with | sound stops at |
//! |---|---|
//! | MP3 128 | 16.5 kHz |
//! | MP3 160, AAC 128 | 17.25 kHz |
//! | MP3 192, V2 | 18.5 kHz |
//! | MP3 256 | 19.5 kHz |
//! | MP3 320, Opus 128 | 20 kHz |
//! | MP3 V0, AAC 256 | no cliff |
//!
//! Turning the 128 into a 320 or into a FLAC left the cliff where it was.
//!
//! # What this cannot tell
//!
//! A FLAC made from a V0 MP3, a 256 kbps AAC or an Ogg has no cliff, and one
//! made from a 320 has one where some mastering puts its own. So no cliff is
//! never proof that a file is as good as it looks; a low one is proof that it
//! is not.

use std::path::Path;

use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};

use crate::audio::Audio;

/// What was measured of one file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Quality {
    /// Whether the format keeps every sample it is given. Not whether what it
    /// was given was any good.
    pub lossless: bool,
    /// Of the sound alone: a cover picture in the file is not bitrate.
    pub kbps: u32,
    pub sample_rate: u32,
    /// Where the sound stops, when it stops as sharply as a filter makes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cutoff_hz: Option<u32>,
}

/// Why a file counts as a low-quality one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Low {
    /// The file says so itself.
    Bitrate {
        kbps: u32,
    },
    /// The file says better than it sounds: made from a file of about `kbps`.
    MadeFrom {
        kbps: u32,
        cutoff_hz: u32,
    },
    SampleRate {
        hz: u32,
    },
}

impl Low {
    /// In a few words, for a column.
    pub fn short(&self) -> String {
        match self {
            Low::Bitrate { kbps } => format!("{kbps} kbps"),
            Low::MadeFrom { kbps, .. } => format!("sounds like {kbps} kbps"),
            Low::SampleRate { hz } => format!("{} kHz sample rate", khz(*hz)),
        }
    }

    pub fn long(&self) -> String {
        match self {
            Low::Bitrate { kbps } => format!("Low bitrate: {kbps} kbps."),
            Low::MadeFrom { kbps, cutoff_hz } => format!(
                "There is no sound above {} kHz, about where a {kbps} kbps MP3 stops. This file \
                 was probably made from one like that, so it sounds no better.",
                khz(*cutoff_hz)
            ),
            Low::SampleRate { hz } => {
                format!("Recorded at {} kHz, so its highs are missing.", khz(*hz))
            }
        }
    }
}

fn khz(hz: u32) -> String {
    let text = format!("{:.1}", f64::from(hz) / 1000.0);
    text.trim_end_matches(".0").to_string()
}

/// Under this an MP3 counts as low. 192 itself does not: it is what a lot of
/// old promos are, and a list of every one of those is not a list to act on.
const LOW_MP3_KBPS: u32 = 192;

/// The same for AAC, Vorbis and Opus, which do more with less.
const LOW_KBPS: u32 = 160;

/// An encoder set to a round bitrate comes out a little to either side of it.
const SHORT_OF: f64 = 0.96;

/// A bitrate as an encoder's settings name it: a file made at 320 measures 321
/// or so, and nobody looks for a 321. One that is near no setting is left as it
/// is.
pub fn named_bitrate(kbps: u32) -> u32 {
    [96, 128, 160, 192, 224, 256, 320]
        .into_iter()
        .find(|named: &u32| f64::from(named.abs_diff(kbps)) <= f64::from(*named) * 0.02)
        .unwrap_or(kbps)
}

/// Why a file of this format and bitrate is low before anybody has listened
/// to it. `kbps` of 0 is not known, and is not low.
pub fn low_by_bitrate(extension: &str, kbps: u32) -> Option<Low> {
    let least = match extension.to_ascii_lowercase().as_str() {
        "mp3" => LOW_MP3_KBPS,
        // An .m4a may be ALAC, whose bitrate is never this low for a record
        // with anything in it.
        "aac" | "m4a" | "m4b" | "mp4" | "ogg" | "oga" | "opus" | "wma" => LOW_KBPS,
        _ => return None,
    };
    (kbps > 0 && f64::from(kbps) < f64::from(least) * SHORT_OF).then_some(Low::Bitrate { kbps })
}

impl Quality {
    /// Judge a file from its decoded sound.
    pub fn of(path: &Path, audio: &Audio) -> Self {
        let lossless = crate::audio::decode::is_lossless(path);
        let bytes = crate::hash::audio_bytes(path)
            .or_else(|| std::fs::metadata(path).ok().map(|m| m.len()))
            .unwrap_or(0);
        let secs = audio.duration_secs();
        Self {
            lossless,
            kbps: match secs > 0.0 {
                true => (bytes as f64 * 8.0 / 1000.0 / secs).round() as u32,
                false => 0,
            },
            sample_rate: audio.sample_rate,
            cutoff_hz: cutoff(audio),
        }
    }

    /// Why it is a low-quality file, if it is one.
    pub fn low(&self, extension: &str) -> Option<Low> {
        let by_bitrate = match self.lossless {
            true => None,
            false => low_by_bitrate(extension, self.kbps),
        };
        if by_bitrate.is_some() {
            return by_bitrate;
        }
        // Under CD rate the file's own limit is the news, not a filter's.
        if self.sample_rate > 0 && self.sample_rate < 44_100 {
            return Some(Low::SampleRate { hz: self.sample_rate });
        }
        let cutoff_hz = self.cutoff_hz?;
        let kbps = sounds_like(cutoff_hz);
        // A 192 that sounds like a 192 is what it says it is. A lossless file
        // that does is not.
        let made_from = match self.lossless {
            true => kbps <= 192,
            false => kbps < 192,
        };
        made_from.then_some(Low::MadeFrom { kbps, cutoff_hz })
    }

    /// The bitrate it is really worth: what it says, or what it sounds like
    /// when that is less.
    pub fn worth(&self) -> u32 {
        match self.cutoff_hz.map(sounds_like) {
            Some(heard) => heard.min(self.kbps),
            None => self.kbps,
        }
    }

    /// Whether this is a better recording than `other`, for sure.
    ///
    /// Two files of the same recording are taken for granted. What cannot be
    /// told apart is not better: this decides whether somebody's file is
    /// offered to be replaced, and a swap that only might be an improvement is
    /// not worth making.
    pub fn better_than(&self, other: &Quality) -> bool {
        // An encoder's filter is only as sharp as it is, and two decoders do
        // not quite agree about its edge.
        const CLEARLY: u32 = 1_000;
        if self.sample_rate < other.sample_rate.min(44_100) {
            return false;
        }
        let reaches_further = match (self.cutoff_hz, other.cutoff_hz) {
            (None, Some(_)) => true,
            (Some(mine), Some(theirs)) => mine >= theirs + CLEARLY,
            (_, None) => false,
        };
        if self.lossless {
            // A lossless file with a filter's edge no higher than a lossy
            // one's may well have been made from it.
            return reaches_further
                || (!other.lossless && self.cutoff_hz.is_none() && other.cutoff_hz.is_none());
        }
        // Reaching further is not enough from a lossy file: an Opus at 96
        // reaches 20 kHz. It has to be worth more bits as well.
        reaches_further && f64::from(self.worth()) >= f64::from(other.worth()) * 1.2
    }
}

/// The MP3 bitrate that leaves sound up to here. See the table at the top.
fn sounds_like(cutoff_hz: u32) -> u32 {
    match cutoff_hz {
        ..15_800 => 96,
        15_800..17_000 => 128,
        17_000..18_000 => 160,
        18_000..19_250 => 192,
        19_250..19_800 => 256,
        _ => 320,
    }
}

/// How many samples each look at the spectrum takes, a tenth of a second.
const WINDOW: usize = 4_096;

/// How wide a slice of the spectrum is averaged into one level.
const BAND_HZ: f64 = 250.0;

/// Where a cutoff is looked for. Under 10 kHz a record with nothing above its
/// bass looks filtered and was only made that way; above 20.4 kHz it is what
/// a converter or a mastering engineer does to perfectly good recordings.
const FROM_HZ: f64 = 10_000.0;
const TO_HZ: f64 = 20_400.0;

/// How far the level has to fall within a kilohertz, and stay, to be a
/// filter's doing: well over the 12 dB that music did by itself and under the
/// 22 dB left of the cliff in the quietest 16-bit file.
const CLIFF_DB: f64 = 18.0;

/// Where the sound stops, when something cut it off.
pub fn cutoff(audio: &Audio) -> Option<u32> {
    let levels = levels(audio)?;
    let band = |hz: f64| (hz / BAND_HZ) as usize;
    let kilohertz = band(1_000.0);
    // A file at 44.1 kHz says nothing about the last half kilohertz, which its
    // own converter filtered.
    let top = band(f64::from(audio.sample_rate) / 2.0 - 500.0).min(levels.len());
    // A filter leaves everything under its edge, so what the level falls from
    // has to have been there for a kilohertz. One tone by itself has not: the
    // 15.6 kHz whine of a television in the room, or a pilot tone at 19, stands
    // over what is above it by as much as a filter's edge does.
    let held = |i: usize| {
        let mut under = levels[i + 1 - kilohertz..=i].to_vec();
        under.sort_by(f64::total_cmp);
        levels[i].min(under[kilohertz / 2])
    };
    let edge = (band(FROM_HZ)..=band(TO_HZ)).find(|&i| {
        let above = levels.get(i + kilohertz..top).unwrap_or_default();
        !above.is_empty()
            && above.iter().fold(f64::MIN, |a, &b| a.max(b)) <= held(i) - CLIFF_DB
            // Silence next to silence is not an edge.
            && held(i) > -120.0
    })?;
    // That is up to a kilohertz short of it: follow the sound to its end.
    let last = (edge..edge + kilohertz).rev().find(|&i| levels[i] > held(edge) - CLIFF_DB)?;
    let hz = (last + 1) as f64 * BAND_HZ;
    (hz <= TO_HZ).then_some(hz as u32)
}

/// The average level of each slice of the spectrum, in dB, over every channel:
/// a mono sum would lose what is only at the sides.
fn levels(audio: &Audio) -> Option<Vec<f64>> {
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(WINDOW);
    let mut time = fft.make_input_vec();
    let mut freq = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    // Hann, whose leakage is far below any cliff within a slice or two.
    let window: Vec<f32> = (0..WINDOW)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / WINDOW as f32).cos())
        .collect();
    let mut power = vec![0f64; freq.len()];
    let mut looks = 0usize;
    for plane in &audio.planes {
        for chunk in plane.chunks_exact(WINDOW) {
            for ((into, sample), w) in time.iter_mut().zip(chunk).zip(&window) {
                *into = sample * w;
            }
            fft.process_with_scratch(&mut time, &mut freq, &mut scratch).ok()?;
            for (sum, bin) in power.iter_mut().zip(&freq) {
                *sum += f64::from(bin.norm_sqr());
            }
            looks += 1;
        }
    }
    if looks == 0 || audio.sample_rate == 0 {
        return None;
    }
    let bin_hz = f64::from(audio.sample_rate) / WINDOW as f64;
    let scale = looks as f64 * (WINDOW * WINDOW) as f64 / 8.0;
    let bands = (f64::from(audio.sample_rate) / 2.0 / BAND_HZ) as usize;
    let levels = (0..bands).map(|band| {
        let at = |band: usize| (band as f64 * BAND_HZ / bin_hz) as usize;
        let bins = &power[at(band)..at(band + 1).max(at(band) + 1)];
        10.0 * (bins.iter().sum::<f64>() / bins.len() as f64 / scale + 1e-20).log10()
    });
    Some(levels.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::encode::{write_file, Codec, EncodeOptions};
    use std::path::PathBuf;

    /// Hiss under a tune, which has something at every frequency for an
    /// encoder to cut off.
    fn bright(secs: usize) -> Audio {
        let mut state = 7u32;
        let plane: Vec<f32> = (0..44_100 * secs)
            .map(|i| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let hiss = state as f32 / u32::MAX as f32 * 2.0 - 1.0;
                (i as f32 * 0.05).sin() * 0.3 + hiss * 0.05
            })
            .collect();
        Audio::new(44_100, vec![plane.clone(), plane]).unwrap()
    }

    fn folder(name: &str) -> PathBuf {
        let at = std::env::temp_dir().join(format!("booth-quality-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        at
    }

    fn write(at: PathBuf, audio: &Audio, kbps: u32) -> (PathBuf, Quality) {
        let opts = EncodeOptions { mp3_bitrate: kbps, ..Default::default() };
        write_file(&at, audio, Codec::from_path(&at).unwrap(), &opts).unwrap();
        let quality = Quality::of(&at, &crate::audio::decode::decode_file(&at).unwrap());
        (at, quality)
    }

    #[test]
    fn a_flac_or_a_320_made_from_a_128_is_found_out_and_a_real_one_is_not() {
        let dir = folder("fakes");
        let audio = bright(6);
        let (real, whole) = write(dir.join("real.flac"), &audio, 320);
        assert_eq!((whole.cutoff_hz, whole.low("flac")), (None, None));
        assert!(whole.lossless);

        let (small, poor) = write(dir.join("small.mp3"), &audio, 128);
        assert!(matches!(poor.low("mp3"), Some(Low::Bitrate { kbps: 126..=132 })), "{poor:?}");

        let from_it = crate::audio::decode::decode_file(&small).unwrap();
        for (name, extension) in [("fake.flac", "flac"), ("fake.mp3", "mp3")] {
            let (_, fake) = write(dir.join(name), &from_it, 320);
            let low = fake.low(extension);
            assert!(matches!(low, Some(Low::MadeFrom { kbps: 128, .. })), "{name}: {fake:?}");
            assert!(whole.better_than(&fake) && !fake.better_than(&whole));
            assert!(!fake.better_than(&poor), "{name} is no better than what it was made from");
        }

        let (_, good) = write(dir.join("good.mp3"), &audio, 320);
        assert_eq!(good.low("mp3"), None, "{good:?}");
        let (_, fake) = write(dir.join("fake.flac"), &from_it, 320);
        assert!(good.better_than(&fake), "a real 320 beats a FLAC made from a 128");
        assert!(whole.better_than(&good) && !good.better_than(&whole));
        assert!(real.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_flac_that_stops_where_an_mp3_does_is_not_called_better_than_it() {
        let mp3 =
            Quality { kbps: 320, sample_rate: 44_100, cutoff_hz: Some(20_250), lossless: false };
        let flac = Quality { kbps: 950, lossless: true, ..mp3.clone() };
        assert!(!flac.better_than(&mp3) && !mp3.better_than(&flac));
    }

    #[test]
    fn reaching_higher_on_fewer_bits_is_not_better() {
        let mp3 =
            Quality { kbps: 192, sample_rate: 44_100, cutoff_hz: Some(18_750), lossless: false };
        let opus =
            Quality { kbps: 96, sample_rate: 48_000, cutoff_hz: Some(20_250), lossless: false };
        assert!(!opus.better_than(&mp3));
        assert!(Quality { kbps: 320, ..opus }.better_than(&mp3));
    }

    #[test]
    fn a_recording_with_nothing_up_high_is_not_taken_for_a_filtered_one() {
        // One low note, and then next to nothing.
        let plane: Vec<f32> = (0..44_100 * 3).map(|i| (i as f32 * 0.2).sin() * 0.5).collect();
        assert_eq!(cutoff(&Audio::new(44_100, vec![plane]).unwrap()), None);
        assert_eq!(cutoff(&Audio::new(44_100, vec![vec![0.0; 44_100]]).unwrap()), None);
    }

    #[test]
    fn one_high_tone_is_not_taken_for_a_filters_edge() {
        let mut audio = bright(3);
        for plane in &mut audio.planes {
            for (i, sample) in plane.iter_mut().enumerate() {
                let turns = i as f64 * 15_625.0 / 44_100.0;
                *sample += (turns * std::f64::consts::TAU).sin() as f32 * 0.1;
            }
        }
        assert_eq!(cutoff(&audio), None);
    }

    #[test]
    fn a_round_bitrate_is_not_low_for_coming_out_a_little_under() {
        assert_eq!(low_by_bitrate("mp3", 189), None);
        assert!(low_by_bitrate("mp3", 160).is_some());
        assert_eq!(low_by_bitrate("mp3", 0), None, "not known is not low");
        assert_eq!(low_by_bitrate("flac", 100), None);
        assert_eq!([321, 130, 192, 243].map(named_bitrate), [320, 128, 192, 243]);
    }
}
