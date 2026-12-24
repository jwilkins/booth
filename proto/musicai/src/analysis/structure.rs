//! Working out how a track is put together.
//!
//! The method is Foote's: describe each bar by where its energy sits, compare
//! every bar with every other, and look for the moments where the music stops
//! resembling what came before and starts resembling what comes after. Those
//! moments are the phrase boundaries a CDJ-3000 draws under its waveform.
//!
//! Labelling them is cruder, and deliberately so. Rather than guess at verses
//! and choruses, the labels are the ones a DJ uses about a record — intro,
//! build, drop, break, outro — decided from how loud each section is and which
//! way it is heading. Those map onto the phrase types rekordbox calls a "high
//! mood" track, which is the vocabulary the format offers that fits dance music.

use crate::export::{Mood, Phrase, SongStructure};

use super::features::{Features, BANDS};

/// Bars either side of a candidate boundary that the comparison looks at. Eight
/// is a phrase in most dance music, so a boundary is a point where one
/// eight-bar stretch stops resembling the next.
const KERNEL_BARS: usize = 8;
/// The shortest section worth marking. Anything less is a fill, not a phrase.
const MIN_SECTION_BARS: usize = 8;
/// How much a band has to move across the track, in log energy, before the
/// movement counts as arrangement rather than as noise. One unit is about four
/// decibels; a track that stays inside that is a loop, not an arrangement.
const MIN_VARIATION: f32 = 1.0;
/// How far above the run of the novelty curve a peak has to stand before it is
/// called a boundary, in standard deviations. Some bar is always the most
/// novel; this is what stops that being enough.
const PEAK_PROMINENCE: f32 = 1.0;
/// Boundaries are snapped to this many bars, because arrangements are built in
/// fours and a phrase that starts three and a half bars in is a mistake.
const SNAP_BARS: usize = 4;
const BEATS_PER_BAR: usize = 4;

/// What a section of a track is doing.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Intro,
    /// Energy on the way up: a build.
    Up,
    /// Energy dropped away: a breakdown.
    Down,
    /// The loud part. rekordbox calls it a chorus; a DJ calls it the drop.
    Chorus,
    Outro,
    /// A verse, which is rekordbox's name and never the detector's: a song has
    /// them, and nothing measured here tells one from a build or a break.
    Verse,
}

impl Kind {
    /// The value the format uses for this phrase in a high-mood track.
    fn id(self) -> u16 {
        match self {
            Kind::Intro => 1,
            // That vocabulary has no verse, and a track with one is written in
            // the one that does.
            Kind::Up | Kind::Verse => 2,
            Kind::Down => 3,
            Kind::Chorus => 5,
            Kind::Outro => 6,
        }
    }

    /// And in a mid-mood one, whose words are a song's: intro, six numbered
    /// verses, bridge, chorus, outro.
    ///
    /// `verse` is which verse this is, from 1. There is no build, so one
    /// somebody named on such a track goes as a verse too.
    fn song_id(self, verse: u16) -> u16 {
        match self {
            Kind::Intro => 1,
            Kind::Verse | Kind::Up => 1 + verse.clamp(1, 6),
            Kind::Down => 8,
            Kind::Chorus => 9,
            Kind::Outro => 10,
        }
    }

