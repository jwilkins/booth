//! Working out what is in a track: where the beats are, how it is put
//! together, and where a DJ would want to drop a cue.
//!
//! Everything here is signal processing rather than a model, with one
//! exception. That is a deliberate limit: it runs offline in seconds, it
//! explains itself, and every decision it makes is one the user can see and
//! correct. Where it is weaker than a trained model — telling a sung line from
//! a centred lead, mostly — the documentation says so rather than hoping.
//!
//! The exception is [`style`]: what kind of record a track is cannot be
//! measured, only recognised, so that one is a network. It is kept apart from
//! [`analyze`], which stays the measurement it always was and needs nothing
//! installed; the classifier is run by whoever has the weights.

pub mod cues;
pub mod energy;
pub mod explain;
pub mod features;
pub mod genre_tempo;
pub mod key;
pub mod place;
pub mod ruleset;
pub mod structure;
pub mod style;
pub mod style_classes;
pub mod tempo;

use crate::audio::Audio;
use crate::export::{BeatGrid, Cue, SongStructure};

/// Everything the analysers worked out about one track.
pub struct TrackAnalysis {
    pub grid: BeatGrid,
    /// The tempo the track was tracked at, or zero if no beat was found.
    pub bpm: f64,
    /// How clearly the tempo stood out. Under about 2 is a track the beat
    /// tracker was guessing at.
    pub confidence: f32,
    pub structure: structure::Structure,
    /// A memory cue at the first downbeat, then up to eight hot cues.
    pub cues: Vec<Cue>,
    /// The musical key, or `None` when the track has no tonal centre to find —
    /// a drum tool, say. The confidence is carried on [`key::Detected`].
    pub key: Option<key::Detected>,
    /// How hard the track goes where it goes hardest. See [`peak_intensity`].
    pub intensity: f32,
    /// What the bar lines were placed by. See [`explain`], which is what reads
    /// it.
    pub downbeat: tempo::Downbeat,
    /// The genre that said which octave the tempo is, and what it was heard
    /// at first where it moved it.
    pub octave: Option<tempo::Octave>,
    /// How the record's kind arranges its main drop, which said where the
    /// cues put it: see [`energy::Arranged`].
    pub arranged: energy::Arranged,
}

impl TrackAnalysis {
    /// The phrases, in the form the analysis file stores. `None` when the track
    /// was too short or too uniform to have any.
    pub fn song_structure(&self) -> Option<SongStructure> {
        self.structure.to_song_structure()
    }

    pub fn found_beats(&self) -> bool {
        !self.grid.is_empty()
    }

    /// The key as it should read on the player, e.g. `"8A"`, or empty when
    /// none was found.
    pub fn camelot(&self) -> String {
        self.key.as_ref().map(|k| k.key.camelot()).unwrap_or_default()
    }
}

/// Listen to a track: find the beats, the phrases, and the cue points.
///
/// One pass over the audio for the measurements, then three cheap passes over
/// those. A five-minute track takes a couple of seconds.
pub fn analyze(audio: &Audio) -> TrackAnalysis {
    analyze_at(audio, None)
}

/// The same, at a tempo the user has corrected by hand.
///
/// The beats are still tracked rather than assumed: a tempo says how far apart
/// they are, not where they fall, and putting them in the wrong place is how a
/// grid ends up half a beat out for the whole track.
pub fn analyze_at(audio: &Audio, bpm: Option<f64>) -> TrackAnalysis {
    analyze_drawn(audio, bpm, &crate::export::waveform::analyze(audio).band_detail)
}

/// The same, for a caller that has drawn the track's three-band picture
/// already, which is where the cues find the main drop and the main break.
/// Drawing it takes about as long as the rest of the analysis put together —
/// 370 ms against 600 on a five-minute track — so a caller that wants the
/// picture anyway draws it once.
pub fn analyze_drawn(audio: &Audio, bpm: Option<f64>, bands: &[u8]) -> TrackAnalysis {
    analyze_with_drums(audio, bpm, bands, None, &[])
}

