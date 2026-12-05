//! Reading the words off a record, and finding what the track keeps
//! coming back to.
//!
//! A DJ's most useful cue is rarely the loudest moment. It is the line the
//! crowd sings — the one that comes round three times and that everyone knows
//! is about to land. Energy analysis cannot see that: a hook and the verse
//! before it are the same loudness, the same instruments and the same key. The
//! words are the only thing that tells them apart.
//!
//! So the record is transcribed where its vocal stem says the singing is — see
//! [`cut`] for why that and not the stem — and the transcript is read for
//! repetition. Two passes, neither of them clever: group the lines that say the
//! same thing, then take the group with the most separate airings. That is the
//! hook, and where it first lands is where the cue goes.
//!
//! The transcription itself is somebody else's program — see [`whisper`]. What
//! is here is everything after it, which is the part that has opinions.

pub mod align;
pub mod cut;
pub mod reference;
pub mod whisper;

/// One stretch of speech, as the recogniser heard it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub start_ms: u32,
    pub end_ms: u32,
    pub text: String,
}

/// One word a recogniser heard, and when it began and ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    pub start_ms: u32,
    pub end_ms: u32,
    pub text: String,
}

/// What was sung, and when.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transcript {
    pub lines: Vec<Line>,
    /// Every word the recogniser heard, in order, each with a time of its own,
    /// where it gave them and they can be trusted; empty otherwise.
    ///
    /// A line's time is where its segment starts, and a segment can be half a
    /// minute of a verse: timing somebody's written lines by it spread each
    /// segment's words evenly across it, which on a rap verse with pauses in
    /// it is seconds out. whisper.cpp times every token, and on its own
    /// sample the token times are where the words start — 0.32 s for a word
    /// the audio has starting at 0.33, 3.30 for one at 3.29, 8.19 for one at
    /// 8.19. They are only kept where the recogniser was handed the record
    /// cut to its sung stretches, because behind six seconds of silence the
    /// same tokens came back seconds early: see [`whisper::transcribe_mix`].
    pub words: Vec<Word>,
    /// How sure the recogniser was of what it wrote, from 0 to 1, or `None`
    /// from one that did not say.
    ///
    /// Worth keeping because a transcript is not either right or wrong. On a
    /// vocal stem a recogniser writes plausible words it did not hear —
    /// measured here, "hold me closer now" came back as "Though we'll meet
    /// closer now", which reads like a lyric and cues like one. What marks it
    /// out is that the word it invented scored 0.34 where the rest of the line
    /// scored over 0.95.
    ///
    /// Not a threshold anything is dropped on. The separation between a bad
    /// transcript and a good one is real but not sharp — 0.62 against 0.80 on
    /// the samples here — so this is recorded and shown rather than acted on,
    /// and it is one of the things that decides whether a lyrics server is
    /// worth preferring to what was heard.
    pub confidence: Option<f32>,
    /// The language it decided it was listening to, as a code like `en`.
    pub language: Option<String>,
    /// Whether a person wrote these lines down — a lyric file, looked up or
    /// found beside the track, or typed in — rather than a recogniser hearing
    /// them.
    ///
    /// It decides how repeats are found: see [`Self::refrains`]. A person's
    /// line is worded the same each time it comes round and broken where the
    /// song breaks, which is neither of a recogniser's segments.
    pub written: bool,
    /// The track's title, where it is known: a line that comes round with the
    /// title sung in it is the hook, however often another line comes round.
    /// See [`Self::hook`].
    pub title: String,
}

/// A line the track returns to, and every time it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refrain {
    /// The wording it was heard with most often.
    pub text: String,
    /// Where it comes round, in milliseconds, in time order.
    ///
    /// Places, not hearings. A line sung six times over in one breath lands
    /// in one place, and six cues two seconds apart is six cues nobody can
    /// use.
    pub at: Vec<u32>,
    /// How many times it is sung in all. See [`Self::times`].
    pub heard: usize,
}

impl Refrain {
    /// How many times it is sung.
    ///
    /// Counts the repeats inside one of the recogniser's segments as well as
    /// the ones spread through the record: "get down, get down, get down" is
    /// three, and it is what makes a line a hook rather than a line.
    ///
    /// Not every emission, though. A recogniser stuck in a loop writes the
    /// same segment out forty times in a minute, and those are one — see
    /// [`APART_MS`]. The difference is whether the repetition is inside a
    /// segment, which is the recogniser telling you what it heard, or across
    /// segments, which is the recogniser losing its place.
    pub fn times(&self) -> usize {
        self.heard
    }

    /// How many separate places it lands, which is how many cues it is worth.
    pub fn places(&self) -> usize {
        self.at.len()
    }
}

/// Something worth cueing that the words found.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MomentKind {
    /// The first sung word in the track.
    VocalIn,
    /// Where the line the track repeats most first lands.
    Hook,
    /// Where the line it repeats second most first lands: the second line the
    /// room sings, which is button C.
    SecondLine,
    /// Where one of the other lines it keeps coming back to first lands.
    Refrain,
    /// A line coming back round, after the airing that named it.
    ///
    /// Never worth a hot cue — eight buttons spent on one line is the
    /// complaint this whole arrangement exists to answer — and always worth a
    /// memory cue, which costs nothing and is what turns a list of markers
    /// into a map of the record.
    Return,
    /// The hook coming back from its longest absence, a verse's worth at
    /// least — see [`COMEBACK_MS`] — which is the drop back in after the
    /// break.
    ///
    /// Told apart from the other returns so that the cue set can find it, and
    /// marked like them: a line gets one button, so that the eight cover eight
    /// things rather than the hook twice. Where it lands on a drop the drop
    /// is the button, and that is the one place the hook's line is under two.
    /// One per record.
    Comeback,
    /// A line that is sung once and never comes back.
    ///
    /// Worth less than any of the above and worth more than an empty button.
    /// A track where nothing repeats — a rap, a live take, a record with one
    /// verse and no chorus — has no hook and no refrains, and used to come
    /// back from the words with one marker for the voice arriving and nothing
    /// else. Its lines are what it has.
    Line,
}

/// One of those, placed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moment {
    pub time_ms: u32,
    pub kind: MomentKind,
    /// The words, for a cue that can be read rather than guessed at.
    pub text: String,
}

/// How alike two lines have to be to count as the same line, on the Dice
/// measure below: 1.0 is word for word.
///
/// Well short of 1.0 on purpose. A recogniser hearing the same sung phrase four
/// times writes it four slightly different ways — a swallowed "the", a
/// homophone, a comma — and matching exactly would count a hook sung eight
/// times as eight different lines, which is the one failure that makes the
/// whole exercise pointless.
const SAME: f32 = 0.75;

/// The fewest words a run of words inside written lines has to have to count
/// as a repeat, when nothing longer repeats.
///
/// Three. On *Bohemian Rhapsody*'s lyric file, the one of nineteen measured
/// here in which no whole line comes round, the two-word runs that repeat are
/// grammar — "way the", "to me", "the wind" — where the three-word ones are
/// "nothing really matters" and "let me go". See [`by_runs_of_words`].
const FEWEST_IN_A_RUN: usize = 3;

/// The fewest words a line can have and still be a hook.
///
/// One word is an ad-lib. "Oh", "yeah" and "hey" are the most repeated tokens
/// in most vocal stems and mark nothing at all.
const MIN_WORDS: usize = 2;

/// The shortest segment worth looking inside for repeats of its own phrases.
///
/// Two phrases of the fewest words a phrase can have. Below that there is
/// nothing a split could find, so there is no point looking.
const LONG_LINE_WORDS: usize = MIN_WORDS * 2;

/// How far apart two airings of a line have to be to count as two.
///
/// Within a chorus a line lands twice in a few seconds, and a recogniser that
/// loses its place repeats itself far faster than that. Neither is a second
/// cue: a cue four seconds after the last one is a cue nobody can use.
const APART_MS: u32 = 4_000;

/// How many times a line has to come round before it is the hook rather than
/// just a line.
const MIN_TIMES: usize = 2;

/// How long the hook has to have been away for its return to be a comeback
/// rather than another time round.
///
/// Twenty seconds: longer than a chorus takes to sing its line again — four to
/// eight seconds, in every chorus measured here — and about the length of a
/// verse, so a hook that has been gone this long is coming back from somewhere
/// else in the record. Measured on a report where the hook's return after a
/// thirty-six second break had no button while three lines of the first verse
/// did.
const COMEBACK_MS: u32 = 20_000;