    /// What to call it on a cue point.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Intro => "intro",
            Kind::Up => "build",
            Kind::Down => "break",
            Kind::Chorus => "drop",
            Kind::Outro => "outro",
            Kind::Verse => "verse",
        }
    }

    /// Why a section came out with this name, in the words the code decides by.
    ///
    /// Kept beside [`label`], which is the function that actually decides, so
    /// that the two cannot drift: an explanation of a rule that has since
    /// changed is worse than no explanation.
    ///
    /// Every threshold here is against the track's own range, which is the
    /// thing worth saying out loud — a record that never takes its drums out
    /// still has a quietest part, and that part is its breakdown.
    pub fn rules(self) -> &'static str {
        match self {
            Kind::Intro => {
                "The first section of the record, whatever it sounds like. Where a player parks \
                 when the track loads."
            }
            Kind::Up => {
                "Busier than the section before it, or quieter than the one after it: energy on \
                 the way somewhere. Measured as a rise of a tenth of the track's range behind, \
                 or a fifth ahead."
            }
            Kind::Down => {
                "In the quietest third of the track, or level with its neighbours and not \
                 heading anywhere. The quietest parts are breaks even when a drop follows \
                 \u{2014} what matters about the section is that everything went away."
            }
            Kind::Chorus => {
                "In the busiest third of the track. The format calls this a chorus; the \
                 markers call it a drop."
            }
            Kind::Outro => {
                "The last section, and in the quieter half of the track. A record that ends on \
                 its loudest passage ends on a drop instead, because that is what it is."
            }
            Kind::Verse => {
                "rekordbox calls it a verse, or somebody named it one. Booth's own analysis \
                 never does."
            }
        }
    }

    /// How the number every threshold above is measured against is arrived at.
    pub const MEASURE: &'static str = "Busyness is onset strength with the bottom of the \
                                       spectrum counted twice \u{2014} a section with drums in \
                                       it is a different section \u{2014} averaged over the \
                                       section and placed in the track's own quietest-to-\
                                       loudest range.";

    /// And back from the number the format stores, which means different
    /// things in different moods: 5 is the chorus of a high-mood track and
    /// the fourth verse of a mid-mood one.
    ///
    /// The low mood numbers its verses another way — three kinds of verse 1,
    /// then three of verse 2 — over the same range, so the two read alike
    /// here, where a verse is a verse. A bridge is where a song goes away
    /// before it comes back, which is this program's break.
    pub fn from_id(mood: Mood, id: u16) -> Option<Self> {
        match (mood, id) {
            (_, 1) => Some(Kind::Intro),
            (Mood::High, 2) => Some(Kind::Up),
            (Mood::High, 3) => Some(Kind::Down),
            (Mood::High, 5) => Some(Kind::Chorus),
            (Mood::High, 6) => Some(Kind::Outro),
            (Mood::High, _) => None,
            (Mood::Mid | Mood::Low, 2..=7) => Some(Kind::Verse),
            (Mood::Mid | Mood::Low, 8) => Some(Kind::Down),
            (Mood::Mid | Mood::Low, 9) => Some(Kind::Chorus),
            (Mood::Mid | Mood::Low, 10) => Some(Kind::Outro),
            (Mood::Mid | Mood::Low, _) => None,
        }
    }

    /// And back again, for sections that have been round a library and come
    /// back as the words the strip shows.
    pub fn from_label(label: &str) -> Option<Self> {
        match label {
            "intro" => Some(Kind::Intro),
            "build" => Some(Kind::Up),
            "break" => Some(Kind::Down),
            "drop" => Some(Kind::Chorus),
            "outro" => Some(Kind::Outro),
            "verse" => Some(Kind::Verse),
            _ => None,
        }
    }
}

/// One stretch of a track, measured in beats from the first one.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Section {
    /// Beat number the section starts on, counting the first beat as 1.
    pub start_beat: u16,
    /// Beat number the next section starts on.
    pub end_beat: u16,
    pub kind: Kind,
    /// How much is happening: the mean onset strength over the section.
    ///
    /// Not the level. A pad can be louder than a kick drum and still be the
    /// quiet part of a record; what separates a drop from a breakdown is how
    /// much is being played, and that is what the onset envelope measures.
    pub intensity: f32,
}

/// How a whole track is put together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Structure {
    pub sections: Vec<Section>,
}

impl Structure {
    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    /// The same sections, given in milliseconds by something that kept them
    /// rather than measured them, placed against a grid.
    ///
    /// A collection keeps where a section starts, not which beat that was: the
    /// position in the record survives the grid being measured again and a beat
    /// number does not. So the beat number is worked out here, against the grid
    /// actually being written. A section whose name is not one of [`Kind`]'s is
    /// dropped rather than guessed at — a strip with a hole in it is better
    /// than one that says the wrong thing about where the drop is.
    ///
    /// The intensity comes out zero. Nothing downstream of here reads it: it is
    /// what [`label`] decided a section's name with, and by this point the name
    /// has already been decided by a person.
    pub fn from_parts(parts: &[crate::export::Part], beat_times: &[u32]) -> Self {
        let at = |ms: u32| -> u16 {
            match beat_times.iter().rposition(|&beat| beat <= ms) {
                Some(index) => (index + 1).min(u16::MAX as usize - 1) as u16,
                None => 1,
            }
        };
        let sections = parts
            .iter()
            .filter_map(|part| {
                let kind = Kind::from_label(&part.kind)?;
                let start_beat = at(part.start_ms);
                Some(Section {
                    start_beat,
                    end_beat: at(part.end_ms).max(start_beat + 1),
                    kind,
                    intensity: 0.0,
                })
            })
            .collect();
        Self { sections }
    }

