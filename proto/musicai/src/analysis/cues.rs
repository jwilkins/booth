//! Deciding where the cue points go.
//!
//! A cue is worth setting where something changes and where the voice comes in.
//! The first of those falls out of the phrase analysis; the second needs a
//! measurement of its own, and gets an honest one: energy that is both centred
//! in the stereo image and in the range a voice occupies. That finds a sung
//! line entering over a backing. It will also fire on a centred lead synth,
//! which is the limit of what can be told without separating the stems — and
//! separating them is minutes a track, not milliseconds.
//!
//! Everything lands on a beat, and on a downbeat where there is one close by,
//! because a cue half a beat early is worse than no cue at all.

use crate::export::{Cue, Rgb};

use super::features::Features;
use super::structure::{Kind, Structure};

/// A player has eight hot cues, A through H.
pub(super) const HOT_CUES: usize = 8;

/// G and H: a loop on each of the record's last two phrases, H on the last
/// and G on the one before it (rule 8.5 of `docs/cue-rules.md`).
///
/// Asked for by the owner: the way out of a record is where a DJ wants to
/// hold it while the next one comes in, and a loop already set on the last
/// phrases is that held without reaching for the loop buttons mid-mix. Held
/// for that on every record, like B and D: a record with one phrase has its
/// loop on H and G empty, rather than G given to something that would mean
/// something else on the next record.
const LOOP_LETTERS: [u8; 2] = [7, 8];

/// How long G and H's loops run, in bars. Asked for: two.
pub const LOOP_BARS: usize = 2;

/// The four buttons that mean the same thing on every record, so that they
/// are pressed without being looked for: A the hook, B the main break, C the
/// second line the room sings, D the main drop.
///
/// Each is held for what it is for: a hook on C one night and on A the next is
/// a button that has to be read before it is pressed, which is the thing
/// fixing them is for. B and D are left empty on a record that has no break or
/// drop. A and C, on a record with no line for them, go to a build and an
/// instrumental stretch instead (rule 6.6): a record with no words still has
/// eight buttons' worth of use in it, and that was chosen over a blank A that
/// meant the same thing everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// The line the room sings, where it is sung outside a drop.
    Hook,
    /// The deepest break: where a second record has the most room.
    MainBreak,
    /// The line the record repeats second most, where it places best: the
    /// second line the room sings, after the hook.
    ///
    /// Not the hook again, which is what this was — the hook sung in a drop.
    /// Two buttons on one line is the complaint a line having one button
    /// answers, and a set wants a second line to lay over another record as
    /// much as it wants the first.
    SecondLine,
    /// The drop after the breakdown: see [`super::energy::Shape::main_drop`].
    MainDrop,
}

impl Slot {
    /// The button: 1 for A.
    pub fn letter(self) -> u8 {
        match self {
            Slot::Hook => 1,
            Slot::MainBreak => 2,
            Slot::SecondLine => 3,
            Slot::MainDrop => 4,
        }
    }

    /// Which keeps its button when two would be within [`APART_BARS`]: lower
    /// first. The hook always; then the main drop, the main break, and the
    /// second line.
    fn precedence(self) -> u8 {
        match self {
            Slot::Hook => 0,
            Slot::MainDrop => 1,
            Slot::MainBreak => 2,
            Slot::SecondLine => 3,
        }
    }

    /// All four, A first.
    pub const ALL: [Slot; 4] = [Slot::Hook, Slot::MainBreak, Slot::SecondLine, Slot::MainDrop];
}

/// What the other four buttons, E to H, are for, in the order they are filled:
/// rule 8.1 of `docs/cue-rules.md`.
///
/// A fixed order rather than a ranking, because what a DJ remixing a record
/// live reaches for is a set: the build before the drop, room for another
/// record's vocal, and another line the room sings. Ranking the arrangement
/// against the words produced sets that were all of one or all of the other.
/// A role nothing on the record fills is skipped, and the button goes to the
/// rest by worth — a drop other than the main one before a second break.
///
/// A way in and a way out, the intro and the outro, were the first two, and
/// are not roles any more: a button reserved for each was two of the four
/// spent on the ends of the record. They still take a button left over, by
/// what they are worth.
#[derive(Clone, Copy, Debug)]
enum Role {
    /// A build before a drop, to ride into it live.
    PreDrop,
    /// Eight bars or more with nothing sung: room for another record's vocal.
    Instrumental,
    /// The next most repeated line: the highest-ranked one no other button
    /// has. See rule 7.4.
    NextLine,
}

/// The roles, in the order they are filled. See [`Role`].
const ORDER: [Role; 3] = [Role::PreDrop, Role::Instrumental, Role::NextLine];
/// How long the voice has to keep going before its arrival counts, in seconds.
/// Shorter than this is a vocal stab, not an entry.
const MIN_VOCAL_SECONDS: f64 = 1.0;
/// And how long since the last one, so a phrase with gaps in it does not
/// produce a cue per breath.
const VOCAL_SPACING_SECONDS: f64 = 8.0;
/// How far a cue will be moved to land on a downbeat rather than a plain beat.
const SNAP_BEATS: usize = 2;

/// What a cue was set for, which decides its colour and what it is called.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    Section(Kind),
    /// Where a voice arrives, measured off the mix.
    Vocal,
    /// The first landing of the line the track repeats most, read out of the
    /// words. See [`crate::transcribe`].
    Hook,
    /// Where the line the track repeats second most lands: button C. See
    /// [`Slot::SecondLine`].
    SecondLine,
    /// Where another line the track keeps coming back to first lands.
    Refrain,
    /// The hook coming back from its longest absence: a marker, as every
    /// return of a line is. See [`crate::transcribe::MomentKind::Comeback`].
    Comeback,
    /// A line sung once and never again.
    ///
    /// Only ever fills a button nothing better wanted — see [`to_the_buttons`]
    /// — which on a track with no chorus is most of them.
    Line,
    /// The longest stretch of the record with nothing sung over it, at its
    /// bar line: eight bars or more of room to lay another record's vocal
    /// over, which is the one moment a remix reaches for that neither the
    /// arrangement nor the words name. See [`instrumental_stretch`].
    Instrumental,
}

impl Reason {
    /// What to call it, when nothing better is known. A hook knows better: it
    /// carries the line itself.
    pub fn label(self) -> &'static str {
        match self {
            Reason::Section(kind) => kind.label(),
            Reason::Vocal => "vocal",
            Reason::Hook => "hook",
            Reason::SecondLine => "second line",
            Reason::Refrain => "refrain",
            Reason::Comeback => "hook back",
            Reason::Line => "line",
            Reason::Instrumental => "instrumental",
        }
    }

    /// Colours a DJ can read at a glance in a dark booth: the drop is red, the
    /// breakdown is blue, the voice is purple and the hook is the brightest
    /// thing on the waveform.
    pub fn color(self) -> Rgb {
        let (r, g, b) = match self {
            Reason::Section(Kind::Intro) => (0x30, 0x5a, 0xff),
            Reason::Section(Kind::Up) => (0xe2, 0xa0, 0x3f),
            Reason::Section(Kind::Chorus) => (0xc0, 0x3a, 0x22),
            Reason::Section(Kind::Down) => (0x2f, 0x6f, 0xd0),
            Reason::Section(Kind::Outro) => (0x2f, 0x7d, 0x52),
            Reason::Section(Kind::Verse) => (0x6f, 0x86, 0x9c),
            Reason::Vocal => (0x9a, 0x6b, 0xd4),
            Reason::Hook | Reason::Comeback => (0xe8, 0x3c, 0x9e),
            Reason::SecondLine | Reason::Refrain => (0xb4, 0x5c, 0xc8),
            Reason::Line => (0x74, 0x55, 0xa4),
            // Teal: nothing sung, so none of the purples, and not a section.
            Reason::Instrumental => (0x2a, 0x9d, 0x8f),
        };
        Rgb { r, g, b }
    }

    /// Which cues survive when there are more than eight candidates.
    ///
    /// The hook outranks everything, including the drop. A drop can be found by
    /// looking at the waveform — it is the loud part — and the line the crowd
    /// sings cannot be found by looking at anything.
    pub fn priority(self, first_of_its_kind: bool) -> u32 {
        match self {
            Reason::Hook => 110,
            Reason::Section(Kind::Chorus) => 100,
            Reason::Vocal if first_of_its_kind => 95,
            Reason::Section(Kind::Intro) => 90,
            Reason::Section(Kind::Down) => 70,
            // Above the lesser lines, which it was repeated more than.
            Reason::SecondLine => 68,
            Reason::Refrain => 65,
            Reason::Vocal => 60,
            Reason::Section(Kind::Outro) => 55,
            // Below every line the record comes back to, above any it does
            // not: the hook coming back is worth more than a verse line and
            // less than another line the room sings.
            Reason::Comeback => 55,
            Reason::Section(Kind::Up) => 50,
            // Reached by its role or not at all, in practice: below a build,
            // because where the two coincide the build's name says more.
            Reason::Instrumental => 48,
            Reason::Line => 45,
            // Every song has several, and none is what a record is known by.
            Reason::Section(Kind::Verse) => 40,
        }
    }

    pub(super) fn is_section(self) -> bool {
        matches!(self, Reason::Section(_))
    }
}

/// One moment that might be worth a cue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub time_ms: u32,
    pub reason: Reason,
    /// What to write on the cue, when there is something better to say than the
    /// reason's own name — the words of a hook, say.
    pub label: Option<String>,
    /// How many bars the section runs for, where this is one.
    ///
    /// On the marker rather than only in the window, because a player's own
    /// phrase strip cannot say it: the label there is chosen from ten fixed
    /// strings by the phrase kind and its flag bytes, and there is no text
    /// field in the format to put a number in. A memory cue's comment is text,
    /// and a player shows it.
    pub bars: Option<u16>,
    /// Whether this may only ever be a memory cue.
    ///
    /// A player has eight buttons and as many memory cues as a track needs, so
    /// a moment that is worth marking but not worth a button — a line coming
    /// round for the fourth time — says so here rather than being ranked
    /// against the drops and losing every time by a different margin.
    pub memory_only: bool,
    /// Whether this is the record's main drop or its main break: see
    /// [`mark_the_main_ones`].
    pub main: bool,
    /// Which of the record's repeated lines this is an airing of, by where it
    /// stands among them, the hook first: see
    /// [`crate::transcribe::Moment::rank`]. Carried onto a section that takes
    /// the moment in, with its words.
    pub line: Option<usize>,
    /// Whether this is a drop or a break the energy found where the phrase
    /// analysis has no section: see [`mark_the_main_ones`].
    ///
    /// Kept apart because it is a place inside a phrase rather than the start
    /// of one, and G and H are counted in phrases from the end of the record:
    /// a main drop found halfway through an outro is not the record's last
    /// phrase.
    pub found_by_energy: bool,
}

impl Candidate {
    pub fn new(time_ms: u32, reason: Reason) -> Self {
        Self {
            time_ms,
            reason,
            label: None,
            bars: None,
            memory_only: false,
            main: false,
            line: None,
            found_by_energy: false,
        }
    }

    pub fn named(time_ms: u32, reason: Reason, label: &str) -> Self {
        let label = label.trim();
        Self {
            time_ms,
            reason,
            label: (!label.is_empty()).then(|| label.to_string()),
            bars: None,
            memory_only: false,
            main: false,
            line: None,
            found_by_energy: false,
        }
    }

    /// The same moment, as an airing of the repeated line ranked `rank`.
    pub fn of_line(mut self, rank: usize) -> Self {
        self.line = Some(rank);
        self
    }

    /// The same moment, marked as one that never takes a button.
    pub fn memory_only(mut self) -> Self {
        self.memory_only = true;
        self
    }

    /// Whether this moment's words go onto whatever swallows it in [`fold`].
    ///
    /// A marker that could never have been a button has nothing to lend. The
    /// hook coming back is one: its words are already on the hook's own
    /// button, and a drop that lands where the hook returns should read
    /// "drop", which is what a DJ reaching past the words is reaching for.
    fn lends_words(&self) -> bool {
        !self.memory_only
    }

    pub(super) fn comment(&self) -> String {
        self.label.clone().unwrap_or_else(|| self.reason.label().to_string())
    }
}

/// The cue a moment in the words has earned.
pub fn from_moment(moment: &crate::transcribe::Moment) -> Candidate {
    use crate::transcribe::MomentKind;
    let reason = match moment.kind {
        MomentKind::VocalIn => Reason::Vocal,
        MomentKind::Hook | MomentKind::Return => Reason::Hook,
        MomentKind::Comeback => Reason::Comeback,
        MomentKind::SecondLine => Reason::SecondLine,
        MomentKind::Refrain => Reason::Refrain,
        MomentKind::Line => Reason::Line,
    };
    let candidate =
        Candidate { line: moment.rank, ..Candidate::named(moment.time_ms, reason, &moment.text) };
    match moment.kind {
        MomentKind::Return | MomentKind::Comeback => candidate.memory_only(),
        _ => candidate,
    }
}

/// How close two moments have to be before they are one moment.
///
/// Half a second. A cue that near another one is not a second place to drop
/// in — it is the same place, found twice by two different measurements.
pub const TOGETHER_MS: u32 = 500;

/// How near two buttons can be, in bars, and still both be worth one.
///
/// Two. Pressed, the earlier is at the later inside two bars, which is less
/// time than it takes to reach for a second button, and a set of eight with
/// two that close covers seven places. It is the earlier that keeps its
/// button, because it plays into the later and the later does not play into
/// it.
pub const APART_BARS: usize = 2;

/// Whether a button at `button_ms` plays into a line starting at `line_ms`:
/// the line starts between a beat before it — a line sung from a pickup — and
/// [`APART_BARS`] after it, which is the distance at which two buttons are one
/// place. Rule 7.2 of `docs/cue-rules.md`.
///
/// Without a grid there are no beats to measure by, and only a line within
/// [`TOGETHER_MS`] — the same moment — is played into.
pub fn points_to(grid: &[u32], button_ms: u32, line_ms: u32) -> bool {
    use super::place::{beats_between, BEATS_PER_BAR};
    if grid.is_empty() {
        return button_ms.abs_diff(line_ms) < TOGETHER_MS;
    }
    match line_ms >= button_ms {
        true => beats_between(grid, button_ms, line_ms)
            .is_some_and(|beats| beats < (APART_BARS * BEATS_PER_BAR) as f32),
        false => beats_between(grid, line_ms, button_ms).is_some_and(|beats| beats <= 1.0),
    }
}

/// Suggest cue points for a track.
///
/// Returns a memory cue at the first downbeat — which is where a player parks
/// when the track loads — followed by up to eight hot cues in time order.
/// `bands` is the track's three-band picture, which the main drop and the main
/// break are found in: see [`super::energy::bars`]. `drums` is its drum stem's,
/// where it has one, which finds the breaks the mix cannot: see
/// [`super::energy::shape_with_drums`]. And `arranged` is how its kind of
/// record arranges its main drop: see [`super::energy::Arranged`].
pub fn suggest(
    features: &Features,
    bands: &[u8],
    drums: Option<&[u8]>,
    beat_times: &[u32],
    structure: &Structure,
    bar_phase: usize,
    arranged: super::energy::Arranged,
) -> Vec<Cue> {
    if beat_times.is_empty() {
        return Vec::new();
    }

    let mut candidates = sections(structure, beat_times);
    for at in vocal_entries(features, beat_times, structure) {
        candidates.push(Candidate::new(at, Reason::Vocal));
    }
    // The main drop and the main break, by how much each bar plays — from the
    // first downbeat, which is where the bars are counted from.
    let bars = &beat_times[bar_phase.min(beat_times.len())..];
    let shape = super::energy::read(bands, drums, bars).arranged_as(arranged);
    mark_the_main_ones(&mut candidates, bars, &shape);

    // The memory cue is where the track begins as far as a player is
    // concerned, and a player counts in bars from it.
    let start = first_downbeat(beat_times, bar_phase);
    // Where the sound stops — see `energy::sound_ends` — and failing a picture
    // to read that off, the end of the record as far as the features run.
    let end = super::energy::sound_ends(bands).or_else(|| {
        let frames = features.flux.len() as f64;
        (features.frame_rate > 0.0).then_some((frames / features.frame_rate * 1000.0) as u32)
    });
    assemble(start, end, beat_times, candidates)
}