/// How many of the track's repeated lines get a cue of their own.
///
/// One each, and not many. A player has eight hot cues and a record's
/// arrangement wants most of them: the hook, a second line and a tag is already
/// generous, and everything past that is a slot taken from a drop.
const LINES: usize = 3;

/// The longest comment worth putting on a cue.
///
/// Was forty, on the assumption that a player had room for a few words. A
/// CDJ-3000X shows considerably more than that, so the cap is no longer about
/// the screen: it is there to stop a recogniser that has run a whole verse
/// together from putting a paragraph on a marker.
const COMMENT_CHARS: usize = 120;

/// How many of its one-off lines a track offers the buttons.
///
/// Eight, which is a player's whole set: on a record with no chorus there is
/// nothing else to fill them with, and what the cue assembly does not use is
/// a marker in the list rather than a wasted button.
const SPARE_LINES: usize = 8;

impl Transcript {
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|line| words(&line.text).is_empty())
    }

    /// The lines the track comes back to, most repeated first.
    ///
    /// Ties go to the longer line and then to the earlier one: between two
    /// lines sung three times each, the longer is the one somebody wrote a
    /// chorus around and the shorter is a tag on the end of it.
    ///
    /// Written lines are read three ways, each only where the one before found
    /// nothing that comes round: whole lines, then the pieces between their
    /// punctuation, then runs of words. See [`Self::written_refrains`]. Heard
    /// lines are read as a recogniser writes them; see [`Self::heard_refrains`].
    pub fn refrains(&self) -> Vec<Refrain> {
        let mut refrains = match self.written {
            true => self.written_refrains(),
            false => self.heard_refrains(),
        };
        refrains.sort_by(|a, b| {
            b.times()
                .cmp(&a.times())
                .then(words(&b.text).len().cmp(&words(&a.text).len()))
                .then(a.at.first().cmp(&b.at.first()))
        });
        refrains
    }

    /// A recogniser's segments, read for repeats.
    ///
    /// Matched loosely, because a recogniser writes the same sung line four
    /// ways — see [`SAME`] — and split where a segment holds a phrase and its
    /// repeats, because a recogniser runs them together; see [`phrases`].
    fn heard_refrains(&self) -> Vec<Refrain> {
        let mut groups: Vec<Group> = Vec::new();
        let untimed = shares_its_time(&self.lines);
        for (line, untimed) in self.lines.iter().zip(untimed) {
            for (nth, phrase) in phrases(&line.text).into_iter().enumerate() {
                let said = words(&phrase);
                if said.len() < MIN_WORDS {
                    continue;
                }
                // Only the first phrase of a segment is where the segment is.
                // The ones after it are inside it: counted as hearings and
                // never placed, because the recogniser timed the segment and
                // not the phrases in it, and a cue on a guess at where a
                // phrase began is worse than no cue there at all.
                let placed = nth == 0 && !untimed;
                match groups.iter_mut().find(|group| group.matches(&said)) {
                    Some(group) => group.add(line.start_ms, said, &phrase, placed),
                    None => groups.push(Group::new(line.start_ms, said, &phrase, placed)),
                }
            }
        }

        groups.into_iter().map(Group::into_refrain).collect()
    }

    /// A lyric file's lines, read for repeats.
    ///
    /// Whole lines first, word for word. A person writes a chorus line the
    /// same way each time it comes round, so a line that differs by a word is
    /// a different line: matched loosely, as heard lines are, *Praise You*'s
    /// "I have to praise you" and "I have to praise you like I should" came
    /// back as one line sung twenty-six times, and *Like a Prayer*'s "just like
    /// a prayer, your voice can take me there" took in "your voice can take me
    /// there, just like a prayer". Whole lines repeat in eighteen of the
    /// nineteen lyric files measured on LRCLIB.
    ///
    /// Where no line comes round whole, the pieces between the punctuation of
    /// each line, which is where the person who wrote it heard the breaks; and
    /// where none of those does either, the longest runs of words that do —
    /// see [`by_runs_of_words`]. A piece or a run lands where its line starts:
    /// a lyric file times lines, not words, and a cue at the start of the line
    /// a phrase is in plays into it. The lines with none of them in are the
    /// lines sung once, whole.
    fn written_refrains(&self) -> Vec<Refrain> {
        let whole = by_pieces(&self.lines, |text| vec![text]);
        if whole.iter().any(|(group, _)| group.sung >= MIN_TIMES) {
            return whole.into_iter().map(|(group, _)| group.into_refrain()).collect();
        }
        let between_punctuation = by_pieces(&self.lines, |text| text.split(PUNCTUATION).collect());
        let repeated = [between_punctuation, by_runs_of_words(&self.lines)]
            .into_iter()
            .map(|found| {
                found.into_iter().filter(|(group, _)| group.sung >= MIN_TIMES).collect::<Vec<_>>()
            })
            .find(|repeated| !repeated.is_empty());
        let Some(repeated) = repeated else {
            return whole.into_iter().map(|(group, _)| group.into_refrain()).collect();
        };
        let inside: Vec<usize> = repeated.iter().flat_map(|(_, lines)| lines.clone()).collect();
        let once =
            whole.into_iter().filter(|(_, lines)| !lines.iter().any(|line| inside.contains(line)));
        repeated.into_iter().chain(once).map(|(group, _)| group.into_refrain()).collect()
    }

    /// The lines the track actually comes back to, most repeated first.
    ///
    /// [`Self::refrains`] groups every line, including the ones said once.
    /// This is the frequency analysis proper: what is left once a line has to
    /// come round to count, which is what tells one record from another when
    /// you are trying to remember which one it was.
    pub fn repeated(&self) -> Vec<Refrain> {
        self.refrains().into_iter().filter(|refrain| refrain.times() >= MIN_TIMES).collect()
    }

    /// The line the track repeats most, if any line is repeated at all and
    /// lands somewhere to be cued — see [`shares_its_time`] — or, where one of
    /// those lines sings the title, that one.
    pub fn hook(&self) -> Option<Refrain> {
        self.hook_first().into_iter().next()
    }

    /// The lines a hook can be: the ones that come round and land somewhere to
    /// be cued, most repeated first, and then the first of them that sings
    /// the title — see [`sings_the_title`] — moved ahead of them all.
    ///
    /// The title because it is somebody's word on which line the record is:
    /// a record is named after its hook far more often than after anything
    /// else in it, and where a verse line or a tag happens to come round
    /// more, counting airings picks the wrong one. The rest keep their order,
    /// so that the line repeated most is then the second line.
    fn hook_first(&self) -> Vec<Refrain> {
        let mut repeated: Vec<Refrain> =
            self.repeated().into_iter().filter(|refrain| !refrain.at.is_empty()).collect();
        if let Some(at) =
            repeated.iter().position(|refrain| sings_the_title(&self.title, &refrain.text))
        {
            let titled = repeated.remove(at);
            repeated.insert(0, titled);
        }
        repeated
    }

    /// Where the singing starts.
    pub fn vocal_in(&self) -> Option<u32> {
        self.lines.iter().find(|line| !words(&line.text).is_empty()).map(|line| line.start_ms)
    }

    /// Everything in the words that is worth a cue, in time order.
    ///
    /// One *hot* cue per line, not one per airing. A hook sung six times used
    /// to be six hot cues saying the same thing, which is a player that can
    /// jump to one moment of a record — and the drops and the breakdowns, the
    /// things a DJ reaches for between the words, had nowhere left to go. So
    /// each of the track's repeated lines is worth a button once, where it
    /// first lands, and the returns come back as [`MomentKind::Return`], which
    /// takes a memory cue and never a button.
    ///
    /// Nor are they quietly borrowed as names for whatever section they land
    /// on. That was tried, and it puts the same words on three differently
    /// coloured cues, which is the complaint again in another form: a drop
    /// should say "drop", because that is what a DJ is reaching for when they
    /// are not reaching for the words.
    ///
    /// The hook wins any argument with the entry: on a track that opens on its
    /// chorus they are the same moment, and calling it "the voice comes in"
    /// when it is the hook throws away the more useful of the two names.
    pub fn moments(&self) -> Vec<Moment> {
        let mut moments = Vec::new();

        // Most repeated first, so the top line is the hook and the next ones
        // are the lesser ones — which is the order they should lose their
        // slots in when the arrangement wants them — but the line that sings
        // the title first of all: see `hook_first`. A line heard only where
        // its time is the line before's has nowhere to be cued, and is not
        // the hook for the cues' purposes. See `shares_its_time`.
        let repeated = self.hook_first();
        let once: Vec<Refrain> =
            self.refrains().into_iter().filter(|line| line.times() < MIN_TIMES).collect();
        for (rank, line) in repeated.iter().take(LINES).enumerate() {
            let text = comment(&line.text);
            let kind = match rank {
                0 => MomentKind::Hook,
                1 => MomentKind::SecondLine,
                _ => MomentKind::Refrain,
            };
            let Some((&first, again)) = line.at.split_first() else { continue };
            moments.push(Moment { time_ms: first, kind, text: text.clone() });
            // Every time it comes round after that. The words are on the first
            // one, so these carry the same text for the cue set to recognise
            // them by, and they are returns — markers, never buttons. The one
            // where the hook comes back from its longest absence, a verse's
            // worth at least, is marked as the comeback: one, not one per
            // chorus, because every chorus start is a moment.
            let comeback = (rank == 0)
                .then(|| {
                    again
                        .iter()
                        .scan(first, |last, &at| {
                            let gap = at.saturating_sub(*last);
                            *last = at;
                            Some((gap, at))
                        })
                        .filter(|(gap, _)| *gap >= COMEBACK_MS)
                        // The longest absence, and the earlier one of two the
                        // same length.
                        .max_by_key(|(gap, at)| (*gap, std::cmp::Reverse(*at)))
                        .map(|(_, at)| at)
                })
                .flatten();
            for &at in again {
                let kind = match comeback == Some(at) {
                    true => MomentKind::Comeback,
                    false => MomentKind::Return,
                };
                moments.push(Moment { time_ms: at, kind, text: text.clone() });
            }
        }
        // The lines the track comes back to beyond the few that get a button
        // of their own are still lines: a marker where they first land, and
        // spare-button material like anything sung once. Before this they
        // fell between the two lists and were nowhere.
        for line in repeated.iter().skip(LINES) {
            if let Some(&at) = line.at.first() {
                moments.push(Moment {
                    time_ms: at,
                    kind: MomentKind::Line,
                    text: comment(&line.text),
                });
            }
        }

        // Then the lines that never come back. They are offered rather than
        // used: the cue assembly fills its spare buttons from these and leaves
        // the rest as markers, so a track with a chorus is unaffected and one
        // without stops coming back from the words empty-handed.
        //
        // Spread through the record's time rather than taken from the front
        // or spread along the list, because four cues in the first ninety
        // seconds map a verse and not a track — and a record whose one-off
        // lines are all in its first verse, spread along the list, is still
        // all first verse.
        let timed: Vec<(u32, Refrain)> = once
            .into_iter()
            .filter_map(|line| {
                let at = *line.at.first()?;
                Some((at, line))
            })
            .collect();
        for (at, line) in spread_in_time(timed, SPARE_LINES) {
            moments.push(Moment { time_ms: at, kind: MomentKind::Line, text: comment(&line.text) });
        }

        if let Some(at) = self.vocal_in() {
            let claimed = moments.iter().any(|m| m.time_ms.abs_diff(at) < APART_MS);
            if !claimed {
                moments.push(Moment {
                    time_ms: at,
                    kind: MomentKind::VocalIn,
                    text: String::new(),
                });
            }
        }

        moments.sort_by_key(|moment| moment.time_ms);
        moments
    }
}