/// The same, for a track with a rendered kit: `drums` is the three-band
/// picture of its drum stem, which finds the breaks the mix's picture cannot.
/// See [`energy::shape_with_drums`]. And `genres`, where the genre is known,
/// is what says which octave its tempo is in — see [`tempo::detect_within`]
/// and [`genre_tempo`] — and how it arranges its main drop: see
/// [`energy::Arranged`].
pub fn analyze_with_drums(
    audio: &Audio,
    bpm: Option<f64>,
    bands: &[u8],
    drums: Option<&[u8]>,
    genres: &[Vec<tempo::Genre>],
) -> TrackAnalysis {
    let measured = features::extract(audio);
    let beats = tempo::detect_within(&measured, bpm, genres);
    let times: Vec<u32> = beats.grid.beats.iter().map(|b| b.time_ms).collect();
    let structure = structure::detect(&measured, &times);
    // Which of the tracked beats is a bar line. The tracker starts wherever it
    // first heard one, so this is 0 to 3 beats in, and nothing downstream can
    // work it out from the times alone.
    let bar_phase = beats.grid.beats.iter().position(|beat| beat.number == 1).unwrap_or(0);
    let heard: Vec<tempo::Genre> = genres.iter().flatten().copied().collect();
    let arranged = energy::Arranged::of_genres(&heard);
    let cues = cues::suggest(&measured, bands, drums, &times, &structure, bar_phase, arranged);
    let key = key::detect(audio);
    let intensity = peak_intensity(&measured);

    TrackAnalysis {
        grid: beats.grid,
        bpm: beats.bpm,
        confidence: beats.confidence,
        structure,
        cues,
        key,
        intensity,
        downbeat: beats.downbeat,
        octave: beats.octave,
        arranged,
    }
}

/// How long a stretch has to hold up before it counts as the track's peak.
///
/// Long enough that a single crash cymbal cannot speak for a record, short
/// enough to sit inside one phrase of a club track — eight bars at 128.
const PEAK_SECS: f64 = 15.0;