    /// The form the analysis files store, ready to be written into `PSSI`.
    pub fn to_song_structure(&self) -> Option<SongStructure> {
        let last = self.sections.last()?;
        // A track with verses came from rekordbox in its song vocabulary, and
        // goes back in it: in the other its verses would come home as builds.
        if self.sections.iter().any(|section| section.kind == Kind::Verse) {
            let mut verse = 0;
            return Some(SongStructure {
                mood: Mood::Mid,
                end_beat: last.end_beat,
                bank: 0,
                phrases: self
                    .sections
                    .iter()
                    .map(|section| {
                        verse += u16::from(matches!(section.kind, Kind::Verse | Kind::Up));
                        Phrase {
                            beat: section.start_beat,
                            kind: section.kind.song_id(verse),
                            variant: 1,
                        }
                    })
                    .collect(),
            });
        }
        let variants = self.variants();
        Some(SongStructure {
            mood: Mood::High,
            end_beat: last.end_beat,
            bank: 0,
            phrases: self
                .sections
                .iter()
                .zip(variants)
                .map(|(s, variant)| Phrase { beat: s.start_beat, kind: s.kind.id(), variant })
                .collect(),
        })
    }

    /// Which numbered variant each section is drawn as on a player.
    ///
    /// A record with four drops used to read "CHORUS 2" four times, which is a
    /// strip that names the kind of every section and distinguishes none of
    /// them — and a strip you cannot tell apart at a glance is one nobody
    /// looks at twice in a booth. The format has the numbers for exactly this,
    /// so they are used to say something true rather than left at the value
    /// that happens to be zero.
    ///
    /// What they say is loudness, which is the one thing about a section a DJ
    /// reads a strip for: **the big ones are 1 and the lesser ones are 2.**
    /// Split at the middle of that kind's own range rather than at a fixed
    /// level, because a record whose drops are all within a decibel of each
    /// other should still have its biggest marked.
    ///
    /// Two exceptions, each because the number means something else there.
    /// A down has no variants at all. And the last section of the track is
    /// Outro 1 whatever its loudness, because the end of the record is a thing
    /// worth finding and it is the only outro that is one.
    fn variants(&self) -> Vec<u8> {
        let middle = |kind: Kind| -> Option<f32> {
            let mut of: Vec<f32> =
                self.sections.iter().filter(|s| s.kind == kind).map(|s| s.intensity).collect();
            if of.len() < 2 {
                return None;
            }
            of.sort_by(f32::total_cmp);
            Some((of[0] + of[of.len() - 1]) / 2.0)
        };
        let (choruses, ups) = (middle(Kind::Chorus), middle(Kind::Up));

        let last = self.sections.len().saturating_sub(1);
        self.sections
            .iter()
            .enumerate()
            .map(|(at, section)| match section.kind {
                // Only one of them is the end of the record.
                Kind::Outro if at == last => 1,
                Kind::Outro => 2,
                // The first intro is the start; a later one is a return to it.
                Kind::Intro => match self.sections[..at].iter().any(|s| s.kind == Kind::Intro) {
                    true => 2,
                    false => 1,
                },
                Kind::Chorus => loud_or_not(section.intensity, choruses),
                Kind::Up => loud_or_not(section.intensity, ups),
                Kind::Down | Kind::Verse => 1,
            })
            .collect()
    }
}

/// 1 for a section at or above the middle of its kind's range, 2 below it.
///
/// With no middle — one section of that kind in the whole track, or none —
/// there is nothing to be louder *than*, and the single one is the one that
/// matters, so it is a 1.
fn loud_or_not(intensity: f32, middle: Option<f32>) -> u8 {
    match middle {
        Some(middle) if intensity < middle => 2,
        _ => 1,
    }
}

/// Find the sections of a track, given where its beats are.
///
/// `beat_times` is in milliseconds, as the grid stores them. Returns an empty
/// structure when there is not enough track to say anything: fewer than a
/// couple of phrases, or no beats at all.
pub fn detect(features: &Features, beat_times: &[u32]) -> Structure {
    let (bars, variation) = bar_features(features, beat_times);
    if bars.len() < KERNEL_BARS * 2 {
        return Structure::default();
    }

    // A track whose spectrum never moves has one section, however long it is.
    // Standardising the bars would otherwise magnify the difference between
    // one identical bar and the next into a convincing arrangement.
    let novelty =
        if variation < MIN_VARIATION { vec![0.0; bars.len()] } else { novelty_curve(&bars) };
    let boundaries = pick_boundaries(&novelty, bars.len());
    let intensities = bar_intensity(features, beat_times, bars.len());

    let mut sections = Vec::with_capacity(boundaries.len());
    for (i, &start) in boundaries.iter().enumerate() {
        let end = boundaries.get(i + 1).copied().unwrap_or(bars.len());
        let intensity = mean(&intensities[start..end]);
        sections.push(Section {
            start_beat: (start * BEATS_PER_BAR) as u16 + 1,
            end_beat: (end * BEATS_PER_BAR) as u16 + 1,
            // Provisional; the pass below needs every section measured first.
            kind: Kind::Down,
            intensity,
        });
    }
    label(&mut sections);
    Structure { sections }
}