/// The fewest bars a break can run and be worth a button: three, which is to
/// say more than two. Two bars of the drums taken out is a fill, not a break
/// to lay a second record over.
pub const SHORTEST_BREAK_BARS: u16 = 3;

/// How near a section's start a drop or a break found by energy has to begin to
/// be that section, in bars. The arrangement analysis says exactly where a
/// section starts, from how the sound changes; the energy says which section
/// it is, bar by bar, and a bar or two either side is the same boundary seen
/// two ways.
const SAME_START_BARS: usize = 2;

/// Mark the record's main drop and main break among `candidates`, by `shape`.
///
/// Each is the section that starts within [`SAME_START_BARS`] of where the
/// energy says it does, whatever the arrangement analysis called it — a
/// section it named a break that the energy finds is the main drop is the
/// drop — or a new cue at that bar line where no section starts near it,
/// which is the drop the analysis missed. Where the energy found none, the
/// first section named a drop is taken, and of the sections named a break, the
/// one [`the_break`] picks: the most there is to go on. `grid` is every beat
/// from the first downbeat. A kind already marked is
/// left as it is.
pub fn mark_the_main_ones(
    candidates: &mut Vec<Candidate>,
    grid: &[u32],
    shape: &super::energy::Shape,
) {
    use super::place::{beats_between, BEATS_PER_BAR};
    for (kind, run) in [(Kind::Chorus, shape.main_drop()), (Kind::Down, shape.main_break())] {
        if candidates
            .iter()
            .any(|candidate| candidate.main && candidate.reason == Reason::Section(kind))
        {
            continue;
        }
        let Some(run) = run else {
            let pick = match kind {
                Kind::Down => the_break(candidates),
                _ => candidates.iter().position(|candidate| {
                    candidate.reason == Reason::Section(kind) && !candidate.main
                }),
            };
            if let Some(at) = pick {
                candidates[at].main = true;
            }
            continue;
        };
        let Some(&at) = grid.get(run.from * BEATS_PER_BAR) else { continue };
        let near = |candidate: &Candidate| {
            beats_between(grid, candidate.time_ms.min(at), candidate.time_ms.max(at))
                .is_some_and(|beats| beats <= (SAME_START_BARS * BEATS_PER_BAR) as f32)
        };
        let section = candidates
            .iter_mut()
            .filter(|candidate| candidate.reason.is_section() && !candidate.main && near(candidate))
            .min_by_key(|candidate| candidate.time_ms.abs_diff(at));
        match section {
            Some(section) => {
                // A break's length is the energy's, where it measured one: the
                // section it starts on can be a short one that the arrangement
                // split off the front of it, and a marker saying "2 bars" on
                // the main break is a marker saying it is not one.
                if section.reason != Reason::Section(kind) || kind == Kind::Down {
                    section.reason = Reason::Section(kind);
                    section.bars = u16::try_from(run.bars()).ok();
                }
                section.main = true;
            }
            None => candidates.push(Candidate {
                bars: u16::try_from(run.bars()).ok(),
                main: true,
                found_by_energy: true,
                ..Candidate::new(at, Reason::Section(kind))
            }),
        }
    }
}

/// A cue at the start of every section the phrase analysis found.
pub fn sections(structure: &Structure, beat_times: &[u32]) -> Vec<Candidate> {
    structure
        .sections
        .iter()
        .filter_map(|section| {
            beat_times.get(section.start_beat as usize - 1).map(|&at| Candidate {
                // Whole bars, rounded down: a boundary dragged into the middle
                // of a bar loses that bar rather than claiming it, which is
                // what the window's own strip counts and shows.
                bars: Some(section.end_beat.saturating_sub(section.start_beat) / 4)
                    .filter(|bars| *bars > 0),
                ..Candidate::new(at, Reason::Section(section.kind))
            })
        })
        .collect()
}

/// How many bars with nothing sung make an instrumental stretch worth a
/// button. Eight: a phrase, which is the least another record's vocal can be
/// laid over and sound meant.
pub const INSTRUMENTAL_BARS: usize = 8;

/// Which of the sections named a break is the main one, where nothing measured
/// it: among those longer than two bars, the longest, and of those about as
/// long — within [`super::energy::ALIKE_BARS`] — the latest. The same as
/// [`super::energy::Shape::main_break`], for the arrangement's sections.
///
/// It was the first, which put B on a two-bar break at the top of a record
/// with a long one later. A break whose length nobody gave is taken only where
/// no break's length is known, and then the first, as before; one known to run
/// two bars or fewer is never taken, and B is left empty rather than put on it.
fn the_break(candidates: &[Candidate]) -> Option<usize> {
    use super::energy::ALIKE_BARS;
    let breaks: Vec<usize> = (0..candidates.len())
        .filter(|&i| candidates[i].reason == Reason::Section(Kind::Down) && !candidates[i].main)
        .collect();
    let bars = |i: usize| candidates[i].bars.map(usize::from);
    let Some(longest) = breaks.iter().filter_map(|&i| bars(i)).max() else {
        return breaks.first().copied();
    };
    breaks
        .into_iter()
        .filter(|&i| {
            bars(i)
                .is_some_and(|b| b >= usize::from(SHORTEST_BREAK_BARS) && b + ALIKE_BARS >= longest)
        })
        .max_by_key(|&i| candidates[i].time_ms)
}

/// The longest stretch of the record with nothing sung over it, as a cue at
/// its bar line, where it is [`INSTRUMENTAL_BARS`] long or longer.
///
/// `grid` is every beat from the first downbeat and `sung` is where the stem
/// is singing, as `transcribe::align::sounds` measures it. Only the gaps
/// between sung stretches are looked at: before the first is the intro and
/// after the last the outro, which have cues of their own. The cue goes on the
/// first bar line after the singing stops — or on the first four-bar boundary
/// after it, where that still leaves the eight, because a vocal laid over from
/// a phrase boundary lands in phrase and one laid over from bar three does
/// not. `None` with no grid, no words read, or no gap long enough.
pub fn instrumental_stretch(grid: &[u32], sung: &[(u32, u32)]) -> Option<Candidate> {
    use super::place::BEATS_PER_BAR;
    let bar = BEATS_PER_BAR;
    // Whole bars from the bar line at beat `from` before the singing resumes.
    let bars_clear = |from: usize, until: u32| {
        (1..).take_while(|&n| grid.get(from + n * bar).is_some_and(|&end| end <= until)).count()
    };
    let mut best: Option<(usize, u32)> = None;
    for pair in sung.windows(2) {
        let (quiet_from, quiet_until) = (pair[0].1, pair[1].0);
        let first_beat = grid.partition_point(|at| *at < quiet_from);
        let bar_line = first_beat.div_ceil(bar) * bar;
        let phrase_line = bar_line.div_ceil(bar * 4) * bar * 4;
        let start = [phrase_line, bar_line].into_iter().find(|&from| {
            grid.get(from).is_some() && bars_clear(from, quiet_until) >= INSTRUMENTAL_BARS
        });
        let Some(from) = start else { continue };
        let bars = bars_clear(from, quiet_until);
        if best.is_none_or(|(longest, _)| bars > longest) {
            best = Some((bars, grid[from]));
        }
    }
    best.map(|(bars, at)| Candidate {
        bars: u16::try_from(bars).ok(),
        ..Candidate::new(at, Reason::Instrumental)
    })
}

/// Turn everything worth cueing into the cues a player will actually hold.
///
/// One memory cue at `start_ms`, then the best eight of `candidates` in time
/// order. Moments that land on top of each other are folded into one, and the
/// survivors are ranked by [`Reason::priority`] — because a player has eight
/// hot cues and a busy track has more than eight moments, and which eight it
/// keeps is the whole difference between a useful set of cues and a wall of
/// markers. No two of the eight are within [`APART_BARS`] of each other on
/// `grid`, the track's beats; with no grid, nothing is.
///
/// The hook is always one of them, and always A; the rest are lettered from B
/// in time order, or from A on a record with no hook.
pub fn assemble(
    start_ms: u32,
    end_ms: Option<u32>,
    grid: &[u32],
    candidates: Vec<Candidate>,
) -> Vec<Cue> {
    assemble_with_reasons(start_ms, end_ms, grid, candidates).0
}

/// [`assemble`], and what each button is for: one [`Reason`] per hot cue, in
/// the order the hot cues come in the list, which is time order.
///
/// For an account of the cues to say. A cue's comment cannot: a hook's
/// comment is its line and so is a refrain's, and a drop that a line lands on
/// carries the line.
pub fn assemble_with_reasons(
    start_ms: u32,
    end_ms: Option<u32>,
    grid: &[u32],
    candidates: Vec<Candidate>,
) -> (Vec<Cue>, Vec<Reason>) {
    use super::place::{beats_between, BEATS_PER_BAR};

    use crate::transcribe::inside;

    // Nothing said which drop and which break are the main ones — nothing
    // measured how much the record plays — so the first of each.
    let mut candidates = candidates;
    mark_the_main_ones(&mut candidates, grid, &super::energy::Shape::default());
    // A break of two bars or less is a marker and nothing more: a fill, not
    // a break worth a button. The main one is long enough by how it was chosen.
    for candidate in &mut candidates {
        if candidate.reason == Reason::Section(Kind::Down)
            && !candidate.main
            && candidate.bars.is_some_and(|bars| bars < SHORTEST_BREAK_BARS)
        {
            candidate.memory_only = true;
        }
    }

    // Which line goes on which button: rules 6 and 7 of `docs/cue-rules.md`.
    let lines = lines_for_buttons(&mut candidates, grid);
    let a_line = lines.first().copied();
    let c_line = lines.get(1).copied();
    let next_line = lines.get(2).copied();
    // A's line's words, to know a longer line with them inside it, which
    // takes A — see below.
    let a_words = a_line.and_then(|rank| {
        candidates
            .iter()
            .find(|candidate| candidate.line == Some(rank) && !candidate.memory_only)
            .and_then(|candidate| candidate.label.clone())
    });
    // Which of the fixed four a moment is for, if any. The main break and the
    // main drop are B and D whatever lands on them: a line that does is
    // theirs, and A goes to the next one down. A line with A's line inside it
    // is A's: pressed, it plays both.
    let slot = |candidate: &Candidate| -> Option<Slot> {
        match (candidate.main, candidate.reason) {
            (true, Reason::Section(Kind::Down)) => return Some(Slot::MainBreak),
            (true, Reason::Section(Kind::Chorus)) => return Some(Slot::MainDrop),
            _ => {}
        }
        let of = |rank: Option<usize>| rank.is_some() && candidate.line == rank;
        let with_a_inside = a_words.as_deref().is_some_and(|hook| {
            candidate.label.as_deref().is_some_and(|said| said != hook && inside(hook, said))
        });
        if of(a_line) || with_a_inside {
            Some(Slot::Hook)
        } else if of(c_line) {
            Some(Slot::SecondLine)
        } else {
            None
        }
    };
    // A button the words put there, which says a line, as against a section
    // that a line was folded into.
    let says_a_line = |candidate: &Candidate| {
        !candidate.reason.is_section()
            && candidate.label.as_deref().is_some_and(|said| !said.trim().is_empty())
    };

    let mut kept = fold(rank(candidates));
    let loops = phrase_loops(&kept, grid);

    // Every moment worth cueing becomes a memory cue, whether or not it also
    // gets one of the eight buttons. A player holds as many of these as the
    // track needs, and what they cost is a line in the list rather than a hot
    // cue somebody wanted for something else.
    let mut cues = memory_cues(start_ms, end_ms, &kept);

    // A hot cue where the memory cue already is, is a button that does what
    // loading the track already did — and eight is not many. The name is worth
    // keeping: "intro" on the cue a player parks at says something, and it
    // costs no slot to say it there.
    //
    // This is nearly always the first section: an arrangement starts at the
    // top of the record, and so does the memory cue. It was quietly taking hot
    // cue A on every track, where it sat invisibly underneath the memory marker
    // and looked like a cue that had not been set.
    //
    // Taken out before the eight are chosen, not after, or the track would
    // come out with seven. Not one of the fixed four, on a record that opens
    // on it: those are on their buttons on every record.
    if let Some(at) = kept.iter().position(|(candidate, _)| {
        candidate.time_ms.abs_diff(start_ms) < TOGETHER_MS && slot(candidate).is_none()
    }) {
        kept.remove(at);
    }
    kept.retain(|(candidate, _)| !candidate.memory_only);
    let mut slots: Vec<Option<Slot>> = kept.iter().map(|(candidate, _)| slot(candidate)).collect();
    // A phrase with G or H's loop on it doesn't take a second button as well,
    // unless it is one of A to D proper: those say what the record is, on
    // every record, and the loop says only that this is where it ends.
    let looped: Vec<bool> = kept
        .iter()
        .map(|(candidate, _)| {
            candidate.reason.is_section() && loops.iter().any(|l| l.at == candidate.time_ms)
        })
        .collect();

    // A and C with no line for them take the first two of E to H's roles that
    // aren't lines, a build and then an instrumental stretch, A first: rule
    // 6.6. Asked ("fill empty A/C from build/stretch"), over keeping them
    // empty so that A was the hook or nothing on every record. Never the intro
    // or the outro, which stopped being roles under 8.1. One moment per role,
    // as in E to H, so a record with builds and no stretch leaves C empty
    // rather than spend two of the eight on builds.
    let empty: Vec<Slot> = [Slot::Hook, Slot::SecondLine]
        .into_iter()
        .filter(|&letter| !slots.contains(&Some(letter)))
        .collect();
    let mut empty = empty.into_iter();
    let mut stand_in = vec![false; kept.len()];
    for wanted in [Reason::Section(Kind::Up), Reason::Instrumental] {
        let Some(i) = (0..kept.len())
            .find(|&i| slots[i].is_none() && !looped[i] && kept[i].0.reason == wanted)
        else {
            continue;
        };
        let Some(letter) = empty.next() else { break };
        slots[i] = Some(letter);
        stand_in[i] = true;
    }

    // No two buttons within two bars: of the two, the one that matters less
    // is left a marker — the fixed four in their order, A, D, B, C, and any
    // of them over the rest; between two of the rest, the later — and a
    // button the rest lose goes to whatever is next in line. Looked for among
    // the eight rather than among every candidate, because a line that was
    // never going to be a button has no business keeping anything off one;
    // and the eight are chosen again each time one is left out, because what
    // fills the button it frees can be crowded in its turn. One of the four
    // that loses leaves its letter empty.
    // A stand-in on A or C gives way to the four proper, all of which say
    // something about the record it doesn't: a build two bars before the main
    // drop is the drop's button, not the drop the build's. It keeps its place
    // over the rest, being on a letter.
    let precedence = |i: usize| {
        if stand_in[i] {
            Slot::ALL.len() as u8
        } else {
            slots[i].map_or(u8::MAX, Slot::precedence)
        }
    };
    let mut barred: Vec<bool> = (0..kept.len()).map(|i| looped[i] && slots[i].is_none()).collect();
    let near = |a: u32, b: u32| {
        beats_between(grid, a.min(b), a.max(b))
            .is_some_and(|beats| beats < (APART_BARS * BEATS_PER_BAR) as f32)
    };
    let chosen = loop {
        let chosen = to_the_buttons(&kept, &slots, &barred, next_line);
        // A line inside another line on the eight: "praise you" and "I have to
        // praise you like I should". Pressed, the longer plays the shorter, so
        // the shorter's button goes to something else, as asked — the hook's
        // too, and then the longer line is the hook's button.
        let shorter = chosen.iter().copied().find(|&i| {
            says_a_line(&kept[i].0)
                && chosen.iter().any(|&j| {
                    says_a_line(&kept[j].0)
                        && inside(
                            kept[i].0.label.as_deref().unwrap_or_default(),
                            kept[j].0.label.as_deref().unwrap_or_default(),
                        )
                })
        });
        if let Some(i) = shorter {
            barred[i] = true;
            continue;
        }
        let crowded = chosen.windows(2).find(|pair| {
            beats_between(grid, kept[pair[0]].0.time_ms, kept[pair[1]].0.time_ms)
                .is_some_and(|beats| beats < (APART_BARS * BEATS_PER_BAR) as f32)
        });
        match crowded {
            Some(pair) if precedence(pair[0]) > precedence(pair[1]) => barred[pair[0]] = true,
            Some(pair) => barred[pair[1]] = true,
            None => {
                // G and H are fixed by where the record's phrases are, as A
                // to D are by what the record is, so neither crowds the other
                // out; one of E and F within two bars of a loop gives way to
                // it, as it would to one of A to D — and so does a stand-in on
                // A or C, which gives way to everything fixed.
                let under_a_loop = chosen.iter().copied().find(|&i| {
                    (slots[i].is_none() || stand_in[i])
                        && loops.iter().any(|l| near(kept[i].0.time_ms, l.at))
                });
                match under_a_loop {
                    Some(i) => barred[i] = true,
                    None => break chosen,
                }
            }
        }
    };

    // The fixed four on their own letters; the rest from E, in time order;
    // and the loops on G and H.
    let mut rest = Slot::ALL.len() as u8;
    let mut hot: Vec<(Cue, Reason)> = Vec::new();
    for i in chosen {
        let candidate = &kept[i].0;
        let letter = match slots[i] {
            Some(slot) => slot.letter(),
            None => {
                rest += 1;
                rest
            }
        };
        let color = candidate.reason.color();
        hot.push((
            Cue::hot(letter, candidate.time_ms)
                .with_comment(&candidate.comment())
                .with_color(color.r, color.g, color.b),
            candidate.reason,
        ));
    }
    for l in &loops {
        let reason = Reason::Section(l.kind);
        let color = reason.color();
        let mut cue = Cue::hot(l.letter, l.at)
            .with_comment(&format!("{} loop", section_word(l.kind)))
            .with_color(color.r, color.g, color.b)
            .looping(l.end);
        cue.loop_beats = Some(((LOOP_BARS * BEATS_PER_BAR) as u16, 1));
        hot.push((cue, reason));
    }
    // In time order, as the list has always come: a player reads them by
    // letter, and the account of them by where they are.
    hot.sort_by_key(|(cue, _)| (cue.time_ms, cue.hot_cue));
    let reasons = hot.iter().map(|(_, reason)| *reason).collect();
    cues.extend(hot.into_iter().map(|(cue, _)| cue));
    (cues, reasons)
}