/// A line under construction: every wording it has been heard with, every time
/// it was heard, and which of those count as separate airings.
struct Group {
    /// The words of each hearing, with the text it was written down as.
    heard: Vec<(Vec<String>, String)>,
    /// When it was last heard at all, which is what decides whether the next
    /// hearing is a new airing or the same one still going.
    last_seen: u32,
    at: Vec<u32>,
    /// How many times the line is sung, as [`Refrain::times`] means it.
    sung: usize,
}

impl Group {
    /// A group's first hearing: an airing where it was `placed`, and only a
    /// hearing where it was not.
    fn new(at: u32, said: Vec<String>, text: &str, placed: bool) -> Self {
        let at_first = match placed {
            true => vec![at],
            false => Vec::new(),
        };
        Self { heard: vec![(said, tidy(text))], last_seen: at, at: at_first, sung: 1 }
    }

    /// Whether a line belongs here. Compared against every wording already in
    /// the group rather than one representative, so that a group joined by a
    /// half-heard line still recognises the full one.
    fn matches(&self, said: &[String]) -> bool {
        self.heard.iter().any(|(known, _)| similarity(known, said) >= SAME)
    }

    fn add(&mut self, at: u32, said: Vec<String>, text: &str, placed: bool) {
        self.heard.push((said, tidy(text)));
        if !placed {
            // A phrase inside a segment the recogniser already timed and
            // punctuated. That is another time the line is sung — it is what
            // "get down, get down, get down" means — and not another place it
            // lands.
            self.sung += 1;
            return;
        }
        // Measured from the last time the line was heard at all, not from the
        // last airing that was counted. A chorus that sings its line twice over
        // is one airing; so is a recogniser that has lost its place and is
        // emitting the same line every second, which would otherwise read as an
        // airing every four seconds for as long as it kept going.
        // The first place it lands is an airing however soon after a hearing
        // that was not placed.
        if self.at.is_empty() || at.saturating_sub(self.last_seen) >= APART_MS {
            self.at.push(at);
            self.sung += 1;
        }
        self.last_seen = at;
    }

    fn into_refrain(self) -> Refrain {
        Refrain { text: wording(&self.heard), at: self.at, heard: self.sung }
    }
}

/// Which of a group's wordings to show: the one heard most, and the longest of
/// those when there is no clear winner.
///
/// Heard most rather than first, because the first time a line goes past is
/// often the time it is buried under the arrangement and half-heard. Shown as
/// it was written down rather than as it was reduced to words, so that a cue
/// reads like a lyric instead of like a search query.
fn wording(heard: &[(Vec<String>, String)]) -> String {
    let mut best: Option<(usize, &(Vec<String>, String))> = None;
    for candidate in heard {
        let times = heard.iter().filter(|(other, _)| *other == candidate.0).count();
        let better = match best {
            None => true,
            Some((most, current)) => {
                times > most || (times == most && candidate.0.len() > current.0.len())
            }
        };
        if better {
            best = Some((times, candidate));
        }
    }
    best.map(|(_, (_, text))| text.clone()).unwrap_or_default()
}

/// A line of transcript with the recogniser's leading space and stray
/// punctuation taken off, ready to be read on a player.
fn tidy(text: &str) -> String {
    text.trim().trim_matches(|c: char| c == '"' || c == '\'').trim().to_string()
}

/// Whether a track's name says there is nothing sung on it.
///
/// "(Instrumental)" in a file name or a title is somebody telling you the
/// answer, and finding it out for yourself costs a stem separation and a pass
/// through a recogniser — minutes a track, for a transcript of nothing.
///
/// Narrow on purpose. "Dub", "beats" and "mix" mean an instrumental in some
/// rooms and a vocal record in others, and a rule that skipped the words on a
/// dub plate with a vocal on it would be worse than no rule: the cost of being
/// wrong here is a record that silently never gets cued from its words.
/// "Instrumental" means one thing everywhere.
pub fn named_as_instrumental(name: &str) -> bool {
    let said = words(name);
    said.iter().any(|word| word == "instrumental" || word == "inst")
}

/// Whether a line sings a track's title: the title, without its mix, its
/// version or who it features — see [`sung_title`] — is the line, as loosely
/// as two hearings of a line are matched, or is inside it, as "Praise You" is
/// inside "I have to praise you like I should".
pub fn sings_the_title(title: &str, line: &str) -> bool {
    let title = sung_title(title);
    !words(&title).is_empty() && (same_line(&title, line) || inside(&title, line))
}

/// The part of a title that is sung: what is in brackets taken out — "(Radio
/// Edit)", "[feat. Sam Smith]", the "(I Can't Get No)" of a title that opens
/// on one — and anything after a spaced dash or a featured artist taken off:
/// "Sirens - Original Mix", "Latch feat. Sam Smith".
fn sung_title(title: &str) -> String {
    let mut bare = String::with_capacity(title.len());
    let mut depth = 0usize;
    for c in title.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => bare.push(c),
            _ => {}
        }
    }
    // ASCII lower-casing keeps every byte where it was, so a position found
    // in the one is a position in the other.
    let lower = bare.to_ascii_lowercase();
    let cut = [" - ", " feat. ", " feat ", " ft. ", " ft ", " featuring "]
        .iter()
        .filter_map(|mark| lower.find(mark))
        .min()
        .unwrap_or(bare.len());
    bare[..cut].trim().to_string()
}