/// One vector per bar: mean band energy across its beats, then standardised per
/// band so that a comparison is about the shape of the spectrum rather than how
/// loud the bar happened to be.
fn bar_features(features: &Features, beat_times: &[u32]) -> (Vec<[f32; BANDS]>, f32) {
    if beat_times.len() < BEATS_PER_BAR + 1 || features.frames() == 0 {
        return (Vec::new(), 0.0);
    }
    let mut bars = Vec::new();
    for bar in beat_times.chunks(BEATS_PER_BAR) {
        let (Some(&first), Some(&last)) = (bar.first(), bar.last()) else { continue };
        if bar.len() < BEATS_PER_BAR {
            break;
        }
        let from = features.frame_at(first as f64 / 1000.0);
        let to = features.frame_at(last as f64 / 1000.0).max(from + 1);
        let mut mean = [0.0f32; BANDS];
        let mut counted = 0usize;
        for frame in from..to.min(features.frames()) {
            for (band, value) in features.band_frame(frame).iter().enumerate() {
                mean[band] += value;
            }
            counted += 1;
        }
        if counted == 0 {
            continue;
        }
        for value in &mut mean {
            *value /= counted as f32;
        }
        bars.push(mean);
    }
    let variation = standardise(&mut bars);
    (bars, variation)
}

/// Put every band on the same footing across the track, so a band that barely
/// moves cannot dominate the comparison and one that swings wildly cannot be
/// drowned out.
///
/// Returns how far the most variable band moved before that was done, which is
/// the only measure of whether there was anything to standardise.
fn standardise(bars: &mut [[f32; BANDS]]) -> f32 {
    if bars.is_empty() {
        return 0.0;
    }
    let mut widest = 0.0f32;
    for band in 0..BANDS {
        let values: Vec<f32> = bars.iter().map(|b| b[band]).collect();
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        let deviation =
            (values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / values.len() as f32).sqrt();
        widest = widest.max(deviation);
        let scale = if deviation > f32::EPSILON { 1.0 / deviation } else { 0.0 };
        for bar in bars.iter_mut() {
            bar[band] = (bar[band] - mean) * scale;
        }
    }
    widest
}

/// How much of a change each bar is, by Foote's checkerboard: the similarity
/// within the bars before and within the bars after, minus the similarity
/// across the divide. High where the music turns a corner.
fn novelty_curve(bars: &[[f32; BANDS]]) -> Vec<f32> {
    let mut novelty = vec![0.0f32; bars.len()];
    #[allow(clippy::needless_range_loop)] // `centre` is a bar number, not just an index
    for centre in KERNEL_BARS..bars.len().saturating_sub(KERNEL_BARS) {
        let before = centre - KERNEL_BARS..centre;
        let after = centre..centre + KERNEL_BARS;
        let mut same = 0.0f32;
        let mut across = 0.0f32;
        for i in before.clone() {
            for j in before.clone() {
                same += similarity(&bars[i], &bars[j]);
            }
            for j in after.clone() {
                across += similarity(&bars[i], &bars[j]);
            }
        }
        for i in after.clone() {
            for j in after.clone() {
                same += similarity(&bars[i], &bars[j]);
            }
        }
        novelty[centre] = (same - 2.0 * across) / (KERNEL_BARS * KERNEL_BARS) as f32;
    }
    novelty
}

fn similarity(a: &[f32; BANDS], b: &[f32; BANDS]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm_a < f32::EPSILON || norm_b < f32::EPSILON {
        0.0
    } else {
        dot / (norm_a * norm_b)
    }
}