/// One of G and H's loops: see [`LOOP_LETTERS`].
struct PhraseLoop {
    letter: u8,
    kind: Kind,
    at: u32,
    end: u32,
}

/// The loops on the record's last two phrases: H on the first [`LOOP_BARS`]
/// of the last, G on the first of the one before it — not counting an outro
/// that ends the record. Rule 8.5 of `docs/cue-rules.md`.
///
/// A phrase is a section the phrase analysis found, not a drop or a break the
/// energy added inside one (see [`Candidate::found_by_energy`]). One known to
/// run less than the loop's two bars is passed over: a one-bar tail the
/// analysis split off the end is not where a record is held, and a loop on it
/// would run on into the silence after. With no grid there are no bars to
/// loop, and no loops.
fn phrase_loops(kept: &[(Candidate, u32)], grid: &[u32]) -> Vec<PhraseLoop> {
    use super::place::BEATS_PER_BAR;
    let length = LOOP_BARS * BEATS_PER_BAR;
    let phrases = kept.iter().map(|(candidate, _)| candidate).filter(|candidate| {
        candidate.reason.is_section()
            && !candidate.found_by_energy
            && candidate.bars.is_none_or(|bars| usize::from(bars) >= LOOP_BARS)
    });
    // An outro at the very end is passed over too, and the loops move one
    // phrase back: asked for ("if the last phrase is named outro, set H hot
    // loop to the previous phrase"), because what a DJ holds a record on is
    // its last full phrase, and an outro is the record already leaving.
    let mut phrases = phrases.rev().peekable();
    phrases.next_if(|phrase| phrase.reason == Reason::Section(Kind::Outro));
    let mut loops: Vec<PhraseLoop> = phrases
        .filter_map(|phrase| {
            let Reason::Section(kind) = phrase.reason else { return None };
            // The beat the phrase starts on, which it was put on.
            let from = grid.partition_point(|&beat| beat + TOGETHER_MS / 2 <= phrase.time_ms);
            let end = *grid.get(from + length)?;
            Some(PhraseLoop { letter: 0, kind, at: phrase.time_ms, end })
        })
        .take(LOOP_LETTERS.len())
        .collect();
    for (l, &letter) in loops.iter_mut().zip(LOOP_LETTERS.iter().rev()) {
        l.letter = letter;
    }
    loops
}

/// Which of the record's repeated lines are left for A, C and the line role in
/// E to H, best first, once the main break and the main drop have the ones
/// they land on: rules 6 and 7 of `docs/cue-rules.md`.
///
/// A line the main break or the main drop lands on — one of its airings, any
/// of them, starting between a beat before the button and two bars after it:
/// see [`points_to`] — is that button's. The button says its words, and every
/// airing of the line becomes a marker, because cues are worth too much to
/// spend two on one line. The first line to start, where more than one does:
/// that is what pressing it plays into.
///
/// It was the other way round: a main drop that the hook's button landed on
/// became the hook's button, A, and D was left empty — the one button a DJ
/// reaches for without looking, on the one record where it was the drop and
/// the hook at once.
///
/// What is left is relabelled for what it is for, so that it is coloured,
/// ranked and accounted for as the hook, the second line and the refrains: A's
/// line is the hook's button whichever line of the record it is.
fn lines_for_buttons(candidates: &mut [Candidate], grid: &[u32]) -> Vec<usize> {
    let mains: Vec<usize> = (0..candidates.len())
        .filter(|&i| {
            candidates[i].main
                && matches!(candidates[i].reason, Reason::Section(Kind::Down | Kind::Chorus))
        })
        .collect();
    let mut theirs: Vec<usize> = Vec::new();
    for main in mains {
        let at = candidates[main].time_ms;
        let landed = candidates
            .iter()
            .filter(|candidate| candidate.line.is_some() && points_to(grid, at, candidate.time_ms))
            .min_by_key(|candidate| (candidate.time_ms, candidate.line))
            .map(|candidate| (candidate.line, candidate.label.clone()));
        if let Some((Some(rank), words)) = landed {
            theirs.push(rank);
            let main = &mut candidates[main];
            main.label = words.or(main.label.take());
            main.line = Some(rank);
        }
    }
    for candidate in candidates.iter_mut() {
        if !candidate.main && candidate.line.is_some_and(|rank| theirs.contains(&rank)) {
            candidate.memory_only = true;
        }
    }
    let mut left: Vec<usize> = candidates
        .iter()
        .filter(|candidate| !candidate.memory_only)
        .filter_map(|candidate| candidate.line)
        .filter(|rank| !theirs.contains(rank))
        .collect();
    left.sort_unstable();
    left.dedup();
    for candidate in candidates.iter_mut() {
        let Some(rank) = candidate.line else { continue };
        if candidate.memory_only || candidate.reason.is_section() {
            continue;
        }
        candidate.reason = match left.iter().position(|&line| line == rank) {
            Some(0) => Reason::Hook,
            Some(1) => Reason::SecondLine,
            _ => Reason::Refrain,
        };
    }
    left
}

/// Which of the candidates get the eight buttons, in time order.
///
/// The fixed four first, each the earliest moment for it — see [`Slot`].
/// Then the other four: each [`Role`] in [`ORDER`] takes the moment that
/// fills it, where the record has one, and whatever buttons the roles leave go
/// to the rest by worth — a drop other than the main one before a second break
/// — with the lines sung once last, spread over the record rather than taken
/// from its front: taken from the front, three buttons went to the first
/// twenty seconds of a verse while the rest of the record had none, which is a
/// map of a verse.
///
/// What is left blank is what nothing was found for, which is the honest
/// answer — an empty button says "nothing here" and a made-up one says the
/// wrong thing in a booth. B and D stay empty rather than go to the rest, so
/// that B is the break or nothing on every record. A and C, with no line for
/// them, have already been given a build or a stretch in `slots`: rule 6.6.
///
/// Takes the list in time order, as [`fold`] leaves it, so that the earliest
/// moment of a kind is the first match, and hands back the indices of the
/// eight, in the same order. A candidate `barred` is passed over.
fn to_the_buttons(
    kept: &[(Candidate, u32)],
    slots: &[Option<Slot>],
    barred: &[bool],
    next_line: Option<usize>,
) -> Vec<usize> {
    let mut taken = barred.to_vec();
    let mut chosen: Vec<usize> = Vec::new();
    // The hook's button goes to the longest line with the hook in it — "I
    // have to praise you like I should" over "praise you", because pressed it
    // plays both — and between alike, to the earliest.
    let words =
        |i: usize| kept[i].0.label.as_deref().map_or(0, |said| said.split_whitespace().count());
    for slot in Slot::ALL {
        let mut open = (0..kept.len()).filter(|&i| !taken[i] && slots[i] == Some(slot));
        let pick = match slot {
            Slot::Hook => open.min_by_key(|&i| (std::cmp::Reverse(words(i)), i)),
            _ => open.next(),
        };
        if let Some(i) = pick {
            chosen.push(i);
        }
    }
    // Whatever is for one of the four, picked or not, is not for the rest: a
    // second hook is not a refrain.
    for (i, slot) in slots.iter().enumerate() {
        if slot.is_some() {
            taken[i] = true;
        }
    }
    // G and H are the loops', on every record, whether or not it has the
    // phrases for them.
    let room = HOT_CUES - Slot::ALL.len() - LOOP_LETTERS.len();
    let mut others: Vec<usize> = Vec::new();

    let earliest = |taken: &[bool], wanted: &dyn Fn(&Candidate) -> bool| {
        kept.iter().enumerate().position(|(i, (candidate, _))| !taken[i] && wanted(candidate))
    };
    let is = |reason: Reason| move |candidate: &Candidate| candidate.reason == reason;
    for role in ORDER {
        if others.len() == room {
            break;
        }
        let pick = match role {
            Role::PreDrop => earliest(&taken, &is(Reason::Section(Kind::Up))),
            Role::Instrumental => earliest(&taken, &is(Reason::Instrumental)),
            Role::NextLine => earliest(&taken, &|candidate: &Candidate| {
                next_line.is_some() && candidate.line == next_line
            }),
        };
        if let Some(i) = pick {
            taken[i] = true;
            others.push(i);
        }
    }

    // Then whatever is left, best first and ties to the earlier moment, with
    // the lines sung once kept back: they are all worth the same, and which of
    // them get a button is a question of where in the record they are.
    let mut rest: Vec<usize> =
        (0..kept.len()).filter(|&i| !taken[i] && kept[i].0.reason != Reason::Line).collect();
    rest.sort_by(|&a, &b| {
        kept[b].1.cmp(&kept[a].1).then(kept[a].0.time_ms.cmp(&kept[b].0.time_ms))
    });
    for i in rest.into_iter().take(room.saturating_sub(others.len())) {
        taken[i] = true;
        others.push(i);
    }
    let left = room.saturating_sub(others.len());
    let lines: Vec<(u32, usize)> = (0..kept.len())
        .filter(|&i| !taken[i] && kept[i].0.reason == Reason::Line)
        .map(|i| (kept[i].0.time_ms, i))
        .collect();
    others.extend(crate::transcribe::spread_in_time(lines, left).into_iter().map(|(_, i)| i));

    // Indices in order are moments in order, `kept` being in time order.
    chosen.extend(others);
    chosen.sort_unstable();
    chosen
}

/// What a section is called on a marker, in the words a DJ uses about a record.
fn section_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Intro => "Intro",
        Kind::Up => "Build",
        Kind::Down => "Break",
        Kind::Chorus => "Drop",
        Kind::Outro => "Outro",
        Kind::Verse => "Verse",
    }
}