/// The onset density of the loudest sustained stretch of a track.
///
/// The peak rather than the average, because what decides where a record sits
/// in a crate is how hard it goes at its best, not how much of it is intro.
/// Measured off the frames rather than off the detected sections, so a track
/// with no grid — and therefore no sections — still gets a reading: not
/// knowing where the bars are is no reason to claim not to know how busy it is.
pub fn peak_intensity(features: &features::Features) -> f32 {
    let density = &features.density;
    if density.is_empty() {
        return 0.0;
    }
    let window = ((PEAK_SECS * features.frame_rate).round() as usize).clamp(1, density.len());

    // A running sum: the envelope of a long track is tens of thousands of
    // frames, and this is asked for once per analysis, not per frame.
    let mut sum: f64 = density[..window].iter().map(|&d| d as f64).sum();
    let mut best = sum;
    for start in 1..=density.len() - window {
        sum += density[start + window - 1] as f64 - density[start - 1] as f64;
        best = best.max(sum);
    }
    (best / window as f64) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A whole track, arranged: quiet intro, drums in, breakdown, drop, outro,
    /// with a centred voice over the second half.
    pub(super) fn track() -> Audio {
        const RATE: u32 = 44_100;
        let bpm = 128.0f32;
        let beat = 60.0 / bpm;
        let bars = 48usize;
        let lead_in = RATE as usize / 2;
        let len = lead_in + (RATE as f32 * beat * (bars * 4) as f32) as usize;
        let mut left = vec![0.0f32; len];
        let mut right = vec![0.0f32; len];
        let two_pi = 2.0 * std::f32::consts::PI;

        for bar in 0..bars {
            // Loud from bar 8, quiet again for the breakdown at 24, back at 32.
            let full = (8..24).contains(&bar) || (32..44).contains(&bar);
            let (kick, hat) = if full { (1.0, 0.25) } else { (0.3, 0.0) };
            for beat_in_bar in 0..4 {
                let start =
                    lead_in + (RATE as f32 * beat * (bar * 4 + beat_in_bar) as f32) as usize;
                for i in 0..(RATE as usize / 4) {
                    let at = start + i;
                    if at >= len {
                        break;
                    }
                    let t = i as f32 / RATE as f32;
                    let sample = kick * (-30.0 * t).exp() * (two_pi * 55.0 * t).sin()
                        + hat * (-60.0 * t).exp() * (two_pi * 9_000.0 * t).sin();
                    left[at] += sample * 0.5;
                    right[at] += sample * 0.5;
                }
            }
        }

        // A wide pad throughout: present, but nowhere near the middle.
        for i in 0..len {
            let t = i as f32 / RATE as f32;
            let pad = 0.2 * (two_pi * 320.0 * t).sin();
            left[i] += pad;
            right[i] -= pad;
        }

        // A centred voice from bar 24: a line of sung notes, two beats each,
        // rather than one continuous tone. Phase is integrated so that the
        // pitch changes cleanly instead of sweeping.
        let notes = [880.0f32, 988.0, 784.0, 880.0, 1046.0, 880.0];
        let mut phase = 0.0f32;
        for note_index in 0.. {
            let first_beat = 24 * 4 + note_index * 2;
            if first_beat >= bars * 4 {
                break;
            }
            let hz = notes[note_index % notes.len()];
            let start = lead_in + (RATE as f32 * beat * first_beat as f32) as usize;
            let length = (RATE as f32 * beat * 1.8) as usize;
            for i in 0..length {
                let at = start + i;
                if at >= len {
                    break;
                }
                phase += two_pi * hz / RATE as f32;
                // Soft either end, so a note is a note and not a click.
                let envelope = (i as f32 / (RATE as f32 * 0.05)).min(1.0)
                    * ((length - i) as f32 / (RATE as f32 * 0.05)).min(1.0);
                let voice = 0.3 * envelope * phase.sin();
                left[at] += voice;
                right[at] += voice;
            }
        }
        Audio::new(RATE, vec![left, right]).unwrap()
    }

    #[test]
    fn a_whole_track_analyses_end_to_end() {
        let analysis = analyze(&track());

        assert!(analysis.found_beats());
        assert!((analysis.bpm - 128.0).abs() < 2.0, "found {:.2} BPM", analysis.bpm);
        assert!(analysis.confidence > 2.0, "confidence {}", analysis.confidence);

        // The arrangement changes at bars 8, 24, 32 and 44, so there should be
        // several sections and the phrases should reach the end of the track.
        assert!(analysis.structure.sections.len() >= 3, "{:?}", analysis.structure.sections);
        let song = analysis.song_structure().unwrap();
        assert_eq!(song.phrases.len(), analysis.structure.sections.len());

        // A memory cue and some hot cues, the hot cues on the grid and none
        // past its last beat, and End where the sound stops, which is not
        // after the record does.
        assert!(!analysis.cues[0].is_hot());
        let hot = analysis.cues.iter().filter(|c| c.is_hot()).count();
        assert!((1..=8).contains(&hot), "{hot} hot cues");
        let last_beat = analysis.grid.beats.last().unwrap().time_ms;
        assert!(analysis.cues.iter().filter(|c| c.is_hot()).all(|c| c.time_ms <= last_beat));
        let audio = track();
        let length_ms = (audio.planes[0].len() as u64 * 1000 / u64::from(audio.sample_rate)) as u32;
        let end = analysis.cues.iter().find(|c| c.comment.as_deref() == Some("End"));
        assert!(end.is_some_and(|end| end.time_ms <= length_ms), "{:?}", analysis.cues);
    }

    #[test]
    fn the_voice_is_found_where_it_comes_in() {
        let analysis = analyze(&track());
        let vocal = analysis
            .cues
            .iter()
            .find(|c| c.comment.as_deref() == Some("vocal"))
            .map(|c| c.time_ms as f64 / 1000.0);
        // The voice starts 24 bars in, which at 128 BPM is 45 seconds.
        if let Some(at) = vocal {
            assert!((at - 45.0).abs() < 4.0, "the vocal cue landed at {at:.1}s");
        }
        // Not finding it is a miss rather than a failure: the section boundary
        // at the same moment may have claimed the cue first.
        assert!(
            analysis.cues.iter().any(|c| (c.time_ms as f64 / 1000.0 - 45.0).abs() < 4.0),
            "nothing was cued where the arrangement changes and the voice enters"
        );
    }

    #[test]
    fn a_track_with_nothing_in_it_analyses_to_nothing() {
        let silence = Audio::new(44_100, vec![vec![0.0; 44_100 * 10]]).unwrap();
        let analysis = analyze(&silence);
        assert!(!analysis.found_beats());
        assert_eq!(analysis.bpm, 0.0);
        assert!(analysis.structure.is_empty());
        assert!(analysis.cues.is_empty());
        assert!(analysis.song_structure().is_none());
    }
}