/// Turn the novelty curve into a list of bars where a section starts. Always
/// includes bar zero: a track begins with a section whether or not anything
/// changed to start it.
fn pick_boundaries(novelty: &[f32], bars: usize) -> Vec<usize> {
    // The kernel cannot reach the ends of the track, so those bars are zero and
    // would drag the threshold down if they were counted.
    let measured: Vec<f32> =
        novelty[KERNEL_BARS..novelty.len().saturating_sub(KERNEL_BARS)].to_vec();
    if measured.is_empty() {
        return vec![0];
    }
    let mean = measured.iter().sum::<f32>() / measured.len() as f32;
    let deviation =
        (measured.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / measured.len() as f32).sqrt();
    let threshold = mean + PEAK_PROMINENCE * deviation;

    let mut candidates: Vec<(usize, f32)> = (1..novelty.len().saturating_sub(1))
        .filter(|&i| novelty[i] > novelty[i - 1] && novelty[i] >= novelty[i + 1])
        .map(|i| (i, novelty[i]))
        .collect();
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut chosen = vec![0usize];
    for (bar, strength) in candidates {
        if strength <= 0.0 || strength < threshold {
            continue;
        }
        let snapped = (bar + SNAP_BARS / 2) / SNAP_BARS * SNAP_BARS;
        if snapped == 0 || snapped + MIN_SECTION_BARS > bars {
            continue;
        }
        if chosen.iter().any(|&other| snapped.abs_diff(other) < MIN_SECTION_BARS) {
            continue;
        }
        chosen.push(snapped);
    }
    chosen.sort_unstable();
    chosen
}

fn bar_intensity(features: &Features, beat_times: &[u32], bars: usize) -> Vec<f32> {
    (0..bars)
        .map(|bar| {
            let first = beat_times[bar * BEATS_PER_BAR];
            let last = beat_times
                .get((bar + 1) * BEATS_PER_BAR)
                .copied()
                .unwrap_or_else(|| *beat_times.last().unwrap());
            let from = features.frame_at(first as f64 / 1000.0);
            let to = features.frame_at(last as f64 / 1000.0).max(from + 1);
            let frames = to.min(features.frames());
            // Onset strength, with the bottom of the spectrum counted twice:
            // a section with drums in it is a different section.
            mean(&features.flux[from..frames]) + mean(&features.low_flux[from..frames])
        })
        .collect()
}

/// Name each section from how busy it is and which way the track is going.
///
/// Everything is relative to the track's own range, because a record that never
/// takes the drums out still has a loudest part and a quietest one.
fn label(sections: &mut [Section]) {
    let Some(least) = sections.iter().map(|s| s.intensity).reduce(f32::min) else { return };
    let most = sections.iter().map(|s| s.intensity).fold(f32::MIN, f32::max);
    let range = (most - least).max(f32::EPSILON);
    let place = |section: &Section| (section.intensity - least) / range;

    let last = sections.len() - 1;
    for i in 0..sections.len() {
        let position = place(&sections[i]);
        let rising = i > 0 && position > place(&sections[i - 1]) + 0.1;
        let next_is_busier = i < last && place(&sections[i + 1]) > position + 0.2;

        // The last section is an outro only if it sounds like one. A track that
        // ends on its loudest passage ends on a drop, and calling that an outro
        // would put the wrong colour on the wrong cue.
        let ends_quietly = position < 0.5;

        sections[i].kind = if i == 0 {
            Kind::Intro
        } else if i == last && ends_quietly {
            Kind::Outro
        } else if position > 0.66 {
            Kind::Chorus
        } else if position < 0.33 {
            // The quietest parts are breakdowns even when a drop follows, which
            // is what a DJ means by the word: the interesting thing about that
            // section is that everything went away.
            Kind::Down
        } else if next_is_busier || rising {
            Kind::Up
        } else {
            Kind::Down
        };
    }
}

fn mean(values: &[f32]) -> f32 {
    if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f32>() / values.len() as f32
    }
}

#[cfg(test)]
mod tests {
    mod sections_a_collection_kept {
        use super::super::*;
        use crate::export::Part;

        /// Half-second beats, so a bar is two seconds.
        fn beats(count: usize) -> Vec<u32> {
            (0..count).map(|i| i as u32 * 500).collect()
        }

        fn part(start_ms: u32, end_ms: u32, kind: &str) -> Part {
            Part { start_ms, end_ms, kind: kind.to_string() }
        }

        /// A track of sections, each with its loudness, as the detector
        /// leaves them.
        fn made(of: &[(Kind, f32)]) -> Structure {
            Structure {
                sections: of
                    .iter()
                    .enumerate()
                    .map(|(at, (kind, intensity))| Section {
                        start_beat: at as u16 * 32 + 1,
                        end_beat: at as u16 * 32 + 33,
                        kind: *kind,
                        intensity: *intensity,
                    })
                    .collect(),
            }
        }

        fn drawn_as(structure: &Structure) -> Vec<(u16, u8)> {
            structure
                .to_song_structure()
                .unwrap()
                .phrases
                .iter()
                .map(|phrase| (phrase.kind, phrase.variant))
                .collect()
        }