/// A named memory cue for every moment, in time order: rule 2 of
/// `docs/cue-rules.md`.
///
/// The names are what a DJ would write on the markers themselves: Start, then
/// each section numbered within its own kind and with its length — "Build 1 ·
/// 16 bars", "Drop 1 · 32 bars" — and End where the sound stops. Numbering
/// within the kind rather than across all of them is the whole point: six
/// markers all called "drop" say nothing that looking at the waveform does
/// not.
///
/// A sung line is its words, every time it lands: "Get down, I'm getting
/// down". It was "V1 Get down", the number saying which line of the record it
/// was; but the words say that, and a player shows the comment whole, so the
/// number was four characters of the screen spent on something already there.
///
/// `kept` is the folded, time-ordered list [`assemble`] works from.
fn memory_cues(start_ms: u32, end_ms: Option<u32>, kept: &[(Candidate, u32)]) -> Vec<Cue> {
    let mut out = vec![Cue::memory(start_ms).with_comment("Start")];
    let mut sections: Vec<(&'static str, usize)> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut plain_vocals = 0usize;

    for (candidate, _) in kept {
        // The section that sits on the start is what Start is: naming it twice
        // would put two markers on the same bar, which is one to step over
        // every time the track is loaded. It is still counted, so a second
        // intro reads "Intro 2" rather than starting again at one.
        let at_start = candidate.time_ms.abs_diff(start_ms) < TOGETHER_MS;
        let label = match candidate.reason {
            Reason::Section(kind) => {
                let word = section_word(kind);
                let count = match sections.iter_mut().find(|(seen, _)| *seen == word) {
                    Some((_, count)) => {
                        *count += 1;
                        *count
                    }
                    None => {
                        sections.push((word, 1));
                        1
                    }
                };
                // "Drop 1 · 40 bars". The ordinal says which drop this is
                // and the bars say what kind of drop it is — a 40-bar one is
                // the record's centre and a 16-bar one is a passing lift, and
                // on a deck you are reading the marker rather than counting
                // bars off the waveform.
                match candidate.bars {
                    Some(bars) => format!("{word} {count} · {bars} bars"),
                    None => format!("{word} {count}"),
                }
            }
            // One a record, and what it is worth saying is how long it is.
            Reason::Instrumental => match candidate.bars {
                Some(bars) => format!("Instrumental \u{b7} {bars} bars"),
                None => "Instrumental".to_string(),
            },
            _ => match candidate.label.as_deref() {
                // Written the way it was first written, every time: a line the
                // recogniser heard two ways is one line, and two spellings of
                // it in the list read as two.
                Some(text) => {
                    match lines.iter().find(|seen| crate::transcribe::same_line(seen, text)) {
                        Some(seen) => seen.clone(),
                        None => {
                            lines.push(text.to_string());
                            text.to_string()
                        }
                    }
                }
                // A voice the mix found and the words did not. Numbered on its
                // own, because calling it V1 would claim it is a line that has
                // been read when nothing has read it.
                None => {
                    plain_vocals += 1;
                    format!("Vocal {plain_vocals}")
                }
            },
        };
        if !at_start {
            out.push(Cue::memory(candidate.time_ms).with_comment(&label));
        }
    }

    // Where the sound stops, so that running out of record is a marker
    // rather than a surprise. Always, over any marker half a second before it:
    // that would be two markers on one moment, and of the two this is the one
    // a DJ looks for. Not on top of Start, which a track with nothing in it
    // would put it on.
    if let Some(end) = end_ms.filter(|end| end.saturating_sub(start_ms) >= TOGETHER_MS) {
        let mut first = true;
        out.retain(|cue| std::mem::take(&mut first) || cue.time_ms + TOGETHER_MS <= end);
        out.push(Cue::memory(end).with_comment("End"));
    }
    out
}

/// Put the candidates in time order and price each one.
///
/// The first vocal is worth more than the ones after it, which is why this is a
/// pass over the whole list rather than a map: what a moment is worth depends
/// on what came before it.
fn rank(mut candidates: Vec<Candidate>) -> Vec<(Candidate, u32)> {
    candidates.sort_by_key(|candidate| candidate.time_ms);
    let mut seen_vocal = false;
    candidates
        .into_iter()
        .map(|candidate| {
            let first = candidate.reason == Reason::Vocal && !seen_vocal;
            if candidate.reason == Reason::Vocal {
                seen_vocal = true;
            }
            let priority = candidate.reason.priority(first);
            (candidate, priority)
        })
        .collect()
}

/// Fold moments that land together into one.
///
/// A section start wins any such argument, whatever it is worth: when the voice
/// arrives exactly where the drop does, that is the drop, and a second marker
/// half a second away from the first is a marker nobody can use. But the loser's
/// words are kept — a drop that is also where the hook lands should say so,
/// because "drop" is something a DJ can see on the waveform and the line the
/// crowd sings is not.
///
/// Takes the list already in time order, as [`rank`] leaves it.
fn fold(ranked: Vec<(Candidate, u32)>) -> Vec<(Candidate, u32)> {
    let mut kept: Vec<(Candidate, u32)> = Vec::with_capacity(ranked.len());
    for (candidate, priority) in ranked {
        let Some((last, last_priority)) = kept.last_mut() else {
            kept.push((candidate, priority));
            continue;
        };
        if last.time_ms.abs_diff(candidate.time_ms) >= TOGETHER_MS {
            kept.push((candidate, priority));
            continue;
        }
        // A moment that may only ever be a memory cue never takes the place of
        // one that could have been a button, whatever it is worth: the line
        // coming round for the fourth time is worth a marker and is not worth
        // the drop's slot.
        let beaten = match (last.memory_only, candidate.memory_only) {
            (true, false) => true,
            (false, true) => false,
            _ => match (last.reason.is_section(), candidate.reason.is_section()) {
                (true, false) => false,
                (false, true) => true,
                _ => priority > *last_priority,
            },
        };
        // Nor does it lend its words to whatever swallowed it, and neither
        // does the hook coming back — see `Candidate::lends_words`. A drop
        // that happens to land on a hook coming round should still read
        // "drop", because that is what a DJ is reaching for when they are
        // not reaching for the words.
        let lend = match beaten {
            true => last.lends_words() && !candidate.memory_only,
            false => candidate.lends_words() && !last.memory_only,
        };
        // The line goes with its words, so that a section that took in the
        // airing a line's button was for is that line's button.
        match beaten {
            true => {
                let words = last.label.take().filter(|_| lend);
                let line = last.line.filter(|_| lend);
                *last = candidate;
                *last_priority = priority;
                last.label = last.label.take().or(words);
                last.line = last.line.or(line);
            }
            false => {
                let line = candidate.line.filter(|_| lend);
                let words = candidate.label.filter(|_| lend);
                last.label = last.label.take().or(words);
                last.line = last.line.or(line);
            }
        }
    }
    kept
}

/// Where a player should park when the track loads: the first bar line.
///
/// A beat tracker starts wherever it first found a beat, which is as likely to
/// be the second or fourth beat of a bar as the first. Parking there puts the
/// track's own start a part-bar out of phase with everything that counts in
/// fours — the bar numbers in the transport, a four-bar loop taken on the
/// first press, the grid a second deck is being matched against — and the
/// error is inaudible to look at and obvious to mix with.
///
/// So the cue skips forward to the first beat the grid calls a bar line:
/// nothing, or one, two or three beats. Forward rather than back, because the
/// beats before it are the part bar at the head of the track and there is no
/// bar there to park at the start of.
fn first_downbeat(beat_times: &[u32], bar_phase: usize) -> u32 {
    // The first beat the grid calls a bar line, which is this many beats in.
    // Never more than three: the fourth beat of any bar is followed by one.
    beat_times.get(bar_phase % 4).copied().unwrap_or(beat_times[0])
}

/// Where a voice arrives, in milliseconds, snapped to the grid.
fn vocal_entries(features: &Features, beat_times: &[u32], structure: &Structure) -> Vec<u32> {
    let curve = smoothed_voice(features);
    if curve.is_empty() {
        return Vec::new();
    }

    let mut sorted = curve.clone();
    sorted.sort_by(f32::total_cmp);
    let quiet = sorted[sorted.len() / 5];
    let loud = sorted[sorted.len() * 9 / 10];
    // Nothing stands out from the backing, so nothing is singing over it.
    if loud - quiet < 0.02 {
        return Vec::new();
    }
    let threshold = quiet + (loud - quiet) * 0.5;

    let sustain = (MIN_VOCAL_SECONDS * features.frame_rate) as usize;
    let mut entries = Vec::new();
    let mut last_entry = f64::NEG_INFINITY;
    let mut frame = 1;
    while frame + sustain < curve.len() {
        let rising = curve[frame] >= threshold && curve[frame - 1] < threshold;
        if rising && curve[frame..frame + sustain].iter().all(|&v| v >= threshold * 0.7) {
            let seconds = features.seconds_at(frame);
            if seconds - last_entry >= VOCAL_SPACING_SECONDS {
                entries.push(snap(seconds, beat_times, structure));
                last_entry = seconds;
            }
            frame += sustain;
            continue;
        }
        frame += 1;
    }
    entries
}

/// The voice measurement, smoothed over half a second so that one syllable does
/// not read as an entry and one gap does not read as a departure.
fn smoothed_voice(features: &Features) -> Vec<f32> {
    let window = ((features.frame_rate / 2.0) as usize).max(1);
    if features.voice.len() < window * 2 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(features.voice.len());
    let mut sum = 0.0f64;
    for (i, &value) in features.voice.iter().enumerate() {
        sum += value as f64;
        if i >= window {
            sum -= features.voice[i - window] as f64;
        }
        out.push((sum / window.min(i + 1) as f64) as f32);
    }
    out
}

/// Move a moment onto the grid: the nearest downbeat if one is within a beat or
/// two, otherwise the nearest beat.
fn snap(seconds: f64, beat_times: &[u32], structure: &Structure) -> u32 {
    let target = (seconds * 1000.0).round() as u32;
    let nearest = beat_times
        .iter()
        .enumerate()
        .min_by_key(|(_, &at)| at.abs_diff(target))
        .map(|(i, _)| i)
        .unwrap_or(0);

    // Bar lines are wherever the phrase analysis says a section starts, four
    // beats apart from there.
    let bar_phase =
        structure.sections.first().map(|s| (s.start_beat as usize - 1) % 4).unwrap_or(0);
    let from = nearest.saturating_sub(SNAP_BEATS);
    let to = (nearest + SNAP_BEATS + 1).min(beat_times.len());
    let downbeat = (from..to).find(|i| i % 4 == bar_phase);
    beat_times[downbeat.unwrap_or(nearest)]
}

#[cfg(test)]
mod tests {
    use super::super::features;
    use super::super::structure::Section;
    use super::*;
    use crate::analysis::energy::Arranged;
    use crate::audio::Audio;
    use crate::export::CueKind;

    const RATE: u32 = 44_100;
    const BEAT_MS: u32 = 500;

    fn beats(count: usize) -> Vec<u32> {
        (0..count).map(|i| i as u32 * BEAT_MS).collect()
    }

    fn line(start_ms: u32, text: &str) -> crate::transcribe::Line {
        crate::transcribe::Line { start_ms, end_ms: start_ms + 2_000, text: text.to_string() }
    }

    /// Lines that share no words worth counting, so that a fixture of one-off
    /// lines stays one-off: `Transcript::refrains` groups lines by the words
    /// they share, and "line number 1" is the same line as "line number 2".
    const UNALIKE: [&str; 11] = [
        "copper kettles whistle at dawn",
        "the ferry leaves without us",
        "paper lanterns over the harbour",
        "nobody counted the stairs",
        "velvet curtains and a broken clock",
        "rain on the tin roof again",
        "somebody left the radio playing",
        "a map with no roads on it",
        "the last tram rattles home",
        "glass marbles rolling downhill",
        "cold coffee in a paper cup",
    ];

    fn section(start_bar: usize, end_bar: usize, kind: Kind, intensity: f32) -> Section {
        Section {
            start_beat: (start_bar * 4) as u16 + 1,
            end_beat: (end_bar * 4) as u16 + 1,
            kind,
            intensity,
        }
    }

    /// A track with a backing throughout and a centred "voice" over part of it.
    fn with_voice(total_secs: f32, voice_from: f32, voice_to: f32) -> Audio {
        let frames = (RATE as f32 * total_secs) as usize;
        let mut left = vec![0.0f32; frames];
        let mut right = vec![0.0f32; frames];
        for i in 0..frames {
            let t = i as f32 / RATE as f32;
            let two_pi = 2.0 * std::f32::consts::PI;
            // A wide backing: the same note, out of phase, so it sits nowhere
            // near the middle.
            let backing = 0.3 * (two_pi * 300.0 * t).sin();
            left[i] = backing;
            right[i] = -backing;
            // Plus a kick down the middle, which is centred but too low to be
            // mistaken for a voice.
            let kick = 0.4 * (two_pi * 55.0 * t).sin();
            left[i] += kick;
            right[i] += kick;
            if t >= voice_from && t < voice_to {
                // A centred, wobbling tone in the vocal range.
                let vibrato = (two_pi * 5.0 * t).sin() * 20.0;
                let voice = 0.35 * (two_pi * (900.0 + vibrato) * t).sin();
                left[i] += voice;
                right[i] += voice;
            }
        }
        Audio::new(RATE, vec![left, right]).unwrap()
    }

    #[test]
    fn every_section_start_gets_a_cue() {
        let structure = Structure {
            sections: vec![
                section(0, 8, Kind::Intro, -20.0),
                section(8, 16, Kind::Up, -14.0),
                section(16, 24, Kind::Chorus, -8.0),
            ],
        };
        let audio = with_voice(4.0, 10.0, 10.0);
        let cues = suggest(
            &features::extract(&audio),
            &[],
            None,
            &beats(128),
            &structure,
            0,
            Arranged::UNKNOWN,
        );

        // The first section is the memory cue rather than a hot one: the
        // player already parks at the top of the record, so a hot cue there is
        // a button that does what loading the track did. It keeps the name.
        assert!(!cues[0].is_hot());
        assert_eq!(cues[0].time_ms, 0);
        assert_eq!(cues[0].comment.as_deref(), Some("Start"));

        // The build and the drop are the last two phrases, so they carry G
        // and H's loops, and the drop is D as well (rule 8.5).
        let hot: Vec<(u8, u32, bool)> = cues
            .iter()
            .filter(|c| c.is_hot())
            .map(|c| (c.hot_cue, c.time_ms, c.kind != CueKind::Point))
            .collect();
        let (build, drop) = (8 * 4 * BEAT_MS, 16 * 4 * BEAT_MS);
        assert_eq!(hot, [(7, build, true), (4, drop, false), (8, drop, true)]);
    }

    #[test]
    fn cues_are_named_and_coloured_by_what_they_are() {
        let structure = Structure {
            sections: vec![
                section(0, 8, Kind::Intro, -20.0),
                section(8, 16, Kind::Down, -18.0),
                section(16, 24, Kind::Chorus, -8.0),
            ],
        };
        let cues = suggest(
            &features::extract(&with_voice(4.0, 10.0, 10.0)),
            &[],
            None,
            &beats(128),
            &structure,
            0,
            Arranged::UNKNOWN,
        );
        let hot: Vec<&Cue> = points(&cues);

        // The intro is on the memory cue, where the player parks anyway.
        assert_eq!(cues[0].comment.as_deref(), Some("Start"));
        assert_eq!(hot[0].comment.as_deref(), Some("break"));
        assert_eq!(hot[1].comment.as_deref(), Some("drop"));
        // The drop is red and the breakdown is blue, and they are not the same.
        assert_ne!(hot[0].color, hot[1].color);
        assert_eq!(hot[1].color, Some(Rgb { r: 0xc0, g: 0x3a, b: 0x22 }));
    }

    #[test]
    fn the_first_cue_a_player_parks_on_is_a_memory_cue() {
        let structure = Structure { sections: vec![section(0, 8, Kind::Intro, -20.0)] };
        let cues = suggest(
            &features::extract(&with_voice(4.0, 10.0, 10.0)),
            &[],
            None,
            &beats(64),
            &structure,
            0,
            Arranged::UNKNOWN,
        );
        assert!(!cues[0].is_hot());
        assert_eq!(cues[0].time_ms, 0);
        assert_eq!(cues[0].kind, CueKind::Point);
    }

    #[test]
    fn a_voice_coming_in_gets_its_own_cue() {
        // Twenty seconds of backing, with a voice from ten seconds in.
        let audio = with_voice(20.0, 10.0, 20.0);
        let f = features::extract(&audio);
        let structure = Structure { sections: vec![section(0, 10, Kind::Intro, -20.0)] };
        let cues = suggest(&f, &[], None, &beats(80), &structure, 0, Arranged::UNKNOWN);

        let vocal = cues.iter().find(|c| c.comment.as_deref() == Some("vocal"));
        let vocal = vocal.unwrap_or_else(|| panic!("no vocal cue in {cues:?}"));
        let seconds = vocal.time_ms as f64 / 1000.0;
        assert!((seconds - 10.0).abs() < 1.5, "the voice cue landed at {seconds:.2}s");
    }

    #[test]
    fn an_instrumental_gets_no_vocal_cue() {
        let audio = with_voice(20.0, 100.0, 100.0);
        let f = features::extract(&audio);
        let structure = Structure { sections: vec![section(0, 10, Kind::Intro, -20.0)] };
        let cues = suggest(&f, &[], None, &beats(80), &structure, 0, Arranged::UNKNOWN);
        assert!(cues.iter().all(|c| c.comment.as_deref() != Some("vocal")), "{cues:?}");
    }

    #[test]
    fn a_vocal_cue_lands_on_a_beat() {
        let audio = with_voice(20.0, 10.3, 20.0);
        let f = features::extract(&audio);
        let structure = Structure { sections: vec![section(0, 10, Kind::Intro, -20.0)] };
        let cues = suggest(&f, &[], None, &beats(80), &structure, 0, Arranged::UNKNOWN);
        // All but End, which is where the sound stops whatever the grid says.
        for cue in cues.iter().filter(|cue| cue.comment.as_deref() != Some("End")) {
            assert_eq!(cue.time_ms % BEAT_MS, 0, "a cue at {} ms is off the grid", cue.time_ms);
        }
    }

    #[test]
    fn a_track_with_more_than_eight_moments_keeps_the_useful_ones() {
        let kinds = [
            Kind::Intro,
            Kind::Up,
            Kind::Chorus,
            Kind::Down,
            Kind::Up,
            Kind::Chorus,
            Kind::Down,
            Kind::Up,
            Kind::Chorus,
            Kind::Outro,
        ];
        let sections = kinds
            .iter()
            .enumerate()
            .map(|(i, &kind)| section(i * 8, (i + 1) * 8, kind, -10.0))
            .collect();
        let structure = Structure { sections };
        let cues = suggest(
            &features::extract(&with_voice(4.0, 10.0, 10.0)),
            &[],
            None,
            &beats(400),
            &structure,
            0,
            Arranged::UNKNOWN,
        );

        let hot: Vec<&Cue> = cues.iter().filter(|c| c.is_hot()).collect();
        // No words, so no line for A or C: A takes the first build (6.6), and
        // with no instrumental stretch C is empty. Seven, not eight, so that
        // B and D are what they are on every other record.
        assert_eq!(hot.len(), 7, "{hot:?}");
        let letter = |n: u8| hot.iter().find(|c| c.hot_cue == n).and_then(|c| c.comment.clone());
        assert_eq!((letter(1).as_deref(), letter(3)), (Some("build"), None), "{hot:?}");
        assert_eq!(letter(2).as_deref(), Some("break"), "{hot:?}");
        assert_eq!(letter(4).as_deref(), Some("drop"), "{hot:?}");
        // E the next build before a drop, which is a role, and F by worth the
        // next drop. The outro ends the record, so G and H loop the two
        // phrases before it, the last build and the last drop, rather than
        // either taking a second button (rule 8.5). The intro is under Start.
        let said = |n: u8| letter(n).unwrap_or_default();
        assert_eq!(
            (5..=8).map(said).collect::<Vec<_>>(),
            ["build", "drop", "Build loop", "Drop loop"],
            "{hot:?}"
        );
        // And E to H are in time order.
        let rest: Vec<&&Cue> = hot.iter().filter(|c| c.hot_cue > 4).collect();
        for pair in rest.windows(2) {
            assert!(pair[0].hot_cue < pair[1].hot_cue && pair[0].time_ms < pair[1].time_ms);
        }
    }

    /// The memory cues a set came out with, in the order they were written.
    fn marks(cues: &[Cue]) -> Vec<String> {
        cues.iter()
            .filter(|cue| !cue.is_hot())
            .map(|cue| cue.comment.clone().unwrap_or_default())
            .collect()
    }

    #[test]
    fn the_track_start_lands_on_a_bar_line_rather_than_wherever_tracking_began() {
        // A beat tracker starts at the first beat it heard, which is as likely
        // to be the second or fourth of a bar as the first. Parking the start
        // cue there puts the track a part-bar out of phase with everything
        // that counts in fours — the bar numbers in the transport, a four-bar
        // loop taken on the first press, a second deck being matched to it.
        let times = beats(64);
        let features = features::extract(&with_voice(4.0, 10.0, 10.0));

        // Half-second beats, so skipping one beat is 500 ms.
        for (phase, expected) in [(0usize, 0u32), (1, 500), (2, 1_000), (3, 1_500)] {
            let cues = suggest(
                &features,
                &[],
                None,
                &times,
                &Structure::default(),
                phase,
                Arranged::UNKNOWN,
            );
            let start = cues.iter().find(|cue| !cue.is_hot()).expect("no memory cue at all");
            assert_eq!(
                start.time_ms, expected,
                "a grid whose bar line is {phase} beats in parked at {}",
                start.time_ms
            );
        }
    }

    #[test]
    fn the_start_never_skips_a_whole_bar_looking_for_one() {
        // Three beats is the most it can ever be: the fourth beat of a bar is
        // followed by the first of the next.
        let times = beats(64);
        let features = features::extract(&with_voice(4.0, 10.0, 10.0));
        let cues =
            suggest(&features, &[], None, &times, &Structure::default(), 4, Arranged::UNKNOWN);
        let start = cues.iter().find(|cue| !cue.is_hot()).unwrap();
        assert_eq!(start.time_ms, 0, "a phase of four is a phase of none");
    }

    #[test]
    fn a_section_marker_says_how_long_the_section_runs() {
        // What a player's own phrase strip cannot say. The label there comes
        // from ten fixed strings chosen by the phrase kind and its flag bytes,
        // and the format has no text field to put a number in — so a deck
        // draws "CHORUS 2" for a forty-bar drop and a sixteen-bar one alike.
        // A memory cue's comment is text, and a player shows it.
        let structure = Structure {
            sections: vec![
                section(0, 16, Kind::Intro, -20.0),
                section(16, 56, Kind::Chorus, -6.0),
                section(56, 72, Kind::Chorus, -8.0),
            ],
        };
        let marked = marks(&assemble(0, Some(200_000), &[], sections(&structure, &beats(400))));

        assert!(marked.contains(&"Drop 1 · 40 bars".to_string()), "{marked:?}");
        assert!(marked.contains(&"Drop 2 · 16 bars".to_string()), "{marked:?}");
    }

    #[test]
    fn a_marker_with_no_length_behind_it_is_left_as_it_was() {
        // A moment that is not a section — a hook, a vocal coming in — has no
        // length to report, and inventing one would be worse than the number
        // being absent.
        let candidates = vec![Candidate::new(30_000, Reason::Section(Kind::Chorus))];
        assert_eq!(marks(&assemble(0, Some(200_000), &[], candidates)), ["Start", "Drop 1", "End"]);
    }

    #[test]
    fn sections_are_numbered_within_their_own_kind() {
        // Six markers all reading "drop" say nothing the waveform does not.
        // Numbered within the kind, the list is the arrangement.
        let kinds = [Kind::Intro, Kind::Up, Kind::Chorus, Kind::Down, Kind::Up, Kind::Chorus];
        let candidates = kinds
            .iter()
            .enumerate()
            .map(|(i, &kind)| Candidate::new(i as u32 * 30_000, Reason::Section(kind)))
            .collect();

        assert_eq!(
            marks(&assemble(0, Some(200_000), &[], candidates)),
            ["Start", "Build 1", "Drop 1", "Break 1", "Build 2", "Drop 2", "End"]
        );
    }

    #[test]
    fn the_first_section_is_start_and_is_still_counted() {
        // Start is the intro, so a second intro has to read "Intro 2" — one
        // that started again at one would say there were two first sections.
        let candidates = vec![
            Candidate::new(0, Reason::Section(Kind::Intro)),
            Candidate::new(60_000, Reason::Section(Kind::Intro)),
        ];
        assert_eq!(marks(&assemble(0, None, &[], candidates)), ["Start", "Intro 2"]);
    }

    #[test]
    fn a_sung_line_is_named_by_its_words_wherever_it_lands() {
        // What a player shows while a track is loaded is the comment on the
        // marker, and a CDJ-3000X shows the whole of it. So every landing
        // says the line's words, and nothing else: rule 2.3.2.
        let words = crate::transcribe::Transcript {
            lines: vec![
                line(30_000, "get down"),
                line(60_000, "everybody in the room"),
                line(90_000, "get down"),
                line(120_000, "everybody in the room"),
                line(150_000, "get down"),
            ],
            ..Default::default()
        };
        let mut candidates = vec![Candidate::new(0, Reason::Section(Kind::Intro))];
        candidates.extend(words.moments().iter().map(from_moment));

        let marks = marks(&assemble(0, None, &[], candidates));
        assert_eq!(marks[0], "Start");
        assert_eq!(
            marks.iter().filter(|mark| *mark == "get down").count(),
            3,
            "every landing of the line should say its words: {marks:?}"
        );
        assert_eq!(marks.iter().filter(|mark| *mark == "everybody in the room").count(), 2);
        assert!(
            !marks.iter().any(|mark| mark.starts_with('V')),
            "a line's marker is its words and nothing else: {marks:?}"
        );
    }

    #[test]
    fn a_verse_marker_carries_the_whole_line() {
        let words = crate::transcribe::Transcript {
            lines: vec![
                line(30_000, "everybody in the room put your hands up"),
                line(90_000, "everybody in the room put your hands up"),
            ],
            ..Default::default()
        };
        let mut candidates = vec![Candidate::new(0, Reason::Section(Kind::Intro))];
        candidates.extend(words.moments().iter().map(from_moment));

        let marks = marks(&assemble(0, None, &[], candidates));
        assert_eq!(
            marks.iter().filter(|mark| *mark == "everybody in the room put your hands up").count(),
            2,
            "{marks:?}"
        );
    }

    #[test]
    fn a_line_the_recogniser_wrote_two_ways_is_labelled_one_way() {
        // Close enough to be the same line is close enough to carry the same
        // marker: two spellings of one hook read as two hooks in a booth.
        let words = crate::transcribe::Transcript {
            lines: vec![
                line(30_000, "hold me closer now"),
                line(90_000, "hold me closer, now"),
                line(150_000, "hold me closer now"),
            ],
            ..Default::default()
        };
        let mut candidates = vec![Candidate::new(0, Reason::Section(Kind::Intro))];
        candidates.extend(words.moments().iter().map(from_moment));

        let marks = marks(&assemble(0, None, &[], candidates));
        let verses: Vec<&String> = marks.iter().filter(|mark| mark.contains("closer")).collect();
        assert_eq!(verses.len(), 3, "{marks:?}");
        assert!(
            verses.iter().all(|mark| *mark == verses[0]),
            "one line should read one way: {verses:?}"
        );
    }

    #[test]
    fn the_end_marker_is_written_over_a_marker_less_than_half_a_second_before_it() {
        // Two markers on one moment is one to step over every time, and of
        // the two, End is the one a DJ looks for.
        let candidates = vec![Candidate::new(200_000, Reason::Section(Kind::Outro))];
        assert_eq!(marks(&assemble(0, Some(200_100), &[], candidates)), ["Start", "End"]);
        let candidates = vec![Candidate::new(200_000, Reason::Section(Kind::Outro))];
        assert_eq!(
            marks(&assemble(0, Some(201_000), &[], candidates)),
            ["Start", "Outro 1", "End"]
        );
    }

    #[test]
    fn the_end_marker_is_not_written_on_top_of_start() {
        assert_eq!(marks(&assemble(1_000, Some(1_200), &[], Vec::new())), ["Start"]);
    }

    #[test]
    fn the_hook_is_cued_with_the_words_that_make_it_one() {
        let words = crate::transcribe::Transcript {
            lines: vec![
                line(30_000, "hold me closer now"),
                line(90_000, "hold me closer now"),
                line(150_000, "hold me closer now"),
            ],
            ..Default::default()
        };
        let mut candidates = vec![Candidate::new(0, Reason::Section(Kind::Intro))];
        candidates.extend(words.moments().iter().map(from_moment));
        let cues = assemble(0, None, &[], candidates);

        let hot: Vec<&Cue> = cues.iter().filter(|c| c.is_hot()).collect();
        let hook = hot.iter().find(|c| c.time_ms == 30_000).expect("no cue on the hook");
        assert_eq!(hook.comment.as_deref(), Some("hold me closer now"));
        // Once, not once per airing, and not again where it comes back from
        // its longest absence: eight cues spent more than once on the same
        // words is eight cues covering fewer than eight things.
        let with_the_words: Vec<u32> = hot
            .iter()
            .filter(|c| c.comment.as_deref() == hook.comment.as_deref())
            .map(|c| c.time_ms)
            .collect();
        assert_eq!(with_the_words, vec![30_000], "{hot:?}");
    }

    #[test]
    fn the_slots_the_words_give_back_go_to_the_arrangement() {
        // The point of the whole change. A track whose hook comes round five
        // times, with an arrangement to match: before, the words took six of
        // the eight and the breaks and builds were pushed out.
        let words = crate::transcribe::Transcript {
            lines: (0..5).map(|i| line(30_000 + i * 60_000, "hold me closer now")).collect(),
            ..Default::default()
        };
        let kinds = [
            Kind::Intro,
            Kind::Up,
            Kind::Chorus,
            Kind::Down,
            Kind::Chorus,
            Kind::Down,
            Kind::Outro,
        ];
        let mut candidates: Vec<Candidate> = kinds
            .iter()
            .enumerate()
            .map(|(i, &kind)| Candidate::new(i as u32 * 45_000, Reason::Section(kind)))
            .collect();
        candidates.extend(words.moments().iter().map(from_moment));

        let hot: Vec<Cue> =
            assemble(0, None, &[], candidates).into_iter().filter(Cue::is_hot).collect();
        let named = |what: &str| hot.iter().filter(|c| c.comment.as_deref() == Some(what)).count();

        assert_eq!(named("hold me closer now"), 1, "the hook took more than one slot: {hot:?}");
        // The first drop, which is D, lands where the hook is sung, so the
        // hook is D's and says so; with no other line on the record, A takes
        // the build rather than a second button on the same words (rules 7.3
        // and 6.6).
        let on = |n: u8| hot.iter().find(|c| c.hot_cue == n).and_then(|c| c.comment.clone());
        assert_eq!(on(4).as_deref(), Some("hold me closer now"), "{hot:?}");
        assert_eq!(on(1).as_deref(), Some("build"), "{hot:?}");
        // And the arrangement got the rest, saying what it is.
        assert_eq!(named("drop"), 1, "{hot:?}");
        assert_eq!(named("break"), 2, "{hot:?}");
    }

    #[test]
    fn the_hook_survives_a_track_with_more_moments_than_a_player_has_cues() {
        // Ten sections, all of them loud, plus a hook halfway through. Eight
        // slots; the hook takes one of them whatever else is going on.
        let mut candidates: Vec<Candidate> =
            (0..10).map(|i| Candidate::new(i * 20_000, Reason::Section(Kind::Chorus))).collect();
        candidates.push(Candidate::named(95_000, Reason::Hook, "hold me closer now").of_line(0));

        let cues = assemble(0, None, &[], candidates);
        let hot: Vec<&Cue> = cues.iter().filter(|c| c.is_hot()).collect();
        // A, the main drop on D, and two of the rest on E and F: no break
        // for B, nothing for C without a second line, and no grid to loop G
        // and H by.
        assert_eq!(hot.len(), 4, "{hot:?}");
        assert!(
            hot.iter()
                .any(|c| c.hot_cue == 1 && c.comment.as_deref() == Some("hold me closer now")),
            "the hook was dropped for a drop: {hot:?}"
        );
    }

    #[test]
    fn a_drop_that_is_also_the_hook_is_one_cue_on_d_that_says_the_words() {
        let candidates = vec![
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::named(60_200, Reason::Hook, "hold me closer now").of_line(0),
        ];
        let cues = assemble(0, None, &[], candidates);

        let hot: Vec<&Cue> = cues.iter().filter(|c| c.is_hot()).collect();
        assert_eq!(hot.len(), 1, "two markers half a second apart: {hot:?}");
        // The section keeps the moment — it is on the grid — and the words
        // come with it. It is D, the main drop, and A, with no other line to
        // give it, is empty: rules 6.5 and 7.3.
        assert_eq!(hot[0].hot_cue, 4);
        assert_eq!(hot[0].time_ms, 60_000);
        assert_eq!(hot[0].comment.as_deref(), Some("hold me closer now"));
        assert_eq!(hot[0].color, Some(Reason::Section(Kind::Chorus).color()));
    }

    /// Six lines with nothing in common, so the grouping keeps them apart and
    /// the track genuinely repeats nothing. Lines that differ by one word do
    /// not do: the whole point of the grouping is that those are one line.
    const VERSE: [&str; 6] = [
        "walking through the city at night",
        "nobody told me it would end",
        "a coat on the back of a chair",
        "every window on the eighteenth floor",
        "she said wait for the rain",
        "counting the stops to the river",
    ];

    /// The hot cues that jump rather than loop: everything but G and H.
    fn points(cues: &[Cue]) -> Vec<&Cue> {
        cues.iter().filter(|c| c.is_hot() && c.kind == CueKind::Point).collect()
    }

    /// The hot cues a set came out with, in time order.
    fn buttons(cues: &[Cue]) -> Vec<String> {
        cues.iter()
            .filter(|cue| cue.is_hot())
            .map(|cue| cue.comment.clone().unwrap_or_default())
            .collect()
    }

    #[test]
    fn a_track_where_nothing_repeats_still_comes_back_with_lyric_cues() {
        // The fault: a rap, a live take, a record with one verse and no
        // chorus has no hook and no refrains, so the words came back with one
        // marker for the voice arriving and nothing else. Its lines are what
        // it has.
        let words = crate::transcribe::Transcript {
            lines: VERSE
                .iter()
                .enumerate()
                .map(|(i, text)| line(20_000 + i as u32 * 40_000, text))
                .collect(),
            ..Default::default()
        };
        let mut candidates = vec![
            Candidate::new(0, Reason::Section(Kind::Intro)),
            Candidate::new(100_000, Reason::Section(Kind::Chorus)),
        ];
        candidates.extend(words.moments().iter().map(from_moment));

        let hot = buttons(&assemble(0, None, &[], candidates));
        // D says the line it lands on, and E and F go to two more.
        let sung = hot.iter().filter(|name| VERSE.contains(&name.as_str())).count();
        assert!(sung >= 3, "the spare buttons should have gone to the words: {hot:?}");
        assert!(hot.len() <= HOT_CUES, "{hot:?}");
    }

    /// A record with nine things worth a button, the hook a bar after the
    /// first drop.
    fn the_hook_a_bar_after_the_drop() -> Vec<Candidate> {
        let words = crate::transcribe::Transcript {
            lines: vec![line(62_000, "hold me closer now"), line(140_000, "hold me closer now")],
            ..Default::default()
        };
        let mut candidates = vec![
            Candidate::new(0, Reason::Section(Kind::Intro)),
            Candidate::new(50_000, Reason::Section(Kind::Up)),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(100_000, Reason::Section(Kind::Down)),
            Candidate::new(150_000, Reason::Section(Kind::Up)),
            Candidate::new(160_000, Reason::Section(Kind::Chorus)),
            Candidate::new(200_000, Reason::Section(Kind::Down)),
            Candidate::new(220_000, Reason::Section(Kind::Chorus)),
            Candidate::new(240_000, Reason::Section(Kind::Outro)),
        ];
        candidates.extend(words.moments().iter().map(from_moment));
        candidates
    }

    #[test]
    fn of_two_buttons_closer_than_two_bars_the_first_keeps_its_and_the_second_goes_elsewhere() {
        // Between two of the rest, E to H: a build and a drop a bar after it.
        // Pressed, the build is at the drop in a bar, so a button on the drop
        // as well is a second button for one place. The drop stays a marker,
        // and its button goes to the break next in line. The first build is
        // there to stand in on A (6.6), so that the pair is E to H's.
        let candidates = vec![
            Candidate::new(30_000, Reason::Section(Kind::Up)),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(100_000, Reason::Section(Kind::Down)),
            Candidate::new(140_000, Reason::Section(Kind::Up)),
            Candidate::new(142_000, Reason::Section(Kind::Chorus)),
            Candidate::new(200_000, Reason::Section(Kind::Down)),
            Candidate::new(220_000, Reason::Section(Kind::Chorus)),
            Candidate::new(240_000, Reason::Section(Kind::Outro)),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        let hot: Vec<(u8, u32)> =
            cues.iter().filter(|cue| cue.is_hot()).map(|cue| (cue.hot_cue, cue.time_ms)).collect();
        assert_eq!(
            hot,
            vec![
                (1, 30_000),
                (4, 60_000),
                (2, 100_000),
                (5, 140_000),
                (7, 200_000),
                (8, 220_000),
                // The outro ends the record, so G and H loop the two phrases
                // before it, and the outro takes F by worth.
                (6, 240_000)
            ],
            "{cues:?}"
        );
        assert!(cues.iter().any(|cue| !cue.is_hot() && cue.time_ms == 142_000), "{cues:?}");
    }

    #[test]
    fn a_main_drop_a_bar_before_the_hook_keeps_d_and_says_the_hook() {
        // Pressed, D plays into the hook a bar later, so the hook is D's: D
        // says its words and no other button is spent on them. It was the
        // other way round — the hook took A and D was left empty — which left
        // the one button pressed without looking doing nothing on exactly the
        // record where it was the drop and the hook at once. With no other
        // line on the record, A takes the build instead: rules 7.2, 7.3 and
        // 6.6. The outro ends the record, so G and H loop the last break and
        // the last drop (8.5).
        let cues = assemble(0, None, &beats(600), the_hook_a_bar_after_the_drop());
        let hot: Vec<(u8, u32)> =
            cues.iter().filter(|cue| cue.is_hot()).map(|cue| (cue.hot_cue, cue.time_ms)).collect();
        assert_eq!(
            hot,
            vec![
                (1, 50_000),
                (4, 60_000),
                (2, 100_000),
                (5, 150_000),
                (6, 160_000),
                (7, 200_000),
                (8, 220_000)
            ],
            "{cues:?}"
        );
        let d = cues.iter().find(|cue| cue.hot_cue == 4).unwrap();
        assert_eq!(d.comment.as_deref(), Some("hold me closer now"));
        // Its airings are markers, the one D plays into included.
        assert!(cues.iter().any(|cue| !cue.is_hot() && cue.time_ms == 62_000), "{cues:?}");
    }

    #[test]
    fn where_d_has_the_hook_a_is_the_next_most_repeated_line_and_c_the_one_after() {
        // Rule 7.4, the user's example: if the drop points to the hook, the
        // hook button takes the next most common line.
        let words = crate::transcribe::Transcript {
            lines: vec![
                line(20_000, "take me home tonight"),
                line(30_000, "into the night we go"),
                line(40_000, "one more time"),
                line(62_000, "hold me closer now"),
                line(90_000, "take me home tonight"),
                line(110_000, "into the night we go"),
                line(120_000, "one more time"),
                line(140_000, "hold me closer now"),
                line(170_000, "take me home tonight"),
                line(180_000, "hold me closer now"),
                line(230_000, "hold me closer now"),
            ],
            ..Default::default()
        };
        let mut candidates = vec![
            Candidate::new(0, Reason::Section(Kind::Intro)),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(100_000, Reason::Section(Kind::Down)),
        ];
        candidates.extend(words.moments().iter().map(from_moment));
        let (cues, reasons) = assemble_with_reasons(0, None, &beats(600), candidates);
        let on = |n: u8| cues.iter().find(|c| c.hot_cue == n).and_then(|c| c.comment.clone());
        assert_eq!(on(4).as_deref(), Some("hold me closer now"), "{cues:?}");
        assert_eq!(on(1).as_deref(), Some("take me home tonight"), "{cues:?}");
        assert_eq!(on(3).as_deref(), Some("into the night we go"), "{cues:?}");
        // And the line role in E to H the one after that.
        let rest: Vec<String> =
            cues.iter().filter(|c| c.hot_cue > 4).filter_map(|c| c.comment.clone()).collect();
        assert!(rest.contains(&"one more time".to_string()), "{cues:?}");
        // Each line on one button.
        for line in ["hold me closer now", "take me home tonight", "into the night we go"] {
            let buttons = cues.iter().filter(|c| c.is_hot() && c.comment.as_deref() == Some(line));
            assert_eq!(buttons.count(), 1, "{line}: {cues:?}");
        }
        // A is accounted for as the hook's button, whichever line it is.
        let hot: Vec<&Cue> = cues.iter().filter(|c| c.is_hot()).collect();
        let a = hot.iter().position(|c| c.hot_cue == 1).unwrap();
        assert_eq!(reasons[a], Reason::Hook);
    }

    #[test]
    fn the_main_break_landing_on_a_line_keeps_b_and_says_the_line() {
        let words = crate::transcribe::Transcript {
            lines: vec![
                line(40_000, "hold me closer now"),
                line(100_000, "hold me closer now"),
                line(160_000, "hold me closer now"),
            ],
            ..Default::default()
        };
        let mut candidates = vec![
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate { bars: Some(16), ..Candidate::new(100_000, Reason::Section(Kind::Down)) },
        ];
        candidates.extend(words.moments().iter().map(from_moment));
        let cues = assemble(0, None, &beats(600), candidates);
        let on = |n: u8| cues.iter().find(|c| c.hot_cue == n).and_then(|c| c.comment.clone());
        assert_eq!(on(2).as_deref(), Some("hold me closer now"), "{cues:?}");
        assert_eq!(on(1), None, "the hook is B's, and there is no other line: {cues:?}");
    }

    #[test]
    fn a_line_starting_more_than_two_bars_after_the_drop_is_not_the_drops() {
        // Two bars is where two buttons stop being one place, so a line
        // further in than that is somewhere else, and keeps A.
        let words = crate::transcribe::Transcript {
            lines: vec![line(66_000, "hold me closer now"), line(140_000, "hold me closer now")],
            ..Default::default()
        };
        let mut candidates = vec![Candidate::new(60_000, Reason::Section(Kind::Chorus))];
        candidates.extend(words.moments().iter().map(from_moment));
        let cues = assemble(0, None, &beats(600), candidates);
        let on = |n: u8| cues.iter().find(|c| c.hot_cue == n).and_then(|c| c.comment.clone());
        assert_eq!(on(4).as_deref(), Some("drop"), "{cues:?}");
        assert_eq!(on(1).as_deref(), Some("hold me closer now"), "{cues:?}");
    }

    #[test]
    fn a_button_plays_into_a_line_from_a_beat_before_it_to_two_bars_after() {
        let grid = beats(600);
        // 500 ms a beat, so two bars is 4 s.
        assert!(points_to(&grid, 60_000, 60_000));
        assert!(points_to(&grid, 60_000, 63_500));
        assert!(!points_to(&grid, 60_000, 64_000));
        assert!(points_to(&grid, 60_000, 59_500), "a pickup a beat before");
        assert!(!points_to(&grid, 60_000, 59_000));
        // With no grid, only the same moment.
        assert!(points_to(&[], 60_000, 60_400));
        assert!(!points_to(&[], 60_000, 61_000));
    }

    /// Bars at these levels, `count` of each, for [`super::super::energy::shape`].
    fn played(parts: &[(f32, usize)]) -> Vec<f32> {
        parts.iter().flat_map(|&(level, count)| std::iter::repeat_n(level, count)).collect()
    }

    #[test]
    fn the_drop_after_the_later_of_two_breaks_as_long_is_d_though_an_earlier_one_is_louder() {
        // 500 ms beats, so a bar is two seconds: drops at bars 16, 64 and 112,
        // the one at 64 the loudest; breaks of sixteen bars each at bars 48 and
        // 96. B is the later break, and D the drop that answers it.
        let grid = beats(600);
        let shape = super::super::energy::shape(&played(&[
            (20.0, 16),
            (80.0, 32),
            (40.0, 16),
            (95.0, 32),
            (10.0, 16),
            (80.0, 16),
            (20.0, 16),
        ]));
        let mut candidates = vec![
            Candidate::new(32_000, Reason::Section(Kind::Chorus)),
            Candidate::new(96_000, Reason::Section(Kind::Down)),
            Candidate::new(128_000, Reason::Section(Kind::Chorus)),
            Candidate::new(192_000, Reason::Section(Kind::Down)),
            Candidate::new(224_000, Reason::Section(Kind::Chorus)),
        ];
        mark_the_main_ones(&mut candidates, &grid, &shape);
        let hot: Vec<(u8, u32)> = assemble(0, None, &grid, candidates)
            .iter()
            .filter(|cue| cue.is_hot())
            .map(|cue| (cue.hot_cue, cue.time_ms))
            .collect();
        assert!(hot.contains(&(4, 224_000)), "{hot:?}");
        assert!(hot.contains(&(2, 192_000)), "{hot:?}");
    }

    /// A section named a break, `bars` long, at `at`.
    fn break_of(at: u32, bars: u16) -> Candidate {
        Candidate { bars: Some(bars), ..Candidate::new(at, Reason::Section(Kind::Down)) }
    }

    /// The time of each hot cue with this letter.
    fn on(letter: u8, cues: &[Cue]) -> Vec<u32> {
        cues.iter().filter(|cue| cue.is_hot() && cue.hot_cue == letter).map(|c| c.time_ms).collect()
    }

    #[test]
    fn with_nothing_measured_b_is_the_long_break_later_on_not_a_short_one_at_the_top() {
        let grid = beats(600);
        let candidates = vec![
            break_of(8_000, 2),
            Candidate::new(32_000, Reason::Section(Kind::Chorus)),
            break_of(150_000, 16),
            Candidate::new(182_000, Reason::Section(Kind::Chorus)),
        ];
        assert_eq!(on(2, &assemble(0, None, &grid, candidates)), [150_000]);
    }

    #[test]
    fn a_break_of_two_bars_is_never_b_and_b_is_left_empty() {
        let grid = beats(600);
        let candidates =
            vec![break_of(40_000, 2), Candidate::new(60_000, Reason::Section(Kind::Chorus))];
        let cues = assemble(0, None, &grid, candidates);
        assert!(on(2, &cues).is_empty(), "{cues:?}");
        assert!(
            cues.iter().any(|cue| !cue.is_hot() && cue.time_ms == 40_000),
            "it lost its marker as well: {cues:?}"
        );
    }

    #[test]
    fn of_breaks_about_as_long_the_later_is_b() {
        // Ten bars and nine: the same length, as section edges go.
        let grid = beats(600);
        let candidates = vec![
            break_of(40_000, 10),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            break_of(160_000, 9),
            Candidate::new(178_000, Reason::Section(Kind::Chorus)),
        ];
        assert_eq!(on(2, &assemble(0, None, &grid, candidates)), [160_000]);
    }

    #[test]
    fn a_break_of_two_bars_does_not_take_one_of_the_other_buttons_either() {
        let grid = beats(600);
        let candidates = vec![
            break_of(40_000, 2),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            break_of(150_000, 16),
            Candidate::new(182_000, Reason::Section(Kind::Chorus)),
        ];
        let cues = assemble(0, None, &grid, candidates);
        assert!(!cues.iter().any(|cue| cue.is_hot() && cue.time_ms == 40_000), "{cues:?}");
    }

    #[test]
    fn the_main_break_found_by_energy_is_marked_as_long_as_it_measured() {
        // The arrangement split a two-bar section off the front of the break
        // the energy measured from bar 48 to 64: the marker says sixteen.
        let grid = beats(600);
        let shape = super::super::energy::shape(&played(&[
            (20.0, 16),
            (80.0, 32),
            (10.0, 16),
            (90.0, 32),
            (20.0, 16),
        ]));
        let mut candidates = vec![
            Candidate::new(32_000, Reason::Section(Kind::Chorus)),
            break_of(96_000, 2),
            Candidate::new(128_000, Reason::Section(Kind::Chorus)),
        ];
        mark_the_main_ones(&mut candidates, &grid, &shape);
        let cues = assemble(0, None, &grid, candidates);
        assert_eq!(on(2, &cues), [96_000], "{cues:?}");
        assert!(
            cues.iter().any(|cue| !cue.is_hot()
                && cue.time_ms == 96_000
                && cue.comment.as_deref().is_some_and(|said| said.contains("16 bars"))),
            "{cues:?}"
        );
    }

    #[test]
    fn a_section_named_a_break_that_plays_like_the_drop_is_the_drop() {
        // The arrangement called the stretch from bar 48 a break; it is the
        // loudest part of the record, so it is D, and its marker says drop.
        let grid = beats(600);
        let shape = super::super::energy::shape(&played(&[(20.0, 48), (90.0, 32), (20.0, 32)]));
        let mut candidates = vec![
            Candidate::new(0, Reason::Section(Kind::Intro)),
            Candidate::new(97_000, Reason::Section(Kind::Down)),
        ];
        mark_the_main_ones(&mut candidates, &grid, &shape);
        assert_eq!(
            (candidates[1].reason, candidates[1].main),
            (Reason::Section(Kind::Chorus), true),
            "{candidates:?}"
        );
    }

    #[test]
    fn a_drop_the_arrangement_missed_is_found_by_its_energy_and_is_d() {
        // No section starts anywhere near bar 48, where the record is loudest:
        // the analysis missed the drop, and the energy puts D on its bar line.
        let grid = beats(600);
        let shape = super::super::energy::shape(&played(&[(20.0, 48), (90.0, 32), (20.0, 32)]));
        let mut candidates = vec![
            Candidate::new(0, Reason::Section(Kind::Intro)),
            Candidate::new(200_000, Reason::Section(Kind::Outro)),
        ];
        mark_the_main_ones(&mut candidates, &grid, &shape);
        let hot: Vec<(u8, u32)> = assemble(0, None, &grid, candidates)
            .iter()
            .filter(|cue| cue.is_hot())
            .map(|cue| (cue.hot_cue, cue.time_ms))
            .collect();
        assert!(hot.contains(&(4, 96_000)), "{hot:?}");
        // And it is a place inside a phrase, not one: of the two phrases the
        // arrangement found, the outro ends the record and isn't counted, so
        // H loops the intro and G has nothing (rules 8.5.3 and 8.5.4).
        assert!(hot.contains(&(8, 0)) && !hot.iter().any(|&(n, _)| n == 7), "{hot:?}");
    }

    #[test]
    fn c_is_the_second_most_repeated_line_and_the_hook_coming_back_is_a_marker() {
        // The hook three times, on A where it first lands; a second line
        // twice, on C; and the hook back on the first bar of a drop that is
        // not the main one, which is a marker and not a second button for
        // the hook.
        let words = crate::transcribe::Transcript {
            lines: vec![
                line(30_000, "hold me closer now"),
                line(40_000, "and I don't want to go home"),
                line(90_000, "hold me closer now"),
                line(100_000, "and I don't want to go home"),
                line(150_000, "hold me closer now"),
            ],
            ..Default::default()
        };
        let mut candidates = vec![
            Candidate::new(10_000, Reason::Section(Kind::Chorus)),
            Candidate::new(50_000, Reason::Section(Kind::Down)),
            Candidate::new(90_000, Reason::Section(Kind::Chorus)),
        ];
        candidates.extend(words.moments().iter().map(from_moment));
        let hot: Vec<(u8, u32, String)> = assemble(0, None, &[], candidates)
            .iter()
            .filter(|cue| cue.is_hot())
            .map(|cue| (cue.hot_cue, cue.time_ms, cue.comment.clone().unwrap_or_default()))
            .collect();
        assert!(hot.contains(&(1, 30_000, "hold me closer now".into())), "{hot:?}");
        assert!(hot.contains(&(3, 40_000, "and I don't want to go home".into())), "{hot:?}");
        assert!(hot.contains(&(4, 10_000, "drop".into())), "{hot:?}");
        assert!(hot.contains(&(2, 50_000, "break".into())), "{hot:?}");
        let hook = hot.iter().filter(|(_, _, said)| said == "hold me closer now").count();
        assert_eq!(hook, 1, "the hook is under one button: {hot:?}");
    }

    #[test]
    fn a_record_with_one_line_that_comes_round_leaves_c_empty() {
        let words = crate::transcribe::Transcript {
            lines: vec![line(30_000, "hold me closer now"), line(90_000, "hold me closer now")],
            ..Default::default()
        };
        let mut candidates = vec![Candidate::new(10_000, Reason::Section(Kind::Chorus))];
        candidates.extend(words.moments().iter().map(from_moment));
        let cues = assemble(0, None, &[], candidates);
        assert!(!cues.iter().any(|cue| cue.is_hot() && cue.hot_cue == 3), "{cues:?}");
    }

    #[test]
    fn a_second_line_landing_on_a_section_keeps_c_with_its_words() {
        // Folded into the build it lands on, which wins the moment and keeps
        // the line's words: still the second line, and still C.
        let mut candidates = vec![
            Candidate::new(10_000, Reason::Section(Kind::Chorus)),
            Candidate::new(70_000, Reason::Section(Kind::Up)),
            Candidate::named(30_000, Reason::Hook, "hold me closer now").of_line(0),
        ];
        candidates.push(Candidate::named(70_200, Reason::SecondLine, "take me home").of_line(1));
        let hot: Vec<(u8, u32, String)> = assemble(0, None, &[], candidates)
            .iter()
            .filter(|cue| cue.is_hot())
            .map(|cue| (cue.hot_cue, cue.time_ms, cue.comment.clone().unwrap_or_default()))
            .collect();
        assert!(hot.contains(&(3, 70_000, "take me home".into())), "{hot:?}");
    }

    #[test]
    fn the_second_line_gives_way_to_the_break_a_bar_after_it() {
        // The four in their order — A, D, B, C — when two are too close. A
        // bar before the break rather than after it, where the break would
        // play into the line and the line would be the break's.
        let candidates = vec![
            Candidate::new(10_000, Reason::Section(Kind::Chorus)),
            Candidate::new(50_000, Reason::Section(Kind::Down)),
            Candidate::named(30_000, Reason::Hook, "hold me closer now").of_line(0),
            Candidate::named(48_000, Reason::SecondLine, "take me home").of_line(1),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        let hot: Vec<u8> = points(&cues).iter().map(|cue| cue.hot_cue).collect();
        assert_eq!(hot, [4, 1, 2], "C is left empty: {cues:?}");
        let b = cues.iter().find(|cue| cue.hot_cue == 2).unwrap();
        assert_eq!(b.comment.as_deref(), Some("break"), "the line is not the break's");
    }

    #[test]
    fn without_a_grid_no_two_buttons_are_too_close() {
        // Bars are the grid's to say. With none, the drop keeps its button a
        // second before the hook, as it did before the rule.
        let cues = assemble(0, None, &[], the_hook_a_bar_after_the_drop());
        assert!(cues.iter().any(|cue| cue.is_hot() && cue.time_ms == 60_000), "{cues:?}");
        assert!(cues.iter().any(|cue| cue.is_hot() && cue.time_ms == 62_000), "{cues:?}");
    }

    #[test]
    fn a_record_that_opens_on_its_hook_still_has_the_hook_on_a() {
        // A hot cue where the memory cue already is does what loading the track
        // does, and is left off for that — but not the hook's: the hook always
        // has a button, and A is where it is.
        let words = crate::transcribe::Transcript {
            lines: vec![line(0, "hold me closer now"), line(90_000, "hold me closer now")],
            ..Default::default()
        };
        let mut candidates = vec![Candidate::new(30_000, Reason::Section(Kind::Chorus))];
        candidates.extend(words.moments().iter().map(from_moment));
        let cues = assemble(0, None, &beats(600), candidates);
        let hot: Vec<(u8, u32)> =
            points(&cues).iter().map(|cue| (cue.hot_cue, cue.time_ms)).collect();
        assert_eq!(hot, vec![(1, 0), (4, 30_000)]);
    }

    #[test]
    fn the_main_drop_keeps_its_button_over_a_build_a_bar_before_it() {
        // Of two within two bars the earlier keeps its button, except where
        // the later is one of the fixed four: D is the main drop on every
        // record, so the build gives way.
        let candidates = vec![
            Candidate::new(58_000, Reason::Section(Kind::Up)),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(100_000, Reason::Section(Kind::Down)),
            Candidate::new(160_000, Reason::Section(Kind::Chorus)),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        let hot: Vec<u32> = points(&cues).iter().map(|cue| cue.time_ms).collect();
        assert_eq!(hot, vec![60_000, 100_000], "{cues:?}");
        assert!(cues.iter().any(|cue| !cue.is_hot() && cue.time_ms == 58_000), "{cues:?}");
    }

    #[test]
    fn two_buttons_two_bars_apart_are_both_kept() {
        let candidates = vec![
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(64_000, Reason::Section(Kind::Down)),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        let hot: Vec<u32> = points(&cues).iter().map(|cue| cue.time_ms).collect();
        assert_eq!(hot, vec![60_000, 64_000]);
    }

    #[test]
    fn the_buttons_are_lettered_by_what_they_are_for_and_the_rest_by_what_a_remix_reaches_for() {
        // Everything on offer: six sections past the start, a hook that comes
        // back after a long break, a second, shorter line — between lines sung
        // as often, the longer is the hook — and a verse of one-off lines. A
        // is the hook, B the break, C the second line, D the first drop, E
        // the build in, which is a role, and F the second drop, by worth —
        // not the hook again where it comes back nor any verse line. No grid,
        // so nothing to loop G and H by.
        let mut lines = vec![
            line(64_000, "hold me closer now"),
            line(70_000, "take me home"),
            line(184_000, "hold me closer now"),
            line(190_000, "take me home"),
        ];
        for (i, text) in VERSE.iter().enumerate() {
            lines.push(line(10_000 + i as u32 * 7_000, text));
        }
        let words = crate::transcribe::Transcript { lines, ..Default::default() };
        let sections = [
            (0, Kind::Intro),
            (30_000, Kind::Up),
            (60_000, Kind::Chorus),
            (120_000, Kind::Down),
            (150_000, Kind::Up),
            (180_000, Kind::Chorus),
            (240_000, Kind::Outro),
        ];
        let mut candidates: Vec<Candidate> =
            sections.iter().map(|&(at, kind)| Candidate::new(at, Reason::Section(kind))).collect();
        candidates.extend(words.moments().iter().map(from_moment));

        let hot: Vec<(u8, u32)> = assemble(0, None, &[], candidates)
            .into_iter()
            .filter(Cue::is_hot)
            .map(|cue| (cue.hot_cue, cue.time_ms))
            .collect();
        assert_eq!(
            hot,
            vec![(5, 30_000), (4, 60_000), (1, 64_000), (3, 70_000), (2, 120_000), (6, 180_000)],
            "{hot:?}"
        );
    }

    #[test]
    fn e_and_f_go_to_the_build_and_the_instrumental_stretch_before_the_next_line() {
        // The same record with eight bars of nothing sung at 200 s, and a
        // third line that comes round, after the hook on A and the second line
        // on C. With G and H held for the loops, E and F are two buttons for
        // three roles: the build and the stretch have theirs, and the third
        // line is a marker (rules 8.1 and 8.5).
        let mut lines = vec![
            line(64_000, "hold me closer now"),
            line(70_000, "take me home"),
            line(100_000, "go go go"),
            line(184_000, "hold me closer now"),
            line(190_000, "take me home"),
            line(220_000, "go go go"),
        ];
        for (i, text) in VERSE.iter().enumerate() {
            lines.push(line(10_000 + i as u32 * 7_000, text));
        }
        let words = crate::transcribe::Transcript { lines, ..Default::default() };
        let sections = [
            (0, Kind::Intro),
            (30_000, Kind::Up),
            (60_000, Kind::Chorus),
            (120_000, Kind::Down),
            (150_000, Kind::Up),
            (180_000, Kind::Chorus),
            (240_000, Kind::Outro),
        ];
        let mut candidates: Vec<Candidate> =
            sections.iter().map(|&(at, kind)| Candidate::new(at, Reason::Section(kind))).collect();
        candidates.extend(words.moments().iter().map(from_moment));
        candidates
            .push(Candidate { bars: Some(16), ..Candidate::new(200_000, Reason::Instrumental) });

        let cues = assemble(0, None, &[], candidates);
        let hot: Vec<u32> = cues.iter().filter(|cue| cue.is_hot()).map(|cue| cue.time_ms).collect();
        assert_eq!(hot, vec![30_000, 60_000, 64_000, 70_000, 120_000, 200_000]);
        assert!(
            marks(&cues).iter().any(|mark| mark == "Instrumental \u{b7} 16 bars"),
            "{:?}",
            marks(&cues)
        );
    }

    #[test]
    fn the_longest_stretch_with_nothing_sung_is_cued_at_its_phrase_line() {
        // 120 BPM: a bar is two seconds. Singing until 36.5 s and again from
        // 80 s leaves 43.5 s, twenty-one bars from the bar line at 38 s; the
        // four-bar boundary at 40 s still leaves twenty, so the cue goes
        // there. A gap of six bars elsewhere is not a stretch, and the intro
        // and the outro are not looked at however long they are.
        let grid: Vec<u32> = (0..400).map(|i| i * 500).collect();
        let sung = [(20_000, 22_000), (34_500, 36_500), (80_000, 82_000), (94_000, 96_000)];
        let stretch = instrumental_stretch(&grid, &sung).expect("a stretch");
        assert_eq!(
            (stretch.time_ms, stretch.bars, stretch.reason),
            (40_000, Some(20), Reason::Instrumental)
        );

        // Where taking the phrase line would leave too few bars, the bar
        // line itself: singing until 36.5 s and again from 55 s is eight whole bars
        // from 38 s and only seven from 40 s.
        let short =
            instrumental_stretch(&grid, &[(34_500, 36_500), (55_000, 57_000)]).expect("a stretch");
        assert_eq!((short.time_ms, short.bars), (38_000, Some(8)));

        assert!(instrumental_stretch(&grid, &[(34_500, 36_500), (50_000, 52_000)]).is_none());
        assert!(
            instrumental_stretch(&grid, &[(100_000, 102_000)]).is_none(),
            "the intro is not a stretch"
        );
        assert!(instrumental_stretch(&[], &sung).is_none());
    }

    #[test]
    fn a_busy_arrangement_cannot_push_the_words_out() {
        // Nine drops, and a record with a hook that comes back and a second
        // line: the words' two are in the eight whatever the arrangement
        // offers, on A and C, because the set is incomplete without them. The
        // hook coming back is a marker: a line gets one button.
        let words = crate::transcribe::Transcript {
            lines: vec![
                line(31_000, "hold me closer now"),
                line(37_000, "take me home"),
                line(151_000, "hold me closer now"),
                line(157_000, "take me home"),
            ],
            ..Default::default()
        };
        let mut candidates: Vec<Candidate> = (0..9)
            .map(|i| Candidate::new(i * 20_000 + 10_000, Reason::Section(Kind::Chorus)))
            .collect();
        candidates.extend(words.moments().iter().map(from_moment));

        let hot: Vec<(u32, String)> = assemble(0, None, &[], candidates)
            .into_iter()
            .filter(Cue::is_hot)
            .map(|cue| (cue.time_ms, cue.comment.unwrap_or_default()))
            .collect();
        // A, C, D and two of the rest on E and F: no break on the record, and
        // no grid to loop G and H by.
        assert_eq!(hot.len(), 5, "{hot:?}");
        for (at, what) in [(31_000, "the hook"), (37_000, "the second line")] {
            assert!(hot.iter().any(|(when, _)| *when == at), "{what} has no button: {hot:?}");
        }
        assert!(!hot.iter().any(|(when, _)| *when == 151_000), "the hook twice: {hot:?}");
        assert_eq!(hot.iter().filter(|(_, name)| name == "drop").count(), 3, "{hot:?}");
    }

    #[test]
    fn each_button_comes_back_with_what_it_is_for_in_time_order_and_on_the_letter_for_it() {
        // The second drop reads "drop" and so does the first, and the hook's
        // button reads its line: the comments alone cannot say which button
        // is the hook and which a drop the hook happens to land on.
        let words = crate::transcribe::Transcript {
            lines: vec![line(31_000, "hold me closer now"), line(150_200, "hold me closer now")],
            ..Default::default()
        };
        let mut candidates = vec![
            Candidate::new(10_000, Reason::Section(Kind::Chorus)),
            Candidate::new(90_000, Reason::Section(Kind::Down)),
            Candidate::new(150_000, Reason::Section(Kind::Chorus)),
        ];
        candidates.extend(words.moments().iter().map(from_moment));

        let (cues, reasons) = assemble_with_reasons(0, None, &[], candidates);
        let hot: Vec<(u8, u32)> =
            cues.iter().filter(|cue| cue.is_hot()).map(|cue| (cue.hot_cue, cue.time_ms)).collect();
        assert_eq!(hot.len(), reasons.len(), "{hot:?} {reasons:?}");
        let said: Vec<(u8, u32, Reason)> =
            hot.iter().zip(&reasons).map(|(&(letter, at), &why)| (letter, at, why)).collect();
        assert_eq!(
            said,
            vec![
                (4, 10_000, Reason::Section(Kind::Chorus)),
                (1, 31_000, Reason::Hook),
                (2, 90_000, Reason::Section(Kind::Down)),
                (5, 150_000, Reason::Section(Kind::Chorus)),
            ]
        );
    }

    #[test]
    fn the_hook_coming_back_on_a_drop_is_under_that_drops_button() {
        // The one way a line is under two buttons: where the hook comes back on
        // a drop, the drop is a button of its own, and reads "drop".
        let words = crate::transcribe::Transcript {
            lines: vec![line(31_000, "hold me closer now"), line(150_200, "hold me closer now")],
            ..Default::default()
        };
        let mut candidates = vec![
            Candidate::new(10_000, Reason::Section(Kind::Chorus)),
            Candidate::new(90_000, Reason::Section(Kind::Down)),
            Candidate::new(150_000, Reason::Section(Kind::Chorus)),
        ];
        candidates.extend(words.moments().iter().map(from_moment));

        let hot: Vec<(u32, String)> = assemble(0, None, &[], candidates)
            .into_iter()
            .filter(Cue::is_hot)
            .map(|cue| (cue.time_ms, cue.comment.unwrap_or_default()))
            .collect();
        assert!(hot.contains(&(31_000, "hold me closer now".into())), "{hot:?}");
        assert!(hot.contains(&(150_000, "drop".into())), "{hot:?}");
    }

    #[test]
    fn an_instrumental_puts_its_first_build_on_a_and_leaves_c_empty_with_no_stretch_to_give_it() {
        // No line for A or C, so A takes the first build (6.6). There's no
        // instrumental stretch for C — every section is "sung" as far as the
        // words can tell, there being none — and a second build is E to H's,
        // so C is empty. B is the break and D the drop, as on every record,
        // and E and F the second build and the first break by worth.
        let kinds = [
            Kind::Intro,
            Kind::Up,
            Kind::Chorus,
            Kind::Down,
            Kind::Up,
            Kind::Chorus,
            Kind::Down,
            Kind::Chorus,
            Kind::Outro,
        ];
        let candidates: Vec<Candidate> = kinds
            .iter()
            .enumerate()
            .map(|(i, &kind)| Candidate::new(i as u32 * 30_000 + 1_000, Reason::Section(kind)))
            .collect();

        let cues = assemble(0, None, &[], candidates);
        let letters: Vec<u8> = cues.iter().filter(|c| c.is_hot()).map(|c| c.hot_cue).collect();
        assert_eq!(letters, [1, 4, 2, 5, 6], "{cues:?}");
        assert_eq!(on(1, &cues), [31_000]);
        assert!(on(3, &cues).is_empty(), "{cues:?}");
    }

    #[test]
    fn a_record_with_no_line_puts_the_build_on_a_and_the_instrumental_stretch_on_c() {
        let candidates = vec![
            Candidate::new(30_000, Reason::Section(Kind::Up)),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(90_000, Reason::Instrumental),
            Candidate::new(120_000, Reason::Section(Kind::Down)),
            Candidate::new(150_000, Reason::Section(Kind::Chorus)),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        assert_eq!(on(1, &cues), [30_000], "{cues:?}");
        assert_eq!(on(3, &cues), [90_000], "{cues:?}");
        assert_eq!(on(1, &cues).len() + on(3, &cues).len(), 2);
    }

    #[test]
    fn a_record_with_one_line_keeps_it_on_a_and_gives_c_the_build() {
        let words = crate::transcribe::Transcript {
            lines: vec![line(64_000, "hold me closer now"), line(184_000, "hold me closer now")],
            ..Default::default()
        };
        let mut candidates = vec![
            Candidate::new(30_000, Reason::Section(Kind::Up)),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(100_000, Reason::Instrumental),
        ];
        candidates.extend(words.moments().iter().map(from_moment));
        let cues = assemble(0, None, &[], candidates);
        let comment = |n: u8| cues.iter().find(|c| c.hot_cue == n).and_then(|c| c.comment.clone());
        assert_eq!(on(3, &cues), [30_000], "{cues:?}");
        assert_eq!(on(1, &cues).len(), 1, "{cues:?}");
        assert_ne!(comment(1).as_deref(), Some("build"), "{cues:?}");
    }

    #[test]
    fn a_build_standing_in_on_a_gives_way_to_the_main_drop_a_bar_after_it() {
        // 500 ms a beat, so the build is one bar before the drop: one place,
        // and the drop keeps its button. A is left empty, not given the
        // stretch, which is C's.
        // A break and an outro after it, so that the build and the drop are
        // not the last two phrases, which G and H's loops would take.
        let candidates = vec![
            Candidate::new(58_000, Reason::Section(Kind::Up)),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(100_000, Reason::Instrumental),
            Candidate::new(120_000, Reason::Section(Kind::Down)),
            Candidate::new(150_000, Reason::Section(Kind::Outro)),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        assert_eq!(on(4, &cues), [60_000], "{cues:?}");
        assert!(on(1, &cues).is_empty(), "{cues:?}");
        assert_eq!(on(3, &cues), [100_000], "{cues:?}");
    }

    #[test]
    fn a_track_with_little_to_cue_leaves_the_rest_of_the_buttons_empty() {
        // Rather than filling them with something made up. An empty button
        // says "nothing here"; a made-up one says the wrong thing in a booth.
        let candidates = vec![
            Candidate::new(30_000, Reason::Section(Kind::Chorus)),
            Candidate::new(90_000, Reason::Section(Kind::Down)),
        ];
        let hot = buttons(&assemble(0, None, &[], candidates));
        assert_eq!(hot.len(), 2, "{hot:?}");
    }

    #[test]
    fn a_line_only_fills_a_button_nothing_better_wanted() {
        // A hook and a refrain take their buttons, and a line sung once is a
        // marker whatever else happens — and a button too where one is
        // spare, as here, which costs the marker nothing.
        let mut lines: Vec<crate::transcribe::Line> =
            (0..3).map(|i| line(20_000 + i * 90_000, "hold me closer now")).collect();
        lines.extend((0..3).map(|i| line(50_000 + i * 90_000, "and the night comes down")));
        lines.push(line(300_000, "something said once and never again"));
        let words = crate::transcribe::Transcript { lines, ..Default::default() };

        let mut candidates = vec![Candidate::new(0, Reason::Section(Kind::Intro))];
        candidates.extend(words.moments().iter().map(from_moment));

        let hot = buttons(&assemble(0, None, &[], candidates));
        assert!(hot.iter().any(|name| name == "hold me closer now"), "{hot:?}");
        assert!(hot.iter().any(|name| name == "and the night comes down"), "{hot:?}");
        // And it is still a marker, which costs nothing.
        let marks = marks(&assemble(0, None, &[], {
            let mut again = vec![Candidate::new(0, Reason::Section(Kind::Intro))];
            again.extend(words.moments().iter().map(from_moment));
            again
        }));
        assert!(marks.iter().any(|mark| mark.contains("said once")), "{marks:?}");
    }

    #[test]
    fn a_record_shaped_like_the_report_cues_its_hook_once_and_not_its_first_verse() {
        // The report: a verse of one-off lines in the first forty seconds, a
        // chorus from forty-five, a break, the chorus back at a hundred and
        // four, an outro. The arrangement found only an intro, the break and
        // the outro. What came back was three buttons on the first twenty
        // seconds of the verse. The hook is cued once; where it comes back
        // after the break is a marker, there being no drop there for it to be.
        let verse: Vec<u32> = vec![
            1_740, 5_520, 9_280, 12_590, 14_430, 19_220, 24_700, 27_070, 28_130, 33_610, 39_770,
        ];
        let mut lines: Vec<crate::transcribe::Line> =
            verse.iter().zip(UNALIKE).map(|(&at, text)| line(at, text)).collect();
        lines.push(line(41_510, "we go round again, we go round again"));
        for at in [45_790, 52_770, 60_090, 67_370, 104_040, 111_580, 118_630, 126_150] {
            lines.push(line(at, "oh we are moving"));
        }
        for at in [49_140, 56_460, 63_730, 108_000, 115_260, 122_310, 129_620] {
            lines.push(line(at, "take me higher now"));
        }
        let words = crate::transcribe::Transcript { lines, ..Default::default() };

        let mut candidates = vec![
            Candidate::new(40, Reason::Section(Kind::Intro)),
            Candidate::new(76_760, Reason::Section(Kind::Down)),
            Candidate::new(109_640, Reason::Section(Kind::Outro)),
        ];
        candidates.extend(words.moments().iter().map(from_moment));
        let cues = assemble(40, Some(134_000), &[], candidates);
        let hot: Vec<(u32, String)> = cues
            .iter()
            .filter(|cue| cue.is_hot())
            .map(|cue| (cue.time_ms, cue.comment.clone().unwrap_or_default()))
            .collect();

        let hook: Vec<u32> =
            hot.iter().filter(|(_, name)| name == "oh we are moving").map(|(at, _)| *at).collect();
        assert_eq!(hook, vec![45_790], "the hook once: {hot:?}");
        assert!(
            marks(&cues).iter().filter(|mark| mark.ends_with("oh we are moving")).count() >= 8,
            "every airing is still a marker: {:?}",
            marks(&cues)
        );
        assert!(hot.iter().any(|(at, _)| *at == 76_760), "the break: {hot:?}");
        let early_lines = hot.iter().filter(|(at, _)| *at < 20_000 && verse.contains(at)).count();
        assert!(early_lines <= 1, "the first twenty seconds took {early_lines} buttons: {hot:?}");
        // A, B, C — "take me higher now", sung seven times to the hook's
        // eight — and two of the rest on E and F. The arrangement analysis
        // found no drop, so D is empty here: in the window the energy finds
        // it — see `mark_the_main_ones`. No grid, so no loops on G and H.
        assert_eq!(hot.len(), 5, "{hot:?}");
        assert!(hot.contains(&(49_140, "take me higher now".to_string())), "{hot:?}");
    }

    #[test]
    fn spare_buttons_go_to_lines_spread_over_the_record_not_the_earliest_ones() {
        // Eight one-off lines offered, two slots for them, E and F: the two
        // are spread over the record rather than the first two by the clock.
        let words = crate::transcribe::Transcript {
            lines: UNALIKE
                .iter()
                .take(8)
                .enumerate()
                .map(|(i, text)| line(10_000 + i as u32 * 5_000, text))
                .collect(),
            ..Default::default()
        };
        let mut candidates = vec![Candidate::new(0, Reason::Section(Kind::Intro))];
        candidates.extend(words.moments().iter().map(from_moment));
        let cues = assemble(0, None, &[], candidates);
        let times: Vec<u32> =
            cues.iter().filter(|cue| cue.is_hot()).map(|cue| cue.time_ms).collect();
        // Two buttons after the fixed four, and eight lines for them: the
        // spread shows. No grid, so no loops on G and H.
        assert_eq!(times.len(), 2, "{times:?}");
        assert_ne!(times, vec![10_000, 15_000], "the first two by the clock");

        let mut candidates = vec![
            Candidate::new(0, Reason::Section(Kind::Intro)),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(90_000, Reason::Section(Kind::Down)),
        ];
        candidates.extend(words.moments().iter().map(from_moment));
        let cues = assemble(0, None, &[], candidates);
        let lines: Vec<u32> = cues
            .iter()
            .filter(|cue| cue.is_hot())
            .filter(|cue| cue.comment.as_deref().is_some_and(|c| UNALIKE.contains(&c)))
            .map(|cue| cue.time_ms)
            .collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_ne!(lines, vec![10_000, 15_000], "the first two by the clock");
        assert!(lines.iter().any(|&at| at >= 30_000), "the back of the verse too: {lines:?}");
    }

    /// The hot loops a set came out with: (letter, start, end).
    fn loops(cues: &[Cue]) -> Vec<(u8, u32, u32)> {
        cues.iter()
            .filter_map(|cue| match cue.kind {
                CueKind::Loop { end_ms } if cue.is_hot() => {
                    Some((cue.hot_cue, cue.time_ms, end_ms))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn h_loops_the_first_two_bars_of_the_last_phrase_and_g_the_first_two_of_the_one_before() {
        // 500 ms a beat, so two bars are four seconds. Rule 8.5.
        let candidates = vec![
            Candidate::new(30_000, Reason::Section(Kind::Up)),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(120_000, Reason::Section(Kind::Down)),
            Candidate::new(180_000, Reason::Section(Kind::Chorus)),
            Candidate::new(240_000, Reason::Section(Kind::Down)),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        assert_eq!(loops(&cues), [(7, 180_000, 184_000), (8, 240_000, 244_000)], "{cues:?}");
        let h = cues.iter().find(|cue| cue.hot_cue == 8).unwrap();
        assert_eq!(h.comment.as_deref(), Some("Break loop"));
        assert_eq!(h.loop_beats, Some((8, 1)), "a quantised loop of eight beats");
        assert_eq!(h.color, Some(Reason::Section(Kind::Down).color()));
        // The phrase a loop is on takes no second button: the last drop is
        // G's, and the last break H's, and neither is also a point.
        assert!(points(&cues).iter().all(|cue| cue.time_ms != 180_000), "{cues:?}");
        assert!(points(&cues).iter().all(|cue| cue.time_ms != 240_000), "{cues:?}");
    }

    #[test]
    fn an_outro_that_ends_the_record_moves_h_and_g_back_a_phrase() {
        // Rule 8.5.4, as asked: H loops the phrase before the outro and G the
        // one before that. The outro itself is free for E or F.
        let candidates = vec![
            Candidate::new(30_000, Reason::Section(Kind::Up)),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(120_000, Reason::Section(Kind::Down)),
            Candidate::new(180_000, Reason::Section(Kind::Chorus)),
            Candidate::new(240_000, Reason::Section(Kind::Outro)),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        assert_eq!(loops(&cues), [(7, 120_000, 124_000), (8, 180_000, 184_000)], "{cues:?}");
        // Only the last phrase: an outro before another phrase is counted.
        let candidates = vec![
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(120_000, Reason::Section(Kind::Outro)),
            Candidate::new(180_000, Reason::Section(Kind::Chorus)),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        assert_eq!(loops(&cues), [(7, 120_000, 124_000), (8, 180_000, 184_000)], "{cues:?}");
    }

    #[test]
    fn a_drop_the_energy_found_inside_the_last_phrase_is_not_a_phrase() {
        // Rule 8.5.3. The arrangement's last phrase is the break at 240 s; a
        // drop the energy found at 260 s is a place inside it, so H stays on
        // the break and G on the drop before it.
        // As `mark_the_main_ones` adds it where no section starts near it.
        let candidates = vec![
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(180_000, Reason::Section(Kind::Chorus)),
            Candidate::new(240_000, Reason::Section(Kind::Down)),
            Candidate {
                main: true,
                found_by_energy: true,
                ..Candidate::new(260_000, Reason::Section(Kind::Chorus))
            },
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        assert_eq!(loops(&cues), [(7, 180_000, 184_000), (8, 240_000, 244_000)], "{cues:?}");
    }

    #[test]
    fn a_last_phrase_shorter_than_the_loop_is_passed_over() {
        // A bar's tail split off the end isn't where a record is held.
        let candidates = vec![
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(120_000, Reason::Section(Kind::Down)),
            Candidate::new(180_000, Reason::Section(Kind::Up)),
            Candidate { bars: Some(1), ..Candidate::new(250_000, Reason::Section(Kind::Outro)) },
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        assert_eq!(loops(&cues), [(7, 120_000, 124_000), (8, 180_000, 184_000)], "{cues:?}");
    }

    #[test]
    fn a_record_with_one_phrase_has_its_loop_on_h_and_leaves_g_empty() {
        // G is the phrase before the last on every record, or nothing: it
        // isn't given to a point cue that would mean something else.
        let candidates = vec![
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::named(90_000, Reason::Line, "copper kettles whistle at dawn"),
            Candidate::named(110_000, Reason::Line, "the ferry leaves without us"),
            Candidate::named(130_000, Reason::Line, "paper lanterns over the harbour"),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        assert_eq!(loops(&cues), [(8, 60_000, 64_000)], "{cues:?}");
        assert!(cues.iter().all(|cue| cue.hot_cue != 7), "{cues:?}");
        // D is the drop as well as H's loop: one jumps and the other holds.
        assert_eq!(on(4, &cues), [60_000], "{cues:?}");
    }

    #[test]
    fn one_of_e_and_f_within_two_bars_of_a_loop_gives_way_to_it() {
        // The stretch a bar before the last build would be E, A and C having lines.
        // It is one place with H's loop, and the loop is fixed by where the
        // record ends.
        let candidates = vec![
            Candidate::named(30_000, Reason::Hook, "hold me closer now").of_line(0),
            Candidate::named(90_000, Reason::SecondLine, "take me home").of_line(1),
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(120_000, Reason::Section(Kind::Down)),
            Candidate::new(150_000, Reason::Section(Kind::Chorus)),
            Candidate::new(208_000, Reason::Instrumental),
            Candidate::new(210_000, Reason::Section(Kind::Up)),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        assert_eq!(loops(&cues), [(7, 150_000, 154_000), (8, 210_000, 214_000)], "{cues:?}");
        assert!(points(&cues).iter().all(|cue| cue.time_ms != 208_000), "{cues:?}");
        assert!(cues.iter().any(|cue| !cue.is_hot() && cue.time_ms == 208_000), "{cues:?}");
    }

    #[test]
    fn a_stand_in_on_a_gives_way_to_a_loop_a_bar_after_it() {
        // No lines, so the stretch stands in on A (6.6); a bar before the
        // last build, it is one place with H's loop, and gives way as it would to
        // one of the four proper (9.2.2). A is left empty.
        let candidates = vec![
            Candidate::new(60_000, Reason::Section(Kind::Chorus)),
            Candidate::new(150_000, Reason::Section(Kind::Chorus)),
            Candidate::new(208_000, Reason::Instrumental),
            Candidate::new(210_000, Reason::Section(Kind::Up)),
        ];
        let cues = assemble(0, None, &beats(600), candidates);
        assert!(on(1, &cues).is_empty(), "{cues:?}");
        assert_eq!(loops(&cues).last(), Some(&(8, 210_000, 214_000)), "{cues:?}");
    }

    #[test]
    fn a_hook_is_worth_more_than_a_build() {
        assert!(Reason::Hook.priority(false) > Reason::Section(Kind::Chorus).priority(false));
        assert!(Reason::Refrain.priority(false) > Reason::Section(Kind::Up).priority(false));
        assert!(Reason::Hook.color() != Reason::Section(Kind::Chorus).color());
        // The hook coming back: worth more than a line sung once, less than a
        // second line the room sings, and the same colour as the hook.
        assert!(Reason::Comeback.priority(false) > Reason::Line.priority(false));
        assert!(Reason::Comeback.priority(false) < Reason::Refrain.priority(false));
        assert_eq!(Reason::Comeback.color(), Reason::Hook.color());
    }

    #[test]
    fn a_track_with_no_beats_gets_no_cues() {
        let cues = suggest(
            &features::extract(&with_voice(4.0, 1.0, 3.0)),
            &[],
            None,
            &[],
            &Structure::default(),
            0,
            Arranged::UNKNOWN,
        );
        assert!(cues.is_empty());
    }
}