/// Whether one written-out line is inside another: every word of it, in order
/// and together, somewhere in a longer line. "praise you" is inside "I have to
/// praise you like I should"; "me" is not inside "home", because it is words
/// that are compared and not letters.
pub fn inside(shorter: &str, longer: &str) -> bool {
    let (inner, outer) = (words(shorter), words(longer));
    !inner.is_empty()
        && inner.len() < outer.len()
        && outer.windows(inner.len()).any(|run| run == inner.as_slice())
}

/// Whether two written-out lines are the same sung line.
///
/// The question a cue set asks about its own labels: a hook heard four times is
/// four moments, and they have to be recognised as one line so that the second
/// and third can say "V1" rather than repeating the words.
pub fn same_line(a: &str, b: &str) -> bool {
    similarity(&words(a), &words(b)) >= SAME
}

/// How alike two lines are, from 0 to 1: Dice's measure over their words,
/// counting repeats.
///
/// Word overlap rather than character distance, because what changes between
/// two hearings of a sung line is whole words — an article dropped, a name
/// misheard — and a measure that reads "don't stop" and "dont stop" as
/// different has missed the point. Counting repeats matters for the same
/// reason: "no no no no" and "no" are not the same line.
fn similarity(a: &[String], b: &[String]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut spare: Vec<&String> = b.iter().collect();
    let mut shared = 0usize;
    for word in a {
        if let Some(found) = spare.iter().position(|other| *other == word) {
            spare.swap_remove(found);
            shared += 1;
        }
    }
    2.0 * shared as f32 / (a.len() + b.len()) as f32
}

/// The words in a line, lower-cased and stripped of everything that is not one.
///
/// Apostrophes are kept inside a word so that "don't" stays one word, and
/// dropped at the edges so that a quoted line matches an unquoted one.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .map(|word| word.trim_matches('\'').to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

/// At most `how_many` of a list of timed things, spread over the time they
/// span, in time order.
///
/// The one nearest each of `how_many` evenly spaced moments between the first
/// and the last, each taken once. Over time rather than along the list: a list
/// of one-off lines spread by position is spread over the lines, and a record
/// whose one-off lines are all in its first verse hands back a first verse that
/// way. Spread over the time they cover, the same list hands back the verse
/// thinned out and whatever lies beyond it.
pub(crate) fn spread_in_time<T>(mut items: Vec<(u32, T)>, how_many: usize) -> Vec<(u32, T)> {
    if how_many == 0 {
        return Vec::new();
    }
    items.sort_by_key(|(at, _)| *at);
    if items.len() <= how_many {
        return items;
    }
    let first = items.first().map_or(0.0, |(at, _)| *at as f64);
    let last = items.last().map_or(0.0, |(at, _)| *at as f64);
    let mut taken = vec![false; items.len()];
    for n in 0..how_many {
        let target = first + (last - first) * (n as f64 + 0.5) / how_many as f64;
        let nearest = items
            .iter()
            .enumerate()
            .filter(|(i, _)| !taken[*i])
            .min_by(|(_, a), (_, b)| {
                (a.0 as f64 - target).abs().total_cmp(&(b.0 as f64 - target).abs())
            })
            .map(|(i, _)| i);
        if let Some(i) = nearest {
            taken[i] = true;
        }
    }
    items.into_iter().zip(taken).filter(|(_, kept)| *kept).map(|(item, _)| item).collect()
}

/// Which lines carry the time of the line before them rather than a time of
/// their own: true for every line after the first of a run stamped alike.
///
/// Such a line was not timed. Reported on a lyric with seventeen lines at
/// 00:03.52 across the first half-minute of the record, the hook among them:
/// its first airing was taken to be at 3.5 seconds, the button went there,
/// and the line was sung well after it. A line whose time is the line
/// before's is still a line that was sung, so it counts towards how often
/// a line comes round; it is never a place a line lands. The first of the
/// run keeps the time, which was written for it.
pub fn shares_its_time(lines: &[Line]) -> Vec<bool> {
    let mut untimed = vec![false; lines.len()];
    for i in 1..lines.len() {
        untimed[i] = lines[i].start_ms == lines[i - 1].start_ms;
    }
    untimed
}

/// Where a person writing a lyric down breaks a line. Brackets as well as
/// stops: an ad-lib is written in them, "Mama, ooh (any way the wind blows)".
const PUNCTUATION: [char; 10] = [',', '.', ';', ':', '!', '?', '\u{2014}', '(', ')', '"'];

/// Written lines grouped word for word, each cut into pieces by `cut`: the
/// groups, each with the lines it is in, in the order the lines come.
///
/// Every piece lands where its line starts. Pieces shorter than a line can be
/// are left out.
fn by_pieces<'a>(
    lines: &'a [Line],
    cut: impl Fn(&'a str) -> Vec<&'a str>,
) -> Vec<(Group, Vec<usize>)> {
    let mut groups: Vec<(Group, Vec<usize>)> = Vec::new();
    let untimed = shares_its_time(lines);
    for (i, line) in lines.iter().enumerate() {
        for piece in cut(&line.text) {
            let said = words(piece);
            if said.len() < MIN_WORDS {
                continue;
            }
            let placed = !untimed[i];
            match groups.iter_mut().find(|(group, _)| group.heard[0].0 == said) {
                Some((group, found)) => {
                    group.add(line.start_ms, said, piece, placed);
                    found.push(i);
                }
                None => groups.push((Group::new(line.start_ms, said, piece, placed), vec![i])),
            }
        }
    }
    groups
}

/// The runs of words that come round in written lines that otherwise do not
/// repeat: the groups, each with the lines it is in.
///
/// Longest first, each run of words taken once, so that "any way the wind
/// blows" is found as itself and not again as "way the wind" inside it; and
/// no shorter than [`FEWEST_IN_A_RUN`]. Only the runs that come round are
/// handed back.
fn by_runs_of_words(lines: &[Line]) -> Vec<(Group, Vec<usize>)> {
    /// Where a run of words is: which line, and how many words into it.
    type Place = (usize, usize);

    let spans: Vec<Vec<(String, std::ops::Range<usize>)>> =
        lines.iter().map(|line| word_spans(&line.text)).collect();
    let mut used: Vec<Vec<bool>> = spans.iter().map(|words| vec![false; words.len()]).collect();
    let untimed = shares_its_time(lines);
    let longest = spans.iter().map(Vec::len).max().unwrap_or(0);
    let mut found = Vec::new();
    for n in (FEWEST_IN_A_RUN..=longest).rev() {
        // Every run of n words not already inside a longer repeat, and where
        // it is, in the order first seen.
        let mut runs: Vec<(Vec<&str>, Vec<Place>)> = Vec::new();
        let mut index: std::collections::HashMap<Vec<&str>, usize> =
            std::collections::HashMap::new();
        for (l, said) in spans.iter().enumerate() {
            for at in 0..(said.len() + 1).saturating_sub(n) {
                if used[l][at..at + n].iter().any(|taken| *taken) {
                    continue;
                }
                let key: Vec<&str> =
                    said[at..at + n].iter().map(|(word, _)| word.as_str()).collect();
                match index.get(&key) {
                    Some(&i) => runs[i].1.push((l, at)),
                    None => {
                        index.insert(key.clone(), runs.len());
                        runs.push((key, vec![(l, at)]));
                    }
                }
            }
        }
        for (key, places) in runs {
            // Taken by a run found before it at this length, overlapping it.
            let places: Vec<Place> = places
                .into_iter()
                .filter(|&(l, at)| !used[l][at..at + n].iter().any(|taken| *taken))
                .collect();
            let lines_in: Vec<usize> = places.iter().map(|&(l, _)| l).collect();
            let mut group: Option<Group> = None;
            for &(l, at) in &places {
                let text = &lines[l].text[spans[l][at].1.start..spans[l][at + n - 1].1.end];
                let said: Vec<String> = key.iter().map(|word| word.to_string()).collect();
                let placed = !untimed[l];
                match group.as_mut() {
                    Some(group) => group.add(lines[l].start_ms, said, text, placed),
                    None => group = Some(Group::new(lines[l].start_ms, said, text, placed)),
                }
            }
            let Some(group) = group.filter(|group| group.sung >= MIN_TIMES) else { continue };
            for &(l, at) in &places {
                used[l][at..at + n].iter_mut().for_each(|taken| *taken = true);
            }
            found.push((group, lines_in));
        }
    }
    found
}