        #[test]
        fn the_big_drops_are_told_apart_from_the_lesser_ones() {
            // What this is for, photographed on a real player: a record with
            // four drops drew "CHORUS 2" four times. The strip named the kind
            // of every section and distinguished none of them.
            let structure = made(&[
                (Kind::Intro, 0.2),
                (Kind::Chorus, 0.9),
                (Kind::Down, 0.3),
                (Kind::Chorus, 0.4),
                (Kind::Chorus, 1.0),
                (Kind::Outro, 0.2),
            ]);
            let drawn = drawn_as(&structure);

            assert_eq!(
                drawn,
                vec![(1, 1), (5, 1), (3, 1), (5, 2), (5, 1), (6, 1)],
                "the quiet chorus should be a 2 and the loud ones 1s"
            );
        }

        #[test]
        fn a_track_with_one_drop_calls_it_the_first_one() {
            // Nothing to be louder than, and the one there is matters.
            let drawn = drawn_as(&made(&[(Kind::Intro, 0.2), (Kind::Chorus, 0.8)]));
            assert_eq!(drawn, vec![(1, 1), (5, 1)]);
        }

        #[test]
        fn the_end_of_the_record_is_the_outro_that_counts() {
            // An outro in the middle of a track is the detector seeing a lull;
            // the one at the end is the end, and it is worth finding.
            let drawn =
                drawn_as(&made(&[(Kind::Outro, 0.9), (Kind::Chorus, 0.9), (Kind::Outro, 0.1)]));
            assert_eq!(drawn, vec![(6, 2), (5, 1), (6, 1)]);
        }

        #[test]
        fn a_second_intro_is_a_return_rather_than_the_start() {
            let drawn =
                drawn_as(&made(&[(Kind::Intro, 0.2), (Kind::Chorus, 0.9), (Kind::Intro, 0.2)]));
            assert_eq!(drawn, vec![(1, 1), (5, 1), (1, 2)]);
        }

        #[test]
        fn every_kind_a_song_has_goes_out_and_comes_back_as_itself() {
            let kinds = [
                Kind::Intro,
                Kind::Verse,
                Kind::Chorus,
                Kind::Verse,
                Kind::Down,
                Kind::Chorus,
                Kind::Outro,
            ];
            for kinds in [&kinds[..], &[Kind::Intro, Kind::Up, Kind::Chorus, Kind::Down]] {
                let sections: Vec<(Kind, f32)> = kinds.iter().map(|&kind| (kind, 0.5)).collect();
                let song = made(&sections).to_song_structure().unwrap();
                let back: Vec<Kind> = song
                    .phrases
                    .iter()
                    .map(|phrase| Kind::from_id(song.mood, phrase.kind).unwrap())
                    .collect();
                assert_eq!(back, kinds);
            }
        }

        #[test]
        fn a_number_means_what_it_means_in_the_tracks_own_mood() {
            assert_eq!(Kind::from_id(Mood::High, 5), Some(Kind::Chorus));
            assert_eq!(Kind::from_id(Mood::Mid, 5), Some(Kind::Verse));
            assert_eq!(Kind::from_id(Mood::Low, 9), Some(Kind::Chorus));
            assert_eq!(Kind::from_id(Mood::High, 9), None);
            for mood in [Mood::Mid, Mood::Low] {
                assert!((1..=10).all(|id| Kind::from_id(mood, id).is_some()), "{mood:?}");
            }
        }

        #[test]
        fn nothing_is_ever_written_as_the_variant_that_wants_extra_beats() {
            // "Up 3" carries beat numbers inside the phrase for lighting
            // changes, and this writes none of them.
            let drawn = drawn_as(&made(&[(Kind::Up, 0.1), (Kind::Up, 0.5), (Kind::Up, 0.9)]));
            assert!(drawn.iter().all(|(_, variant)| *variant <= 2), "{drawn:?}");
        }

        #[test]
        fn milliseconds_become_the_beat_numbers_the_file_wants() {
            let parts = vec![part(0, 16_000, "intro"), part(16_000, 32_000, "drop")];
            let found = Structure::from_parts(&parts, &beats(64));

            assert_eq!(found.sections.len(), 2);
            // Beat numbers count the first beat as 1, so 16 s at two beats a
            // second is beat 33.
            assert_eq!(found.sections[0].start_beat, 1);
            assert_eq!(found.sections[0].end_beat, 33);
            assert_eq!(found.sections[1].start_beat, 33);
            assert_eq!(found.sections[1].kind, Kind::Chorus);
        }

        #[test]
        fn a_boundary_between_two_beats_takes_the_one_before_it() {
            // A section starts where it starts. Rounding forward would put its
            // first beat inside the section before it.
            let parts = vec![part(1_800, 4_000, "build")];
            let found = Structure::from_parts(&parts, &beats(16));
            assert_eq!(found.sections[0].start_beat, 4, "1.8 s is three and a half beats in");
        }

        #[test]
        fn a_name_the_format_has_no_phrase_for_is_dropped_rather_than_guessed() {
            let parts = vec![
                part(0, 4_000, "intro"),
                part(4_000, 8_000, "chorus"),
                part(8_000, 12_000, "outro"),
            ];
            let found = Structure::from_parts(&parts, &beats(32));

            let kinds: Vec<Kind> = found.sections.iter().map(|s| s.kind).collect();
            assert_eq!(kinds, vec![Kind::Intro, Kind::Outro], "{:?}", found.sections);
        }

        #[test]
        fn every_section_ends_after_it_starts() {
            // A section shorter than a beat would otherwise come out inverted,
            // and the format has no way to say that.
            let parts = vec![part(1_000, 1_100, "drop")];
            let found = Structure::from_parts(&parts, &beats(16));
            assert!(found.sections[0].end_beat > found.sections[0].start_beat);
        }

        #[test]
        fn sections_with_no_grid_to_place_them_against_all_land_on_the_first_beat() {
            // Not useful, but not a panic and not an inverted section either.
            let found = Structure::from_parts(&[part(0, 4_000, "intro")], &[]);
            assert_eq!(found.sections[0].start_beat, 1);
            assert_eq!(found.sections[0].end_beat, 2);
        }

        #[test]
        fn what_comes_out_is_what_the_analysis_file_writes() {
            let parts = vec![part(0, 16_000, "intro"), part(16_000, 32_000, "drop")];
            let song = Structure::from_parts(&parts, &beats(64)).to_song_structure().unwrap();
            assert_eq!(song.phrases.len(), 2);
            assert_eq!(song.phrases[0].beat, 1);
            assert_eq!(song.phrases[1].beat, 33);
            // The grid has 64 beats and the last one is at 31.5 s, so a
            // section running to 32 s ends on the last beat there is.
            assert_eq!(song.end_beat, 64);
        }
    }

    use super::super::{features, tempo};
    use super::*;
    use crate::audio::Audio;

    const RATE: u32 = 44_100;
    const BPM: f64 = 120.0;

    /// Build a track section by section. Each entry is a number of bars and a
    /// description of what plays: `(bars, kick_gain, bass_gain, lead_gain,
    /// hat_gain)`. That is enough for the spectrum to change shape between
    /// sections, which is what the detector looks for.
    fn arrangement(sections: &[(usize, f32, f32, f32, f32)]) -> Audio {
        let beat = 60.0 / BPM;
        let total_bars: usize = sections.iter().map(|s| s.0).sum();
        let lead_in = RATE as usize / 2;
        let len = lead_in + (RATE as f64 * beat * (total_bars * 4) as f64) as usize;
        let mut plane = vec![0.0f32; len];

        let mut bar = 0usize;
        for &(bars, kick, bass, lead, hat) in sections {
            for _ in 0..bars {
                for beat_in_bar in 0..4 {
                    let start =
                        lead_in + (RATE as f64 * beat * (bar * 4 + beat_in_bar) as f64) as usize;
                    for i in 0..(RATE as usize / 4) {
                        let at = start + i;
                        if at >= len {
                            break;
                        }
                        let t = i as f32 / RATE as f32;
                        let two_pi = 2.0 * std::f32::consts::PI;
                        let mut sample = kick * (-30.0 * t).exp() * (two_pi * 55.0 * t).sin();
                        sample += bass * (two_pi * 110.0 * t).sin() * (-2.0 * t).exp();
                        sample += lead * (two_pi * 1_400.0 * t).sin() * (-3.0 * t).exp();
                        sample += hat * (-60.0 * t).exp() * (two_pi * 9_000.0 * t).sin();
                        plane[at] += sample * 0.5;
                    }
                }
                bar += 1;
            }
        }
        Audio::new(RATE, vec![plane.clone(), plane]).unwrap()
    }

    fn analyse(audio: &Audio) -> (Structure, Vec<u32>) {
        let f = features::extract(audio);
        let beats = tempo::detect(&f);
        let times: Vec<u32> = beats.grid.beats.iter().map(|b| b.time_ms).collect();
        (detect(&f, &times), times)
    }

    /// Which bar each section starts on, counting from the first beat.
    fn section_bars(structure: &Structure) -> Vec<usize> {
        structure.sections.iter().map(|s| (s.start_beat as usize - 1) / 4).collect()
    }