/// A segment's phrases, where splitting it finds the same phrase twice.
///
/// A recogniser hands back a segment, not a lyric line, and a segment often
/// holds a phrase and its repeats: "get down, get down, get down, I'm getting
/// down, get down, get down, get down, I'm getting down" arrives whole, and
/// read whole it is one long line that matches nothing else on the record —
/// no hook, no refrain, and a marker saying a paragraph.
///
/// Split on the punctuation the recogniser put between the phrases, which is
/// how it writes a repeated phrase down. Only kept when two of the pieces are
/// the same line, so that an ordinary sentence stays whole: "wait, I remember
/// you" split on its comma is two fragments that mean nothing apart, and
/// nothing in it repeats, so it is returned as it came.
///
/// What it does not find is a repeat the recogniser did not punctuate. That
/// wants reading the words for a phrase that tiles the line, and it would have
/// to hand back the words rather than the writing — which is the wording a
/// marker carries.
fn phrases(text: &str) -> Vec<String> {
    if words(text).len() < LONG_LINE_WORDS {
        return vec![text.to_string()];
    }
    let pieces: Vec<String> = text
        .split([',', '.', ';', ':', '!', '?', '\u{2014}'])
        .map(|piece| piece.trim().to_string())
        .filter(|piece| words(piece).len() >= MIN_WORDS)
        .collect();
    let repeats = pieces
        .iter()
        .enumerate()
        .any(|(at, piece)| pieces[at + 1..].iter().any(|other| same_line(piece, other)));
    match repeats {
        true => pieces,
        // Nothing the punctuation found. The phrase may still be in there
        // unpunctuated, which is the other way a recogniser writes a repeat
        // down.
        false => by_repeat(text).unwrap_or_else(|| vec![text.to_string()]),
    }
}