    #[test]
    fn a_track_that_never_changes_is_one_section() {
        let (structure, _) = analyse(&arrangement(&[(32, 1.0, 0.5, 0.3, 0.2)]));
        assert_eq!(structure.sections.len(), 1, "{:?}", section_bars(&structure));
    }

    #[test]
    fn a_breakdown_is_found_where_it_happens() {
        // Sixteen bars of everything, sixteen with the drums gone, sixteen back.
        let (structure, _) = analyse(&arrangement(&[
            (16, 1.0, 0.5, 0.3, 0.25),
            (16, 0.0, 0.4, 0.3, 0.0),
            (16, 1.0, 0.5, 0.3, 0.25),
        ]));

        let bars = section_bars(&structure);
        assert!(structure.sections.len() >= 3, "found only {bars:?}");
        // The two boundaries should be close to bars 16 and 32. The beat
        // tracker starts its grid a little before the first click, so allow a
        // bar of slack either way.
        assert!(bars.iter().any(|&b| b.abs_diff(16) <= 4), "no boundary near bar 16: {bars:?}");
        assert!(bars.iter().any(|&b| b.abs_diff(32) <= 4), "no boundary near bar 32: {bars:?}");
    }

    #[test]
    fn the_first_section_is_an_intro_and_the_last_an_outro() {
        let (structure, _) = analyse(&arrangement(&[
            (16, 0.4, 0.2, 0.0, 0.1),
            (16, 1.0, 0.6, 0.4, 0.3),
            (16, 0.3, 0.2, 0.0, 0.1),
        ]));
        assert_eq!(structure.sections.first().unwrap().kind, Kind::Intro);
        assert_eq!(structure.sections.last().unwrap().kind, Kind::Outro);
    }

    #[test]
    fn the_loudest_middle_section_is_the_drop() {
        let (structure, _) = analyse(&arrangement(&[
            (16, 0.3, 0.2, 0.0, 0.1),
            (16, 1.0, 0.8, 0.5, 0.4),
            (16, 0.2, 0.2, 0.0, 0.05),
            (16, 1.0, 0.8, 0.5, 0.4),
            (16, 0.3, 0.2, 0.0, 0.1),
        ]));
        let drops = structure.sections.iter().filter(|s| s.kind == Kind::Chorus).count();
        assert!(drops >= 1, "no drop in {:?}", structure.sections);
        // And the quiet stretch between them is not one.
        let quietest =
            structure.sections.iter().min_by(|a, b| a.intensity.total_cmp(&b.intensity)).unwrap();
        assert_ne!(quietest.kind, Kind::Chorus);
    }

    #[test]
    fn sections_are_whole_bars_and_do_not_overlap() {
        let (structure, times) = analyse(&arrangement(&[
            (16, 1.0, 0.5, 0.3, 0.25),
            (16, 0.0, 0.4, 0.3, 0.0),
            (16, 1.0, 0.5, 0.3, 0.25),
        ]));
        for pair in structure.sections.windows(2) {
            assert_eq!(pair[0].end_beat, pair[1].start_beat);
        }
        for section in &structure.sections {
            assert_eq!((section.start_beat - 1) % 4, 0, "a phrase started mid-bar");
            assert!(section.end_beat > section.start_beat);
            assert!(section.end_beat as usize <= times.len() + 4);
        }
    }

    #[test]
    fn a_track_with_no_beats_has_no_structure() {
        let f = features::extract(&arrangement(&[(8, 1.0, 0.5, 0.3, 0.2)]));
        assert!(detect(&f, &[]).is_empty());
    }

    #[test]
    fn a_track_too_short_to_have_phrases_has_none() {
        let (structure, _) = analyse(&arrangement(&[(4, 1.0, 0.5, 0.3, 0.2)]));
        assert!(structure.is_empty());
    }

    #[test]
    fn the_song_structure_carries_every_phrase_in_order() {
        let (structure, _) = analyse(&arrangement(&[
            (16, 0.3, 0.2, 0.0, 0.1),
            (16, 1.0, 0.8, 0.5, 0.4),
            (16, 0.3, 0.2, 0.0, 0.1),
        ]));
        let song = structure.to_song_structure().unwrap();

        assert_eq!(song.mood, Mood::High);
        assert_eq!(song.phrases.len(), structure.sections.len());
        assert_eq!(song.phrases[0].beat, 1);
        assert_eq!(song.end_beat, structure.sections.last().unwrap().end_beat);
        for pair in song.phrases.windows(2) {
            assert!(pair[1].beat > pair[0].beat);
        }
    }
}