/// The words of a line, lower-cased, each with where it sits in the original.
///
/// The positions are the point: a piece is handed back as a slice of what was
/// written, so it keeps its capitals and its apostrophes. A marker carries the
/// wording, not the search key.
fn word_spans(text: &str) -> Vec<(String, std::ops::Range<usize>)> {
    let mut found = Vec::new();
    let mut start = None;
    for (at, ch) in text.char_indices() {
        let part_of_a_word = ch.is_alphanumeric() || ch == '\'';
        match (part_of_a_word, start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                found.push((text[from..at].trim_matches('\'').to_lowercase(), from..at));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        found.push((text[from..].trim_matches('\'').to_lowercase(), from..text.len()));
    }
    found.retain(|(word, _)| !word.is_empty());
    found
}

/// A line read as repeats of a phrase it does not punctuate.
///
/// The other half of [`phrases`]. "get down get down get down" arrives as one
/// segment with no commas in it, and read whole it is a line nothing on the
/// record matches — same fault as the punctuated case, and a recogniser does
/// both.
///
/// Each phrase length is tried, shortest first, so that a phrase said twice
/// over is found as itself rather than as one phrase of twice the length. The
/// run may start anywhere: a line often opens on a word that is not part of it
/// ("oh, get down get down"), and what comes before and after the run is kept
/// as its own piece where there is enough of it to be a line.
///
/// `None` when no phrase repeats, which is the ordinary case and leaves the
/// line alone.
fn by_repeat(text: &str) -> Option<Vec<String>> {
    let spans = word_spans(text);
    let n = spans.len();
    if !(LONG_LINE_WORDS..=MOST_WORDS_TO_SEARCH).contains(&n) {
        return None;
    }
    let same = |a: usize, b: usize, k: usize| (0..k).all(|i| spans[a + i].0 == spans[b + i].0);

    for k in MIN_WORDS..=n / 2 {
        for at in 0..=n - 2 * k {
            if !same(at, at + k, k) {
                continue;
            }
            let mut times = 2;
            while at + (times + 1) * k <= n && same(at, at + times * k, k) {
                times += 1;
            }
            // The run, with whatever sits either side of it: a pickup before
            // and a different line after are both worth keeping, and both are
            // dropped if they are too short to be a line of their own.
            let said = |from: usize, to: usize| {
                text[spans[from].1.start..spans[to - 1].1.end].trim().to_string()
            };
            let mut out = Vec::with_capacity(times + 2);
            if at >= MIN_WORDS {
                out.push(said(0, at));
            }
            for n in 0..times {
                out.push(said(at + n * k, at + (n + 1) * k));
            }
            let after = at + times * k;
            if n - after >= MIN_WORDS {
                out.push(said(after, n));
            }
            return Some(out);
        }
    }
    None
}

/// The longest line worth searching for an unpunctuated repeat.
///
/// The search is every phrase length against every position, so it grows with
/// the cube of the line. Past this a segment is a passage rather than a line,
/// and the punctuation in it is what to read instead.
const MOST_WORDS_TO_SEARCH: usize = 64;

/// A line cut to what a player will show, on a word boundary where it can be.
fn comment(text: &str) -> String {
    if text.chars().count() <= COMMENT_CHARS {
        return text.to_string();
    }
    let cut: String = text.chars().take(COMMENT_CHARS).collect();
    let trimmed = match cut.rsplit_once(' ') {
        Some((head, _)) if head.chars().count() >= COMMENT_CHARS / 2 => head,
        _ => cut.trim_end(),
    };
    format!("{}…", trimmed.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(lines: &[(u32, &str)]) -> Transcript {
        Transcript {
            lines: lines
                .iter()
                .map(|&(start_ms, text)| Line {
                    start_ms,
                    end_ms: start_ms + 2_000,
                    text: text.to_string(),
                })
                .collect(),
            ..Default::default()
        }
    }

    fn written(lines: &[(u32, &str)]) -> Transcript {
        Transcript { written: true, ..said(lines) }
    }

    #[test]
    fn a_lyric_files_lines_are_matched_whole_and_word_for_word() {
        // Praise You's lyric file: two lines a recogniser's loose match takes
        // for one, because the shorter is all of the longer but three words.
        // Written down, a line that differs by a word is a different line.
        let lines = [
            (10_000, "I have to praise you"),
            (20_000, "I have to praise you like I should"),
            (40_000, "I have to praise you"),
            (50_000, "I have to praise you like I should"),
            (70_000, "I have to praise you"),
        ];
        let repeated = written(&lines).repeated();
        let found: Vec<(&str, usize)> =
            repeated.iter().map(|refrain| (refrain.text.as_str(), refrain.times())).collect();
        assert_eq!(
            found,
            [("I have to praise you", 3), ("I have to praise you like I should", 2)],
            "{repeated:?}"
        );
        assert_eq!(said(&lines).repeated().len(), 1, "heard lines are matched loosely");
    }

    #[test]
    fn a_lyric_file_with_no_line_that_comes_round_is_read_between_its_punctuation() {
        // Bohemian Rhapsody's lyric file, the one of nineteen measured where no
        // whole line comes round: the phrase that does is inside two lines,
        // once before a comma and once in brackets. It lands where its lines
        // start, and the lines it is not in are the lines sung once, whole.
        let lines = [
            (10_000, "Easy come, easy go, little high, little low"),
            (20_000, "Any way the wind blows, doesn't really matter to me"),
            (90_000, "Mama, ooh (any way the wind blows)"),
            (150_000, "Nothing really matters to me"),
        ];
        let refrains = written(&lines).refrains();
        let hook = &refrains[0];
        assert_eq!(hook.text.to_lowercase(), "any way the wind blows", "{refrains:?}");
        assert_eq!(hook.at, vec![20_000, 90_000], "{refrains:?}");
        let once: Vec<&str> = refrains[1..].iter().map(|refrain| refrain.text.as_str()).collect();
        assert_eq!(
            once,
            ["Easy come, easy go, little high, little low", "Nothing really matters to me"],
            "{refrains:?}"
        );
        assert!(said(&lines).hook().is_none(), "a recogniser's segments are not cut so");
    }

    #[test]
    fn a_lyric_file_with_nothing_repeated_between_its_punctuation_is_read_for_runs_of_words() {
        // No line and no piece of one comes round, but three words do.
        let lines = [
            (10_000, "I never sleep cause sleep is the cousin of death"),
            (20_000, "beyond the walls of intelligence"),
            (40_000, "they tell me I never sleep at all"),
        ];
        let hook = written(&lines).hook().expect("a run of three words sung twice");
        assert_eq!(hook.text, "I never sleep");
        assert_eq!(hook.at, vec![10_000, 40_000]);
    }

    #[test]
    fn two_words_in_common_are_not_a_repeat_in_a_lyric_file() {
        // What two lines that share only two words share is grammar: on the
        // lyric files measured, "way the", "to me", "the wind".
        let lines = [(10_000, "walking in the rain tonight"), (40_000, "a light in the window")];
        assert!(written(&lines).hook().is_none(), "{:?}", written(&lines).refrains());
    }

    #[test]
    fn a_run_of_words_is_found_once_and_not_again_inside_itself() {
        // "any way the wind blows" in two lines, not also "way the wind" and
        // "the wind blows" as lines of their own.
        let lines = [
            (10_000, "so you think any way the wind blows is fine"),
            (40_000, "I know any way the wind blows we go"),
        ];
        let repeated = written(&lines).repeated();
        let found: Vec<&str> = repeated.iter().map(|refrain| refrain.text.as_str()).collect();
        assert_eq!(found, ["any way the wind blows"], "{repeated:?}");
    }

    /// The report's shape: an intro line, then the first half-minute's lines
    /// all stamped alike, the hook among them, and the record timed from
    /// there.
    fn stamped_alike() -> Vec<(u32, &'static str)> {
        vec![
            (120, "who is cooking up tonight"),
            (3_520, "hey"),
            (3_520, "slow it down"),
            (3_520, "hold me closer now tonight"),
            (3_520, "shake it all around the room"),
            (3_520, "slow it down"),
            (3_520, "hold me closer now tonight"),
            (35_250, "never coming for the drama"),
            (38_570, "slow it down"),
            (40_720, "hold me closer now tonight"),
            (46_920, "slow it down"),
            (49_070, "hold me closer now tonight"),
        ]
    }

    #[test]
    fn a_line_stamped_with_the_time_of_the_line_before_is_heard_and_not_placed() {
        for transcript in [said(&stamped_alike()), written(&stamped_alike())] {
            let hook = transcript.hook().expect("a line sung four times");
            assert_eq!(hook.text, "hold me closer now tonight", "{hook:?}");
            assert_eq!(hook.times(), 4, "every time it is sung counts: {hook:?}");
            assert_eq!(hook.at, vec![40_720, 49_070], "{hook:?}");
            let moments = transcript.moments();
            assert!(
                !moments.iter().any(|moment| moment.time_ms == 3_520),
                "nothing is cued at a time seventeen lines share: {moments:?}"
            );
        }
    }

    #[test]
    fn the_first_of_a_run_of_lines_stamped_alike_keeps_its_time() {
        let transcript = written(&[
            (3_520, "slow it down"),
            (3_520, "shake it all around the room"),
            (40_000, "slow it down"),
        ]);
        assert_eq!(transcript.hook().unwrap().at, vec![3_520, 40_000]);
    }

    #[test]
    fn a_line_is_inside_another_by_its_words_and_not_its_letters() {
        assert!(inside("praise you", "I have to praise you like I should"));
        assert!(inside("Praise you!", "I have to praise you, like I should"));
        assert!(inside("me", "take me home"));
        assert!(!inside("me", "home"));
        assert!(!inside("you praise", "I have to praise you like I should"));
        assert!(!inside("hold me closer now", "hold me closer now"), "a line is not inside itself");
    }

    #[test]
    fn the_most_repeated_line_is_the_hook() {
        let transcript = said(&[
            (10_000, "walking through the city at night"),
            (20_000, "and I don't want to go home"),
            (30_000, "hold me closer now"),
            (60_000, "hold me closer now"),
            (90_000, "the rain has not stopped falling"),
            (120_000, "hold me closer now"),
        ]);

        let hook = transcript.hook().expect("a line sung three times is a hook");
        assert_eq!(hook.text, "hold me closer now");
        assert_eq!(hook.times(), 3);
        assert_eq!(hook.at, vec![30_000, 60_000, 120_000]);
    }

    #[test]
    fn a_line_heard_slightly_differently_each_time_is_still_one_line() {
        // What a recogniser actually does to the same sung phrase.
        let transcript = said(&[
            (30_000, "Hold me closer now"),
            (60_000, "hold me, closer now"),
            (90_000, "hold me closer, now!"),
            (120_000, "Oh hold me closer now"),
        ]);

        let hook = transcript.hook().expect("four hearings of one line");
        assert_eq!(hook.times(), 4, "{:?}", transcript.refrains());
    }

    #[test]
    fn two_different_lines_are_not_merged() {
        let transcript = said(&[
            (10_000, "hold me closer now"),
            (40_000, "let me go tonight"),
            (70_000, "hold me closer now"),
        ]);

        let refrains = transcript.refrains();
        assert_eq!(refrains.len(), 2, "{refrains:?}");
        assert_eq!(refrains[0].text, "hold me closer now");
        assert_eq!(refrains[0].times(), 2);
    }

    #[test]
    fn an_ad_lib_is_not_a_hook() {
        // "yeah" on its own is the most repeated thing in half the vocal stems
        // ever recorded and marks nothing.
        let transcript = said(&[
            (10_000, "yeah"),
            (20_000, "yeah!"),
            (30_000, "yeah"),
            (40_000, "yeah"),
            (50_000, "take me all the way down"),
            (80_000, "take me all the way down"),
        ]);

        let hook = transcript.hook().unwrap();
        assert_eq!(hook.text, "take me all the way down");
    }

    #[test]
    fn a_phrase_repeated_inside_one_segment_is_counted_as_repeated() {
        // The fault: a recogniser hands back a segment, not a lyric line, and
        // a segment holding a phrase and its repeats read as one long line
        // that matched nothing on the record — no hook, no refrain, and a
        // marker saying a paragraph.
        let transcript = said(&[(
            30_000,
            "get down, get down, get down, I'm getting down, get down, get down, get down, \
             I'm getting down",
        )]);

        let refrains = transcript.refrains();
        let down = refrains
            .iter()
            .find(|line| line.text.eq_ignore_ascii_case("get down"))
            .unwrap_or_else(|| panic!("the phrase was never found: {refrains:?}"));
        assert_eq!(down.times(), 6, "{refrains:?}");
        let getting = refrains
            .iter()
            .find(|line| same_line(&line.text, "I'm getting down"))
            .unwrap_or_else(|| panic!("the other phrase was never found: {refrains:?}"));
        assert_eq!(getting.times(), 2, "{refrains:?}");

        // It is one place all the same. Six cues two seconds apart is six
        // cues nobody can use, and the recogniser timed the segment rather
        // than the phrases inside it.
        assert_eq!(down.places(), 1, "{down:?}");
        assert_eq!(down.at, vec![30_000]);
    }

    #[test]
    fn a_phrase_sung_over_in_one_breath_is_still_the_hook() {
        let transcript = said(&[
            (10_000, "walking through the city at night"),
            (30_000, "get down, get down, get down, get down"),
        ]);
        let hook = transcript.hook().expect("a phrase sung four times is a hook");
        assert!(hook.text.eq_ignore_ascii_case("get down"), "{hook:?}");
        assert_eq!(hook.times(), 4);
    }

    #[test]
    fn a_phrase_repeated_without_any_punctuation_is_still_found() {
        // The other way a recogniser writes a repeat down, and the half the
        // punctuation split cannot reach.
        let transcript = said(&[(30_000, "Get Down Get Down Get Down Get Down")]);
        let refrains = transcript.refrains();
        assert_eq!(refrains.len(), 1, "{refrains:?}");
        assert_eq!(refrains[0].times(), 4, "{refrains:?}");
        // And it keeps the writing, not the search key: a marker carries the
        // wording, so the capitals survive.
        assert_eq!(refrains[0].text, "Get Down", "{refrains:?}");
    }

    #[test]
    fn a_run_is_found_wherever_it_starts_and_what_sits_round_it_is_kept() {
        let transcript =
            said(&[(30_000, "oh yeah get down get down get down and then we go home again")]);
        let refrains = transcript.refrains();
        let down = refrains
            .iter()
            .find(|r| r.text.eq_ignore_ascii_case("get down"))
            .unwrap_or_else(|| panic!("{refrains:?}"));
        assert_eq!(down.times(), 3, "{refrains:?}");
        // What came after the run is a line of its own rather than lost.
        assert!(
            refrains.iter().any(|r| r.text.contains("home again")),
            "the tail was dropped: {refrains:?}"
        );
    }

    #[test]
    fn a_phrase_said_twice_over_is_found_as_itself_and_not_as_a_longer_one() {
        // Shortest length first: "get down" four times, not "get down get
        // down" twice.
        let transcript = said(&[(30_000, "get down get down get down get down")]);
        assert_eq!(transcript.refrains()[0].text.split_whitespace().count(), 2);
    }

    #[test]
    fn an_ordinary_line_with_no_repeat_in_it_is_left_alone() {
        // The search must not invent a phrase. Nothing here repeats, so the
        // line stays whole however long it is.
        let line = "walking through the city at night with nobody else around at all";
        let transcript = said(&[(10_000, line), (90_000, line)]);
        let refrains = transcript.refrains();
        assert_eq!(refrains.len(), 1, "{refrains:?}");
        assert_eq!(refrains[0].text, line);
    }

    #[test]
    fn an_ordinary_sentence_with_a_comma_in_it_is_left_whole() {
        // Splitting is only worth doing where it finds a repeat. "wait, I
        // remember you" cut on its comma is two fragments that mean nothing
        // apart.
        let line = "wait, I remember you from somewhere a long time ago";
        let transcript = said(&[(10_000, line), (90_000, line)]);
        let refrains = transcript.refrains();
        assert_eq!(refrains.len(), 1, "{refrains:?}");
        assert_eq!(refrains[0].text, line);
        assert_eq!(refrains[0].times(), 2);
    }

    #[test]
    fn a_recogniser_stuck_in_a_loop_does_not_invent_a_hook() {
        // Whisper's worst habit: the same line emitted over and over, a second
        // apart, where there is really nothing being sung at all.
        let mut lines: Vec<(u32, &str)> = Vec::new();
        for i in 0..40 {
            lines.push((60_000 + i * 900, "thanks for watching"));
        }
        let transcript = said(&lines);

        let hook = transcript.hook();
        // Forty emissions inside a minute are one airing, so it never reaches
        // the two separate landings a hook needs.
        assert!(hook.is_none(), "{hook:?}");
    }

    #[test]
    fn a_line_sung_twice_inside_a_chorus_is_one_landing() {
        let transcript = said(&[
            (30_000, "hold me closer now"),
            (32_000, "hold me closer now"),
            (90_000, "hold me closer now"),
            (92_000, "hold me closer now"),
        ]);
        let hook = transcript.hook().unwrap();
        assert_eq!(hook.at, vec![30_000, 90_000], "a cue two seconds later is no use");
    }

    #[test]
    fn a_line_said_once_is_not_a_hook() {
        let transcript = said(&[(10_000, "a single spoken sample about nothing")]);
        assert!(transcript.hook().is_none());
        assert_eq!(transcript.refrains().len(), 1, "it is still a line");
    }

    #[test]
    fn an_instrumental_has_nothing_to_say() {
        let transcript = Transcript::default();
        assert!(transcript.is_empty());
        assert!(transcript.hook().is_none());
        assert!(transcript.vocal_in().is_none());
        assert!(transcript.moments().is_empty());
    }

    #[test]
    fn a_line_gets_one_cue_however_often_it_comes_round() {
        // The complaint this answers: a hook sung six times was six cues
        // saying the same thing, so a player could jump to one moment of the
        // record and the drops had nowhere left to go.
        // A chorus: the line comes round every eight seconds.
        let transcript = said(&[
            (10_000, "walking through the city at night"),
            (30_000, "hold me closer now"),
            (38_000, "hold me closer now"),
            (46_000, "hold me closer now"),
        ]);

        let moments = transcript.moments();
        let kinds: Vec<MomentKind> = moments.iter().map(|m| m.kind).collect();
        assert_eq!(
            kinds,
            // The opening line is sung once, so it comes through as itself
            // rather than as a nameless "the voice arrives" — which is the
            // same moment with the words on it.
            vec![MomentKind::Line, MomentKind::Hook, MomentKind::Return, MomentKind::Return],
            "the line is named once and comes back as returns"
        );
        assert_eq!(moments[0].time_ms, 10_000);
        assert_eq!(moments[0].text, "walking through the city at night");
        assert_eq!(moments[1].time_ms, 30_000, "where the line first lands");
        assert_eq!(
            moments.iter().filter(|m| m.kind == MomentKind::Hook).count(),
            1,
            "only the first landing is worth a button"
        );
        assert_eq!(moments[1].text, "hold me closer now");
    }

    #[test]
    fn a_line_that_sings_the_title_is_the_hook_though_another_comes_round_more() {
        let transcript = Transcript {
            title: "Hold Me Closer (Radio Edit)".into(),
            ..said(&[
                (20_000, "and I don't want to go home"),
                (40_000, "hold me closer now"),
                (60_000, "and I don't want to go home"),
                (80_000, "hold me closer now"),
                (100_000, "and I don't want to go home"),
            ])
        };
        assert_eq!(transcript.hook().map(|hook| hook.text).as_deref(), Some("hold me closer now"));
        let moments = transcript.moments();
        let cued: Vec<(MomentKind, &str)> = moments
            .iter()
            .filter(|m| matches!(m.kind, MomentKind::Hook | MomentKind::SecondLine))
            .map(|m| (m.kind, m.text.as_str()))
            .collect();
        // And the line that comes round most is the second line.
        assert_eq!(
            cued,
            vec![
                (MomentKind::SecondLine, "and I don't want to go home"),
                (MomentKind::Hook, "hold me closer now")
            ]
        );
    }

    #[test]
    fn a_title_sung_once_or_not_at_all_leaves_the_hook_to_the_count() {
        let lines = [
            (20_000, "and I don't want to go home"),
            (40_000, "hold me closer now"),
            (60_000, "and I don't want to go home"),
        ];
        for title in ["Hold Me Closer", "Something Else Entirely", ""] {
            let transcript = Transcript { title: title.into(), ..said(&lines) };
            assert_eq!(
                transcript.hook().map(|hook| hook.text).as_deref(),
                Some("and I don't want to go home"),
                "{title:?}"
            );
        }
    }

    #[test]
    fn a_title_is_sung_without_its_mix_its_version_or_who_it_features() {
        assert_eq!(sung_title("Latch (feat. Sam Smith)"), "Latch");
        assert_eq!(sung_title("Sirens - Original Mix"), "Sirens");
        assert_eq!(sung_title("Hold Me Closer [Extended] ft. Somebody"), "Hold Me Closer");
        assert_eq!(sung_title("(I Can't Get No) Satisfaction"), "Satisfaction");
        assert!(sings_the_title("Praise You", "I have to praise you like I should"));
        assert!(sings_the_title("Hold Me Closer (Radio Edit)", "hold me closer"));
        assert!(!sings_the_title("Home", "take me homeward"), "words, not letters");
        assert!(!sings_the_title("", "hold me closer now"));
    }

    #[test]
    fn the_second_most_repeated_line_is_the_second_line_and_gets_a_cue_of_its_own() {
        // One cue each, which is the other half of the rule: the slots saved
        // by not repeating the hook are worth spending on a different line.
        let transcript = said(&[
            (20_000, "hold me closer now"),
            (40_000, "and I don't want to go home"),
            (80_000, "hold me closer now"),
            (100_000, "and I don't want to go home"),
            (140_000, "hold me closer now"),
        ]);

        let moments = transcript.moments();
        let cued: Vec<(MomentKind, &str)> = moments
            .iter()
            .filter(|m| matches!(m.kind, MomentKind::Hook | MomentKind::SecondLine))
            .map(|m| (m.kind, m.text.as_str()))
            .collect();
        // In time order, and the one sung three times is the hook; the one
        // sung twice is the second line.
        assert_eq!(
            cued,
            vec![
                (MomentKind::Hook, "hold me closer now"),
                (MomentKind::SecondLine, "and I don't want to go home")
            ]
        );
        // And each comes back, carrying the same words so a cue set can tell
        // which line it is without reading it again. The hook's returns are a
        // minute apart, so the first of them is its comeback; the other, and
        // the lesser line's return, are returns however long they were away.
        assert_eq!(
            moments.iter().filter(|m| m.kind == MomentKind::Return).count(),
            2,
            "{moments:?}"
        );
        let comebacks: Vec<u32> =
            moments.iter().filter(|m| m.kind == MomentKind::Comeback).map(|m| m.time_ms).collect();
        assert_eq!(comebacks, vec![80_000], "{moments:?}");
        assert!(moments.iter().all(|m| !m.text.is_empty()));
    }

    #[test]
    fn the_hook_coming_back_from_its_longest_absence_is_a_comeback_and_the_rest_are_returns() {
        // The report this answers: a hook sung through a chorus, gone for a
        // thirty-six second break, and back — with no button on the return,
        // while three lines of the first verse had one each. A second chorus
        // twenty-five seconds later is a return: one comeback a record.
        let transcript = said(&[
            (40_000, "hold me closer now"),
            (48_000, "hold me closer now"),
            (56_000, "hold me closer now"),
            (100_000, "hold me closer now"),
            (108_000, "hold me closer now"),
            (133_000, "hold me closer now"),
        ]);
        let kinds: Vec<(u32, MomentKind)> =
            transcript.moments().iter().map(|m| (m.time_ms, m.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                (40_000, MomentKind::Hook),
                (48_000, MomentKind::Return),
                (56_000, MomentKind::Return),
                (100_000, MomentKind::Comeback),
                (108_000, MomentKind::Return),
                (133_000, MomentKind::Return),
            ]
        );
        // A hook that is never away long enough has no comeback at all.
        let steady = said(&[(40_000, "hold me closer now"), (55_000, "hold me closer now")]);
        assert!(!steady.moments().iter().any(|m| m.kind == MomentKind::Comeback));
    }

    #[test]
    fn a_fourth_repeated_line_is_still_a_line_and_not_nothing() {
        // Three repeated lines get buttons of their own. The fourth used to
        // fall between the lists — not a refrain, not sung once — and vanish:
        // no marker, no spare-button offer. It is a line.
        let mut lines: Vec<(u32, &str)> = Vec::new();
        for (i, text) in [
            "hold me closer now",
            "and I don't want to go home",
            "walking through the city at night",
            "the rain has not stopped falling",
        ]
        .iter()
        .enumerate()
        {
            lines.push((20_000 + i as u32 * 10_000, text));
            lines.push((120_000 + i as u32 * 10_000, text));
        }
        let transcript = said(&lines);
        let moments = transcript.moments();
        // Which of the four is fourth is the ranking's business — equal
        // counts go to the longer line — so what is asserted is that three
        // have buttons of their own and the fourth is a line, where it first
        // lands, rather than nowhere.
        let kinds: Vec<MomentKind> = moments
            .iter()
            .filter(|m| {
                matches!(
                    m.kind,
                    MomentKind::Hook
                        | MomentKind::SecondLine
                        | MomentKind::Refrain
                        | MomentKind::Line
                )
            })
            .map(|m| m.kind)
            .collect();
        let count = |kind: MomentKind| kinds.iter().filter(|k| **k == kind).count();
        assert_eq!(count(MomentKind::Hook), 1, "{moments:?}");
        assert_eq!(count(MomentKind::SecondLine), 1, "{moments:?}");
        assert_eq!(count(MomentKind::Refrain), 1, "{moments:?}");
        let fourth: Vec<&Moment> = moments.iter().filter(|m| m.kind == MomentKind::Line).collect();
        assert_eq!(fourth.len(), 1, "{moments:?}");
        assert!(fourth[0].time_ms < 60_000, "where it first lands: {:?}", fourth[0]);
    }

    #[test]
    fn spare_lines_are_spread_over_the_time_they_cover_and_not_along_the_list() {
        // Ten lines in the first ten seconds and one a minute and a half
        // later. Spread along the list, four of eleven are all in the first
        // ten seconds; spread over time, the late one is always among them.
        let mut timed: Vec<(u32, u32)> = (0..10).map(|i| (i * 1_000, i)).collect();
        timed.push((100_000, 10));
        let picked: Vec<u32> = spread_in_time(timed, 4).into_iter().map(|(at, _)| at).collect();
        assert_eq!(picked.len(), 4);
        assert!(picked.contains(&100_000), "{picked:?}");
        assert!(picked.windows(2).all(|w| w[0] < w[1]), "in time order: {picked:?}");
        // Fewer things than places takes them all, in time order.
        let few = spread_in_time(vec![(5_000, 'b'), (1_000, 'a')], 4);
        assert_eq!(few, vec![(1_000, 'a'), (5_000, 'b')]);
        assert!(spread_in_time(vec![(1_000, 'a')], 0).is_empty());
    }

    #[test]
    fn only_the_handful_of_lines_a_track_leans_on_get_cues() {
        // A player has eight hot cues and the arrangement wants most of them.
        // A very repetitive vocal must not take the lot.
        // Six distinct lines, each sung twice, in the order a recogniser
        // would emit them — which is always ascending, and which the grouping
        // relies on to tell one airing from the next.
        // Six lines with nothing in common, each sung twice, in the order a
        // recogniser emits them — always ascending, which is what the grouping
        // relies on to tell one airing from the next.
        const VERSES: [&str; 6] = [
            "hold me closer now",
            "walking through the city at night",
            "and I don't want to go home",
            "the rain has not stopped falling",
            "take me all the way down",
            "nothing here was ever ours",
        ];
        let mut lines: Vec<(u32, &str)> = Vec::new();
        for round in 0..2u32 {
            for (index, verse) in VERSES.iter().enumerate() {
                lines.push((round * 120_000 + index as u32 * 10_000, verse));
            }
        }
        let transcript = said(&lines);

        let cued = transcript
            .moments()
            .iter()
            .filter(|m| {
                matches!(m.kind, MomentKind::Hook | MomentKind::SecondLine | MomentKind::Refrain)
            })
            .count();
        assert_eq!(cued, LINES, "every repeated line took a slot: {cued}");
    }

    #[test]
    fn a_track_that_opens_on_its_hook_gets_one_cue_not_two() {
        let transcript = said(&[(8_000, "hold me closer now"), (68_000, "hold me closer now")]);
        let moments = transcript.moments();
        // The hook, at the moment the voice also comes in, and no second
        // moment for the entry — calling it "the voice comes in" when it is
        // the hook throws away the more useful of the two names.
        assert_eq!(moments[0].kind, MomentKind::Hook, "the hook outranks the entry");
        assert!(
            !moments.iter().any(|m| m.kind == MomentKind::VocalIn),
            "the entry was cued twice: {moments:?}"
        );
        // The line coming round a minute later is the hook back from a verse,
        // which is offered as a button; a return inside a chorus would be a
        // marker only.
        assert_eq!(moments.len(), 2, "{moments:?}");
        assert_eq!(moments[1].kind, MomentKind::Comeback);
    }

    #[test]
    fn a_long_line_is_cut_to_something_a_player_can_show() {
        // Not because the screen is small — a CDJ-3000X shows a good deal
        // more than a line — but because a recogniser that has run a whole
        // verse together should not put a paragraph on a marker.
        let long = "and we will keep on running until the morning comes around again and the \
                    streetlights go out one by one behind us all the way home";
        let transcript = said(&[(10_000, long), (70_000, long)]);
        let hook = transcript.moments().into_iter().find(|m| m.kind == MomentKind::Hook).unwrap();

        assert!(hook.text.chars().count() <= COMMENT_CHARS + 1, "{:?}", hook.text);
        assert!(hook.text.ends_with('…'));
        // Cut between words rather than through one.
        assert!(long.starts_with(hook.text.trim_end_matches('…')), "{:?}", hook.text);
    }

    #[test]
    fn a_name_that_says_instrumental_is_taken_at_its_word() {
        assert!(named_as_instrumental("Der Kommissar (Instrumental)"));
        assert!(named_as_instrumental("artist - title [instrumental].flac"));
        assert!(named_as_instrumental("Something (Inst)"));
    }

    #[test]
    fn a_name_that_only_might_mean_instrumental_is_not() {
        // The cost of being wrong is a record that silently never gets cued
        // from its words, so only the word that means one thing everywhere
        // counts. "Dub" and "beats" mean an instrumental in some rooms and a
        // vocal record in others.
        for name in [
            "Peverelist - Dub",
            "Dub Mix",
            "Boogie Beats",
            "Instant Crush",
            "The Instrument Of My Hands",
        ] {
            assert!(!named_as_instrumental(name), "{name} should not count");
        }
    }

    #[test]
    fn similarity_counts_repeats() {
        let no = words("no no no no");
        let one = words("no");
        assert!(similarity(&no, &one) < SAME, "{}", similarity(&no, &one));
        assert_eq!(similarity(&no, &no), 1.0);
    }

    #[test]
    fn words_are_case_and_punctuation_blind_but_keep_contractions() {
        assert_eq!(words("Don't Stop — the Music!"), vec!["don't", "stop", "the", "music"]);
        assert_eq!(words("'quoted'"), vec!["quoted"]);
        assert_eq!(words("   "), Vec::<String>::new());
    }
}
