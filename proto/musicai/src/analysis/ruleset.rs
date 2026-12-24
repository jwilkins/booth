//! Rulesets for the hot cues, written in plain English.
//!
//! [`super::cues`] decides the eight buttons by one fixed set of rules, and
//! those are Booth's own. This is the other way: a sentence or two saying
//! where each button goes, read into [`Rules`] and carried out on a track. It
//! only ever decides the hot cues. The markers are the same whichever ruleset
//! is chosen, because they say what the record is rather than how it is
//! played. Section 13 of `docs/cue-rules.md`.
//!
//! The reading is done here, by a vocabulary, and not by a language model. A
//! model would take looser English, but it needs a download or somebody's
//! account, and it can read one sentence two ways on two days, which on a
//! button pressed in front of a room is the worse fault. What a vocabulary
//! gets wrong it can at least own up to: every word that means something and
//! wasn't understood is handed back in [`Reading::missed`], and
//! [`Rules::said`] says the rest back in Booth's words, so that nobody has to
//! trust a reading they haven't seen.

use crate::export::Cue;

use super::cues::{mark_the_main_ones, Candidate, Reason, HOT_CUES, LOOP_BARS, TOGETHER_MS};
use super::place::BEATS_PER_BAR;
use super::structure::Kind;

/// The rulesets that come with Booth, besides its own: a name, and the English
/// it is read from. The same reader reads these and a person's, so what is
/// shown for one of them is also an example of how to write another.
pub const BUILT_IN: [(&str, &str); 2] = [
    (
        "Phrases, from both ends",
        "Put one hot cue at the start of each song phrase, starting after any intro and ending \
         before any outro. A should go to the first, H to the last, and work inwards from both \
         sides. A and H are 2 bar loops.",
    ),
    (
        "Phrases, in order",
        "Put one hot cue at the start of each phrase, in order, starting after any intro and \
         ending before any outro.",
    ),
];

/// What Booth's own rules are called, where a ruleset is chosen.
pub const BOOTHS_OWN: &str = "Booth\u{2019}s own: words and drops";

/// Booth's own rules, said for somebody choosing between rulesets: sections 6
/// to 9 of `docs/cue-rules.md`, which is what [`super::cues`] follows.
pub const BOOTHS_OWN_RULES: [&str; 9] = [
    "A: the hook, which is the line that comes round most, a line that sings the title first",
    "B: the main break",
    "C: the next most repeated line",
    "D: the main drop",
    "E and F: a build before a drop, then the longest instrumental stretch, then the next most \
     repeated line. With none of those, whatever else is worth most",
    "G and H: 2 bar loops on the last two phrases, not counting an outro at the end",
    "A line gets one button. Where the main drop or break lands on the hook, it takes the \
     hook\u{2019}s words and A goes to the next line",
    "With no words, A and C take a build and an instrumental stretch. B and D stay empty on a \
     record with no break or drop",
    "No two hot cues within 2 bars of each other, except G and H on a phrase A to D is also on",
];

/// The kind of moment a rule names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    /// Any section the phrase analysis found, as rule 8.5.3 counts them.
    Phrase,
    Section(Kind),
    /// The line the record comes back to most.
    Hook,
    /// Any sung line.
    Sung,
    Instrumental,
    /// The track's first downbeat.
    Start,
    /// Every so many beats.
    Every(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    Each,
    /// Counting from 1.
    Nth(usize),
    /// Counting back, 1 being the last.
    FromEnd(usize),
    First(usize),
    Last(usize),
    /// The main drop or break, and the hook where it places best.
    Main,
    Longest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    what: What,
    which: Which,
    /// Beats after it, or before it where negative.
    offset: i32,
}

/// One thing said: these buttons, on these places, looping or not. With no
/// buttons it is about whichever are left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Statement {
    letters: Vec<u8>,
    places: Vec<Place>,
    /// The places are alternatives, best first, rather than one a button.
    either: bool,
    /// How long the loop is, in beats.
    loops: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Order {
    /// The earliest moment on the first button.
    #[default]
    InTime,
    /// The first moment on the first button, the last on the last, and so on
    /// towards the middle.
    Inwards,
    /// In time, but over the whole record where there are more moments than
    /// buttons, rather than its first few.
    Spread,
}

/// A ruleset, understood.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    statements: Vec<Statement>,
    order: Order,
    /// Kinds of section nothing goes in. For the intro and the outro that is
    /// only the ones the record opens and ends on.
    without: Vec<Kind>,
}

/// Something in a ruleset that wasn't understood.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missed {
    pub words: String,
    /// The stretch of the text it was in, for finding it.
    pub within: String,
}

/// What came of reading a ruleset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub rules: Rules,
    pub missed: Vec<Missed>,
}

// ---------------------------------------------------------------- reading

#[derive(Clone, Debug, PartialEq, Eq)]
struct Token {
    /// Lower case, which is what it is matched by. `,` and `.` for the breaks.
    low: String,
    raw: String,
}

fn tokens(text: &str) -> Vec<Token> {
    // Apostrophes go rather than split, so "don't" is one word.
    let text: String = text
        .chars()
        .filter(|c| !matches!(c, '\'' | '\u{2019}' | '"' | '\u{201c}' | '\u{201d}'))
        .collect();
    let mut out: Vec<Token> = Vec::new();
    let push = |out: &mut Vec<Token>, raw: &str| {
        out.push(Token { low: raw.to_lowercase(), raw: raw.to_string() });
    };
    let mut word = String::new();
    let chars: Vec<char> = text.chars().chain(['\n']).collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_alphanumeric() {
            // "4bar" is two words written as one.
            if word.chars().last().is_some_and(|l| l.is_ascii_digit())
                && c.is_alphabetic()
                && !matches!(
                    chars[i..].iter().take(2).collect::<String>().to_lowercase().as_str(),
                    "st" | "nd" | "rd" | "th"
                )
                && word.chars().all(|l| l.is_ascii_digit())
            {
                push(&mut out, &std::mem::take(&mut word));
            }
            word.push(c);
            continue;
        }
        let single = word.chars().count() == 1;
        if !word.is_empty() {
            push(&mut out, &std::mem::take(&mut word));
        }
        match c {
            ',' | '\u{2014}' | '(' | ')' => push(&mut out, ","),
            '.' | ';' | '\n' | '!' | '?' => push(&mut out, "."),
            '&' | '+' | '/' => push(&mut out, "and"),
            // "A-D" is a range, and "2-bar" is two words.
            '-' | '\u{2013}' if single && chars.get(i + 2).is_none_or(|c| !c.is_alphanumeric()) => {
                push(&mut out, "to")
            }
            _ => {}
        }
    }
    out
}

fn number(word: &str) -> Option<usize> {
    const WORDS: [(&str, usize); 11] = [
        ("one", 1),
        ("two", 2),
        ("three", 3),
        ("four", 4),
        ("five", 5),
        ("six", 6),
        ("seven", 7),
        ("eight", 8),
        ("sixteen", 16),
        ("thirtytwo", 32),
        ("single", 1),
    ];
    let known = WORDS.iter().find(|(name, _)| *name == word).map(|(_, n)| *n);
    // Nothing here is ever more than a few hundred bars, and a bound keeps the
    // arithmetic on beats from having to think about overflow.
    known.or_else(|| word.parse().ok().filter(|n| (1..=999).contains(n)))
}

fn ordinal(word: &str) -> Option<usize> {
    const WORDS: [&str; 8] =
        ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth"];
    WORDS.iter().position(|name| *name == word).map(|at| at + 1).or_else(|| {
        let digits = ["st", "nd", "rd", "th"].iter().find_map(|end| word.strip_suffix(end))?;
        digits.parse().ok().filter(|n| (1..=99).contains(n))
    })
}

/// The moment a word names, and whether it names all of them.
fn what(word: &str) -> Option<(What, bool)> {
    Some(match word {
        "phrase" | "section" | "part" => (What::Phrase, false),
        "phrases" | "sections" | "parts" => (What::Phrase, true),
        "intro" => (What::Section(Kind::Intro), false),
        "intros" => (What::Section(Kind::Intro), true),
        "outro" => (What::Section(Kind::Outro), false),
        "outros" => (What::Section(Kind::Outro), true),
        "build" | "buildup" | "riser" => (What::Section(Kind::Up), false),
        "builds" | "buildups" | "risers" => (What::Section(Kind::Up), true),
        "drop" | "chorus" => (What::Section(Kind::Chorus), false),
        "drops" | "choruses" => (What::Section(Kind::Chorus), true),
        "break" | "breakdown" => (What::Section(Kind::Down), false),
        "breaks" | "breakdowns" => (What::Section(Kind::Down), true),
        "verse" => (What::Section(Kind::Verse), false),
        "verses" => (What::Section(Kind::Verse), true),
        "hook" => (What::Hook, false),
        "hooks" => (What::Hook, true),
        // "Where the vocals come in" is one place, plural or not.
        "vocal" | "vocals" | "voice" | "singing" | "lyric" | "lyrics" | "line" | "words" => {
            (What::Sung, false)
        }
        "lines" => (What::Sung, true),
        "instrumental" => (What::Instrumental, false),
        _ => return None,
    })
}

/// Words that say nothing a rule turns on.
fn says_nothing(word: &str) -> bool {
    const WORDS: &[&str] = &[
        "a",
        "an",
        "the",
        "of",
        "on",
        "at",
        "to",
        "in",
        "into",
        "onto",
        "for",
        "with",
        "from",
        "by",
        "as",
        "and",
        "then",
        "but",
        "also",
        "put",
        "place",
        "set",
        "add",
        "use",
        "make",
        "give",
        "go",
        "goes",
        "going",
        "get",
        "gets",
        "should",
        "must",
        "will",
        "would",
        "be",
        "is",
        "are",
        "being",
        "it",
        "its",
        "that",
        "this",
        "there",
        "they",
        "them",
        "these",
        "those",
        "which",
        "where",
        "hot",
        "cue",
        "cues",
        "hotcue",
        "hotcues",
        "button",
        "buttons",
        "pad",
        "pads",
        "letter",
        "letters",
        "point",
        "points",
        "marker",
        "markers",
        "song",
        "songs",
        "track",
        "tracks",
        "record",
        "records",
        "tune",
        "start",
        "starts",
        "starting",
        "beginning",
        "begins",
        "begin",
        "work",
        "works",
        "working",
        "fill",
        "filling",
        "assign",
        "please",
        "i",
        "want",
        "like",
        "have",
        "has",
        "so",
        "any",
        "up",
        "come",
        "comes",
        "coming",
        "enter",
        "enters",
        "long",
        "sung",
        "both",
        "side",
        "sides",
        "down",
        "own",
        "down",
        "land",
        "lands",
        "sit",
        "sits",
        "just",
        "each",
        "every",
        "all",
        "time",
        "new",
        "next",
        "mark",
        "marks",
    ];
    WORDS.contains(&word)
}

fn is_loop(word: &str) -> bool {
    matches!(word, "loop" | "loops" | "looping" | "looped")
}

/// Whether a word reads on from a button's letter: "A on", "A should".
fn follows_a_letter(word: &str) -> bool {
    matches!(
        word,
        "on" | "at"
            | "to"
            | "is"
            | "are"
            | "and"
            | "goes"
            | "go"
            | "gets"
            | "should"
            | "loops"
            | "marks"
            | "must"
            | "in"
            | ","
            | "."
            | "for"
            | "will"
            | "as"
            | "be"
    )
}

fn is_unit(word: &str) -> Option<u32> {
    match word {
        "bar" | "bars" | "measure" | "measures" => Some(BEATS_PER_BAR as u32),
        "beat" | "beats" => Some(1),
        _ => None,
    }
}

struct Reader {
    tokens: Vec<Token>,
    at: usize,
    done: Vec<Statement>,
    now: Statement,
    /// How much of `now` was there at the last comma or "and".
    places_before: usize,
    loops_before: bool,
    /// `now` had its buttons named last — "the drop on D" — so what follows a
    /// comma or an "and" is about something else.
    closed: bool,
    separated: bool,
    // What has been said about a place not named yet.
    each: bool,
    which: Option<Which>,
    longest: bool,
    main: bool,
    offset: i32,
    last: Option<Place>,
    /// The last kind of place named, for "A on the first, B on the second".
    noun: What,
    order: Order,
    without: Vec<Kind>,
    /// The token a "not" was at, while it lasts.
    not: Option<usize>,
    unknown: Vec<usize>,
}

/// Read a ruleset written in English.
pub fn read(text: &str) -> Reading {
    let mut reader = Reader {
        tokens: tokens(text),
        at: 0,
        done: Vec::new(),
        now: Statement::default(),
        places_before: 0,
        loops_before: false,
        closed: false,
        separated: true,
        each: false,
        which: None,
        longest: false,
        main: false,
        offset: 0,
        last: None,
        noun: What::Phrase,
        order: Order::default(),
        without: Vec::new(),
        not: None,
        unknown: Vec::new(),
    };
    while reader.at < reader.tokens.len() {
        reader.step();
    }
    reader.finish_statement();
    reader.reading()
}

impl Reader {
    fn word(&self, ahead: usize) -> &str {
        self.tokens.get(self.at + ahead).map_or(".", |token| token.low.as_str())
    }

    fn before(&self) -> &str {
        self.at.checked_sub(1).map_or(".", |at| self.tokens[at].low.as_str())
    }

    /// How far ahead the next moment is named in this stretch of the text,
    /// with no button's letter in the way.
    fn noun_ahead(&self) -> Option<usize> {
        (0..)
            .take_while(|&n| {
                !matches!(self.word(n), "," | ".") && self.letter_at(self.at + n).is_none()
            })
            .find(|&n| what(self.word(n)).is_some())
    }

    fn miss(&mut self, from: usize, to: usize) {
        self.unknown.extend(from..to);
    }

    /// The button a token names, telling A the button from "a" the article.
    fn letter_at(&self, at: usize) -> Option<u8> {
        let token = self.tokens.get(at)?;
        let mut chars = token.low.chars();
        let (Some(c @ 'a'..='h'), None) = (chars.next(), chars.next()) else { return None };
        let letter = c as u8 - b'a' + 1;
        if c != 'a' {
            return Some(letter);
        }
        let word = |n: usize| self.tokens.get(at + n).map_or(".", |token| token.low.as_str());
        let next = word(1);
        if token.raw == "a" {
            return follows_a_letter(next).then_some(letter);
        }
        let named = at.checked_sub(1).is_some_and(|b| {
            matches!(self.tokens[b].low.as_str(), "cue" | "hotcue" | "button" | "pad")
        });
        let article = matches!(next, "cue" | "hotcue" | "hot" | "loop" | "button" | "single" | "new")
            // "A 4 bar loop on each drop", but not "A 4 bars before the drop".
            || (number(next).is_some() && is_loop(word(3)));
        (named || !article).then_some(letter)
    }

    /// One button or several: "A", "A and H", "A, B and C", "A to D".
    fn letters(&mut self) -> Option<Vec<u8>> {
        let first = self.letter_at(self.at)?;
        let trailing = self.names_after();
        let mut letters = vec![first];
        self.at += 1;
        loop {
            // A comma and an "and" both, in "A, B, and C".
            let mut skip = 0;
            while matches!(self.word(skip), "," | "and" | "hot" | "cue" | "cues" | "hotcue") {
                skip += 1;
            }
            let range = matches!(self.word(0), "to" | "through" | "thru");
            if range {
                skip = 1;
            }
            if skip == 0 {
                break;
            }
            let Some(next) = self.letter_at(self.at + skip) else { break };
            if range {
                let last = *letters.last().unwrap_or(&next);
                match last <= next {
                    true => letters.extend(last + 1..=next),
                    false => letters.extend((next..last).rev()),
                }
            } else {
                // "…the drop on D, B on the break": B starts a new rule.
                if trailing && !matches!(self.word(skip + 1), "," | "and" | "." | "as" | "for") {
                    break;
                }
                letters.push(next);
            }
            self.at += skip + 1;
        }
        let mut seen = Vec::new();
        letters.retain(|letter| {
            let new = !seen.contains(letter);
            seen.push(*letter);
            new
        });
        Some(letters)
    }

    /// Whether the button here comes after what goes on it, as in "the main
    /// drop on D", rather than before it.
    fn names_after(&self) -> bool {
        let mut at = self.at;
        while at > 0
            && matches!(
                self.tokens[at - 1].low.as_str(),
                "hot"
                    | "cue"
                    | "cues"
                    | "hotcue"
                    | "hotcues"
                    | "button"
                    | "buttons"
                    | "pad"
                    | "the"
            )
        {
            at -= 1;
        }
        let said = !self.now.places.is_empty()
            || self.now.loops.is_some()
            || self.which.is_some()
            || self.each;
        said && at > 0
            && matches!(
                self.tokens[at - 1].low.as_str(),
                "on" | "to" | "at" | "as" | "is" | "under" | "be"
            )
    }

    fn separate(&mut self) {
        self.places_before = self.now.places.len();
        self.loops_before = self.now.loops.is_some();
        self.separated = true;
    }

    fn finish_statement(&mut self) {
        self.name_what_was_left();
        let now = std::mem::take(&mut self.now);
        if !now.places.is_empty() || now.loops.is_some() {
            self.done.push(now);
        } else if !now.letters.is_empty() {
            // A button and nothing for it is a rule that says nothing, and
            // one that has gone wrong somewhere in what it said next.
            let named = |token: &Token| {
                token.low.len() == 1
                    && now.letters.contains(&token.low.as_bytes()[0].wrapping_sub(b'a' - 1))
            };
            if let Some(at) =
                (0..self.at.min(self.tokens.len())).rev().find(|&at| named(&self.tokens[at]))
            {
                self.miss(at, at + 1);
            }
        }
        self.places_before = 0;
        self.loops_before = false;
        self.closed = false;
    }

    /// "A should go to the first": the first of whatever was last named.
    fn name_what_was_left(&mut self) {
        if self.which.is_some() || self.longest {
            let noun = self.noun;
            self.name(noun, false);
        }
        self.each = false;
        self.main = false;
        self.offset = 0;
    }

    fn name(&mut self, what: What, plural: bool) {
        let which = if let Some(which) = self.which.take() {
            which
        } else if std::mem::take(&mut self.longest) {
            Which::Longest
        } else if self.each || plural || matches!(what, What::Every(_)) {
            Which::Each
        } else if matches!(what, What::Hook | What::Section(Kind::Chorus | Kind::Down)) {
            Which::Main
        } else {
            Which::Nth(1)
        };
        self.longest = false;
        self.each = false;
        self.main = false;
        let place = Place { what, which, offset: std::mem::take(&mut self.offset) };
        self.noun = what;
        self.last = Some(place);

        // Whether this is more of the same rule or the start of another.
        let another = self.separated
            && !self.now.places.is_empty()
            && !self.now.either
            && (self.closed
                || (!self.now.letters.is_empty()
                    && which == Which::Each
                    && (self.now.letters.len() == 1 || self.before_the_break() == ",")));
        if another {
            self.finish_statement();
        }
        self.separated = false;
        self.now.places.push(place);
    }

    /// The last comma or "and" before here.
    fn before_the_break(&self) -> &str {
        self.tokens[..self.at.min(self.tokens.len())]
            .iter()
            .rev()
            .map(|token| token.low.as_str())
            .find(|word| matches!(*word, "," | "and"))
            .unwrap_or(",")
    }

    fn take_letters(&mut self) -> bool {
        if self.letter_at(self.at).is_none() {
            return false;
        }
        let trailing = self.names_after();
        let looping = is_loop(self.before()) && self.now.places.len() == self.places_before;
        self.name_what_was_left();
        self.not = None;
        let Some(letters) = self.letters() else { return false };
        if trailing {
            if self.closed || !self.now.letters.is_empty() {
                // The places since the last comma are this button's.
                let places =
                    self.now.places.split_off(self.places_before.min(self.now.places.len()));
                let loops = if self.loops_before { None } else { self.now.loops.take() };
                self.finish_statement();
                self.now = Statement { places, loops, ..Statement::default() };
            }
            self.now.letters = letters;
            self.closed = true;
        } else {
            // "Loop A and H for 2 bars": the loop is theirs.
            let loops = if looping { self.now.loops.take() } else { None };
            self.finish_statement();
            self.now.letters = letters;
            self.now.loops = loops;
        }
        self.separated = false;
        true
    }

    /// "8 bars before", "2 bar loop", "every 16 bars", "the first four".
    fn take_number(&mut self) -> bool {
        let Some(n) = number(self.word(0)) else { return false };
        let Some(unit) = is_unit(self.word(1)) else {
            match self.which {
                Some(Which::Nth(1)) if n > 1 => self.which = Some(Which::First(n)),
                Some(Which::FromEnd(1)) if n > 1 => self.which = Some(Which::Last(n)),
                // One a place is what a cue is, and eight is all there are.
                _ if n == 1 || n == HOT_CUES => {}
                _ => self.miss(self.at, self.at + 1),
            }
            self.at += 1;
            return true;
        };
        let beats = n as u32 * unit;
        let long = usize::from(self.word(2) == "long");
        let next = self.word(2 + long).to_string();
        if is_loop(&next) {
            self.set_loop(Some(beats));
            self.at += 3 + long;
        } else if matches!(next.as_str(), "before" | "ahead" | "prior") {
            self.offset = -(beats as i32);
            self.at += 3;
        } else if matches!(next.as_str(), "after" | "into" | "past") {
            self.offset = beats as i32;
            self.at += 3;
        } else if self.each {
            self.name(What::Every(beats), true);
            self.at += 2;
            // "Every 8 bar phrase" is every 8 bars.
            if matches!(self.word(0), "phrase" | "phrases" | "section") {
                self.at += 1;
            }
        } else if self.now.loops.is_some() || self.loop_ahead() {
            // "H loops the first two bars of the last phrase". The last two
            // bars of one are nowhere a rule can put a cue, so that is said.
            match self.which.take() {
                None | Some(Which::Nth(1)) => {}
                Some(_) => self.miss(self.at - 1, self.at + 2),
            }
            self.now.loops = Some(beats);
            self.at += 2 + long;
        } else {
            self.miss(self.at, self.at + 2);
            self.at += 2;
        }
        true
    }

    fn loop_ahead(&self) -> bool {
        (0..).map(|n| self.word(n)).take_while(|word| !matches!(*word, "," | ".")).any(is_loop)
    }

    fn set_loop(&mut self, beats: Option<u32>) {
        if self.not.is_some() {
            return;
        }
        // "Make every cue a loop" is about the cues, not about a place.
        self.each = false;
        if self.closed && self.separated {
            self.finish_statement();
        }
        self.now.loops = beats.or(self.now.loops).or(Some((LOOP_BARS * BEATS_PER_BAR) as u32));
    }

    /// "After any intro", "before the outro".
    fn take_bound(&mut self) -> bool {
        let side = self.word(0).to_string();
        let edge = match side.as_str() {
            "after" => Kind::Intro,
            "before" => Kind::Outro,
            _ => return false,
        };
        let from = self.at;
        let Some(ahead) = self.noun_ahead().filter(|&n| n <= 4) else {
            self.miss(from, from + 1);
            self.at += 1;
            return true;
        };
        let plain = (1..ahead).all(|n| says_nothing(self.word(n)));
        match what(self.word(ahead)) {
            Some((What::Section(kind), _)) if kind == edge && plain => self.leave_out(kind),
            _ => self.miss(from, from + ahead + 1),
        }
        self.at += ahead + 1;
        true
    }

    fn leave_out(&mut self, kind: Kind) {
        if !self.without.contains(&kind) {
            self.without.push(kind);
        }
    }

    fn step(&mut self) {
        let word = self.word(0).to_string();
        match word.as_str() {
            "." => {
                self.end_not();
                self.finish_statement();
                self.separated = true;
                self.at += 1;
                return;
            }
            "," => {
                self.name_what_was_left();
                self.separate();
                self.at += 1;
                // "Not the intro, the outro or the breaks" is one list.
                let skip =
                    (0..).take_while(|&n| matches!(self.word(n), "the" | "any" | "or" | "and"));
                if what(self.word(skip.count())).is_none() {
                    self.end_not();
                }
                return;
            }
            _ => {}
        }
        if self.take_letters() || self.take_number() {
            return;
        }
        if self.not.is_none() && self.take_bound() {
            return;
        }
        let from = self.at;
        self.at += 1;

        if let Some(n) = ordinal(&word) {
            // "Second last", "second to last".
            let skip = usize::from(self.word(0) == "to");
            if matches!(self.word(skip), "last" | "final") {
                self.at += skip + 1;
                self.which = Some(Which::FromEnd(n));
            } else if matches!(self.word(0), "beat" | "bar" | "downbeat") {
                // A cue on a section is on its first beat already.
                self.at += 1;
                if n != 1 {
                    self.miss(from, self.at);
                } else if self.start_of_the_track() {
                    self.name(What::Start, false);
                }
            } else {
                self.which = Some(Which::Nth(n));
            }
            return;
        }
        match word.as_str() {
            "and" | "then" | "but" | "plus" => {
                if let Some(which) = self.which {
                    // "The first and last phrases" names them at the end.
                    let noun = self
                        .noun_ahead()
                        .and_then(|n| what(self.word(n)))
                        .map_or(self.noun, |(noun, _)| noun);
                    self.which = Some(which);
                    self.name(noun, false);
                }
                self.separate();
            }
            "or" | "otherwise" | "else" | "failing" => {
                if self.not.is_none() {
                    self.name_what_was_left();
                    self.now.either = true;
                }
                if word == "failing" && self.word(0) == "that" {
                    self.at += 1;
                }
            }
            "last" | "final" => {
                // "Last but one".
                if self.word(0) == "but" && self.word(1) == "one" {
                    self.at += 2;
                    self.which = Some(Which::FromEnd(2));
                } else {
                    self.which = Some(Which::FromEnd(1));
                }
            }
            "penultimate" => self.which = Some(Which::FromEnd(2)),
            "each" | "every" | "all" => self.each = true,
            "main" | "biggest" | "big" => {
                let fits =
                    self.noun_ahead().and_then(|n| what(self.word(n))).is_some_and(|(noun, _)| {
                        matches!(noun, What::Hook | What::Section(Kind::Chorus | Kind::Down))
                    });
                match fits && self.which.is_none() {
                    true => self.main = true,
                    false => self.miss(from, self.at),
                }
            }
            "longest" => match self.which {
                None => self.longest = true,
                Some(_) => self.miss(from, self.at),
            },
            "if" if self.none_there() => {
                self.name_what_was_left();
                self.now.either = true;
            }
            "both" => self.take_both(from),
            // "8 bars before it".
            "it" if self.offset != 0 => {
                if let Some(place) = self.last {
                    self.which = Some(place.which);
                    self.offset += place.offset;
                    self.name(place.what, false);
                }
            }
            "everything" | "anything" if self.left_empty() => {}
            // "Every other phrase" is every second one, which nothing here does.
            "other" if matches!(self.before_this(from), "each" | "every") => {
                self.miss(from, self.at)
            }
            "rest" | "remaining" | "remainder" | "others" | "other" | "everything" => {
                if word == "everything" && self.word(0) == "else" {
                    self.at += 1;
                }
                // "B to G on the rest" is still waiting for its place.
                if !self.now.places.is_empty() || self.now.loops.is_some() {
                    self.finish_statement();
                }
                self.each = true;
                if self.noun_ahead().is_none() && !self.loop_ahead() {
                    let noun = self.noun;
                    self.name(noun, true);
                }
            }
            "skip" | "skipping" | "ignore" | "ignoring" | "except" | "excluding" | "exclude"
            | "without" | "avoid" | "not" | "never" | "no" | "dont" | "nothing" | "leave"
            | "leaving" => {
                if matches!(word.as_str(), "leave" | "leaving") && self.word(0) == "out" {
                    self.at += 1;
                }
                self.not = Some(from);
            }
            "inwards" | "inward" => self.order = Order::Inwards,
            "outside" if self.word(0) == "in" => {
                self.at += 1;
                self.order = Order::Inwards;
            }
            "ends"
                if self.before() != "."
                    && self.tokens[..from].last().is_some_and(|t| t.low == "both") =>
            {
                self.order = Order::Inwards
            }
            "order" | "chronologically" | "sequence" => self.order = Order::InTime,
            "evenly" | "spread" => self.order = Order::Spread,
            // "Ending before any outro", and nothing else: where something
            // ends is nowhere a cue goes.
            "ending" | "ends" | "end" | "stopping" | "stop" if self.word(0) == "before" => {}
            // "Starting at the first drop" says where the rest begin, and only
            // the intro and the outro can be left out that way.
            "start" | "starting" | "begin" | "beginning"
                if matches!(self.word(0), "at" | "from" | "with") =>
            {
                let to = self.noun_ahead().map_or(self.at, |n| self.at + n + 1);
                self.miss(from, to);
                self.at = to;
            }
            "start" | "beginning" | "top" if self.start_of_the_track() => {
                self.name(What::Start, false);
                self.which = None;
            }
            _ if is_loop(&word) => self.set_loop(None),
            _ if what(&word).is_some() => self.take_noun(&word),
            _ if says_nothing(&word) => {}
            _ => self.miss(from, self.at),
        }
    }

    fn before_this(&self, at: usize) -> &str {
        at.checked_sub(1).map_or(".", |at| self.tokens[at].low.as_str())
    }

    /// "If there isn't one": what comes next is a second choice. Any other
    /// "if" is a condition, and nothing here can keep one.
    fn none_there(&mut self) -> bool {
        let no = |word: &str| matches!(word, "isnt" | "arent" | "no" | "not" | "none");
        let Some(n) = (0..4).find(|&n| no(self.word(n))) else { return false };
        if !(0..n).all(|n| matches!(self.word(n), "there" | "theres" | "is" | "are" | "it")) {
            return false;
        }
        self.at += n + 1;
        while matches!(self.word(0), "one" | "any" | "there" | "a" | "an") {
            self.at += 1;
        }
        // "If there is no drop" names what is missing, which is what the
        // choice before it was.
        if what(self.word(0)).is_some() {
            self.at += 1;
        }
        self.separate();
        true
    }

    /// "Leave everything else empty", which is what happens anyway.
    fn left_empty(&mut self) -> bool {
        let skip = usize::from(self.word(0) == "else");
        if !matches!(self.word(skip), "empty" | "blank") {
            return false;
        }
        self.at += skip + 1;
        self.not = None;
        true
    }

    /// "…A on the intro, H on the outro, both as loops".
    fn take_both(&mut self, from: usize) {
        if matches!(self.word(0), "side" | "sides" | "end" | "ends") || self.now.letters.len() == 2
        {
            return;
        }
        self.name_what_was_left();
        let one = |statement: &Statement| match statement.letters[..] {
            [letter] => Some(letter),
            _ => None,
        };
        match self.done.last().and_then(one).zip(one(&self.now)) {
            Some((first, second)) if !self.now.places.is_empty() => {
                self.finish_statement();
                self.now.letters = vec![first, second];
            }
            _ => self.miss(from, from + 1),
        }
    }

    /// "…of the track", with nothing in the track named after it.
    fn start_of_the_track(&mut self) -> bool {
        let track = |word: &str| matches!(word, "track" | "song" | "record" | "tune");
        let ahead = match (self.word(0), self.word(1), self.word(2)) {
            ("of", "the", last) if track(last) => 3,
            ("of", last, _) if track(last) => 2,
            _ => return false,
        };
        if what(self.word(ahead)).is_some() {
            return false;
        }
        self.at += ahead;
        true
    }

    fn take_noun(&mut self, word: &str) {
        let Some((mut noun, mut plural)) = what(word) else { return };
        // "Vocal line", "instrumental section", "vocal hook": one moment
        // said with two words.
        while let Some((next, many)) = what(self.word(0)) {
            match next {
                What::Phrase | What::Sung => {}
                What::Section(Kind::Down) if noun == What::Instrumental => {}
                What::Hook if noun == What::Sung => noun = What::Hook,
                _ => break,
            }
            plural |= many;
            self.at += 1;
        }
        if self.word(0) == "stretch" {
            self.at += 1;
        }
        let Some(not) = self.not else {
            self.name(noun, plural);
            return;
        };
        match noun {
            What::Section(kind) if self.which.is_none() && !self.longest && !self.main => {
                self.leave_out(kind);
            }
            _ => {
                self.which = None;
                self.longest = false;
                self.miss(not, self.at);
            }
        }
        self.each = false;
        self.main = false;
        // Something was left out, so the "not" has been answered.
        self.not = Some(usize::MAX);
    }

    /// A "not" that turned out to be about nothing Booth can leave out.
    fn end_not(&mut self) {
        if let Some(at) = self.not.take().filter(|&at| at != usize::MAX) {
            self.miss(at, self.at.saturating_sub(1).max(at + 1));
        }
    }

    fn reading(mut self) -> Reading {
        self.unknown.sort_unstable();
        self.unknown.dedup();
        let stop = |at: usize| matches!(self.tokens[at].low.as_str(), "," | ".");
        self.unknown.retain(|&at| at < self.tokens.len() && !stop(at));
        let say = |range: &[usize]| {
            range.iter().map(|&at| self.tokens[at].raw.as_str()).collect::<Vec<_>>().join(" ")
        };
        let mut missed: Vec<Missed> = Vec::new();
        // One entry for each stretch of the text with something missed in it.
        let mut from = 0;
        for to in 0..self.tokens.len() {
            if !stop(to) {
                continue;
            }
            let words: Vec<usize> =
                self.unknown.iter().copied().filter(|at| (from..to).contains(at)).collect();
            if !words.is_empty() {
                let all: Vec<usize> = (from..to).collect();
                missed.push(Missed { words: say(&words), within: say(&all) });
            }
            from = to + 1;
        }
        Reading {
            rules: Rules { statements: self.done, order: self.order, without: self.without },
            missed,
        }
    }
}

// ------------------------------------------------------------- saying back

fn long(beats: u32) -> String {
    let bar = BEATS_PER_BAR as u32;
    let (n, unit) = if beats % bar == 0 { (beats / bar, "bar") } else { (beats, "beat") };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

fn nth(n: usize) -> String {
    const WORDS: [&str; 8] =
        ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth"];
    WORDS.get(n - 1).map_or_else(|| format!("number {n}"), |word| word.to_string())
}

impl Place {
    fn said(&self) -> String {
        let (one, many) = match self.what {
            What::Phrase => ("phrase", "phrases"),
            What::Section(Kind::Intro) => ("intro", "intros"),
            What::Section(Kind::Up) => ("build", "builds"),
            What::Section(Kind::Down) => ("break", "breaks"),
            What::Section(Kind::Chorus) => ("drop", "drops"),
            What::Section(Kind::Outro) => ("outro", "outros"),
            What::Section(Kind::Verse) => ("verse", "verses"),
            What::Hook => ("time the hook is sung", "times the hook is sung"),
            What::Sung => ("sung line", "sung lines"),
            What::Instrumental => ("instrumental stretch", "instrumental stretches"),
            What::Start => ("start of the track", ""),
            What::Every(_) => ("", ""),
        };
        let place = match (self.what, self.which) {
            (What::Every(beats), _) => format!("every {}", long(beats)),
            (What::Start, _) => "the start of the track".to_string(),
            (What::Instrumental, _) => "the longest instrumental stretch".to_string(),
            (What::Hook, Which::Main) => "the hook, where it lands best".to_string(),
            (What::Section(Kind::Intro | Kind::Outro), Which::Nth(1)) => format!("the {one}"),
            (_, Which::Each) => format!("each {one}"),
            (_, Which::Nth(n)) => format!("the {} {one}", nth(n)),
            (_, Which::FromEnd(1)) => format!("the last {one}"),
            (_, Which::FromEnd(n)) => format!("the {} last {one}", nth(n)),
            (_, Which::First(n)) => format!("the first {n} {many}"),
            (_, Which::Last(n)) => format!("the last {n} {many}"),
            (_, Which::Main) => format!("the main {one}"),
            (_, Which::Longest) => format!("the longest {one}"),
        };
        match self.offset {
            0 => place,
            before @ ..0 => format!("{} before {place}", long(before.unsigned_abs())),
            after => format!("{} after the start of {place}", long(after.unsigned_abs())),
        }
    }
}

fn listed(items: &[String], with: &str) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} {with} {last}", most.join(", ")),
    }
}

fn named(letters: &[u8]) -> String {
    let names: Vec<String> =
        letters.iter().map(|&l| char::from(b'A' + l - 1).to_string()).collect();
    listed(&names, "and")
}

impl Rules {
    /// Whether these would ever put a cue anywhere.
    pub fn is_empty(&self) -> bool {
        self.statements.iter().all(|statement| statement.places.is_empty())
    }

    /// The rules back in Booth's own words, one to a line, for checking
    /// against what was meant.
    pub fn said(&self) -> Vec<String> {
        let order = match self.order {
            Order::InTime => "earliest first",
            Order::Inwards => "from both ends inwards",
            Order::Spread => "spread over the record",
        };
        let mut out = Vec::new();
        // The buttons with a letter first, which is the order they are placed.
        let (named_ones, left): (Vec<&Statement>, Vec<&Statement>) =
            self.statements.iter().partition(|statement| !statement.letters.is_empty());
        let lettered = named_ones.iter().any(|statement| !statement.places.is_empty());
        let looped = named_ones.iter().any(|statement| statement.loops.is_some());
        for statement in named_ones.into_iter().chain(left) {
            let places: Vec<String> = statement.places.iter().map(Place::said).collect();
            let loops = statement.loops.map(|beats| format!("loops {}", long(beats)));
            let whose = match statement.letters.is_empty() {
                false => named(&statement.letters),
                true if places.is_empty() && looped => "Every other hot cue".to_string(),
                true if places.is_empty() => "Every hot cue".to_string(),
                true if lettered => "The buttons left over".to_string(),
                true => "A to H".to_string(),
            };
            if places.is_empty() {
                out.extend(loops.map(|loops| format!("{whose}: {loops}")));
                continue;
            }
            let mut said = match statement.paired() {
                true => {
                    let pairs = statement.letters.iter().zip(&places);
                    let pairs: Vec<String> =
                        pairs.map(|(&l, p)| format!("{}: {p}", named(&[l]))).collect();
                    pairs.join("; ")
                }
                false if statement.letters.len() == 1 || statement.either => {
                    format!("{whose}: {}", places.join(", or failing that "))
                }
                false => format!("{whose}: {}, {order}", listed(&places, "and")),
            };
            if let Some(loops) = loops {
                said.push_str(&format!("; {loops}"));
            }
            out.push(said);
        }
        if !self.without.is_empty() {
            let kinds: Vec<String> = self
                .without
                .iter()
                .map(|kind| match kind {
                    Kind::Intro => "the intro".to_string(),
                    Kind::Outro => "the outro".to_string(),
                    kind => format!("any {}", kind.label()),
                })
                .collect();
            out.push(format!("Nothing goes in {}", listed(&kinds, "or")));
        }
        out
    }
}

// ------------------------------------------------------------- carrying out

/// A place on this record a button could go.
#[derive(Clone, Debug)]
struct Spot {
    at: u32,
    reason: Option<Reason>,
    label: String,
}

impl Statement {
    /// Whether each button has a place of its own, so that one the record
    /// hasn't got leaves its button empty rather than moving the rest along.
    fn paired(&self) -> bool {
        !self.either
            && self.letters.len() > 1
            && self.letters.len() == self.places.len()
            && self.places.iter().all(|place| place.which != Which::Each)
    }
}

/// What the rules are carried out on.
struct Record<'a> {
    grid: &'a [u32],
    start: u32,
    candidates: Vec<Candidate>,
    /// The phrases: when each starts, and what it is.
    phrases: Vec<(u32, Kind)>,
    from: u32,
    until: u32,
    without: Vec<Kind>,
}

impl Record<'_> {
    fn allows(&self, what: What, at: u32) -> bool {
        // A rule that names the intro means it, whatever another leaves out.
        if let What::Section(kind) = what {
            if self.without.contains(&kind) {
                return true;
            }
        }
        let inside = self.kind_at(at).is_some_and(|kind| {
            !matches!(kind, Kind::Intro | Kind::Outro) && self.without.contains(&kind)
        });
        (self.from..self.until).contains(&at) && !inside
    }

    fn kind_at(&self, at: u32) -> Option<Kind> {
        self.phrases.iter().rev().find(|(from, _)| *from <= at).map(|(_, kind)| *kind)
    }

    /// The beat a moment is on, or the first after it.
    fn beat(&self, at: u32) -> usize {
        self.grid.partition_point(|&beat| beat.saturating_add(TOGETHER_MS / 2) <= at)
    }

    /// Every spot a place could mean, in time order.
    fn spots(&self, place: &Place) -> Vec<Spot> {
        let of = |candidate: &Candidate| Spot {
            at: candidate.time_ms,
            reason: Some(candidate.reason),
            label: candidate.comment(),
        };
        let found: Vec<&Candidate> = self
            .candidates
            .iter()
            .filter(|candidate| match place.what {
                What::Phrase => is_a_phrase(candidate),
                What::Section(kind) => candidate.reason == Reason::Section(kind),
                What::Hook => !candidate.reason.is_section() && candidate.line == Some(0),
                What::Sung => {
                    !candidate.reason.is_section() && candidate.reason != Reason::Instrumental
                }
                What::Instrumental => candidate.reason == Reason::Instrumental,
                What::Start | What::Every(_) => false,
            })
            .filter(|candidate| self.allows(place.what, candidate.time_ms))
            .collect();
        let mut spots: Vec<Spot> = match place.what {
            What::Start => {
                vec![Spot { at: self.start, reason: None, label: "start".into() }]
            }
            What::Every(beats) => (self.beat(self.from.max(self.start))..self.grid.len())
                .step_by(beats.max(1) as usize)
                .map(|beat| self.grid[beat])
                .filter(|&at| self.allows(place.what, at))
                .map(|at| {
                    let kind = self.kind_at(at);
                    Spot {
                        at,
                        reason: kind.map(Reason::Section),
                        label: kind.map_or("cue", Kind::label).to_string(),
                    }
                })
                .collect(),
            _ => match place.which {
                Which::Main => found
                    .iter()
                    // The hook's own button is on the airing that places best;
                    // where that one is left out, the first that isn't.
                    .find(|c| c.main || (place.what == What::Hook && !c.memory_only))
                    .or(found.first().filter(|_| place.what == What::Hook))
                    .map(|c| of(c))
                    .into_iter()
                    .collect(),
                Which::Longest => found
                    .iter()
                    .max_by_key(|c| (c.bars, std::cmp::Reverse(c.time_ms)))
                    .map(|c| of(c))
                    .into_iter()
                    .collect(),
                _ => found.iter().map(|c| of(c)).collect(),
            },
        };
        spots.dedup_by(|b, a| b.at.abs_diff(a.at) < TOGETHER_MS);
        let all = spots.len();
        let range = match place.which {
            Which::Each | Which::Main | Which::Longest => 0..all,
            Which::Nth(n) => (n - 1).min(all)..n.min(all),
            Which::FromEnd(n) if n <= all => all - n..all - n + 1,
            Which::FromEnd(_) => 0..0,
            Which::First(n) => 0..n.min(all),
            Which::Last(n) => all.saturating_sub(n)..all,
        };
        let mut spots = spots[range].to_vec();
        if place.offset != 0 {
            spots.retain_mut(|spot| {
                let beat = self.beat(spot.at).checked_add_signed(place.offset as isize);
                let Some(&at) = beat.and_then(|beat| self.grid.get(beat)) else { return false };
                let side = if place.offset < 0 { "before" } else { "after" };
                spot.label = format!("{} {side} {}", long(place.offset.unsigned_abs()), spot.label);
                spot.at = at;
                true
            });
        }
        spots
    }
}

/// Rule 8.5.3: a section the phrase analysis found, of two bars or more.
fn is_a_phrase(candidate: &Candidate) -> bool {
    candidate.reason.is_section()
        && !candidate.found_by_energy
        && candidate.bars.is_none_or(|bars| usize::from(bars) >= LOOP_BARS)
}

/// Which spot each button takes, by the order they are dealt in.
fn deal(order: Order, letters: &[u8], spots: Vec<Spot>) -> Vec<(u8, Spot)> {
    let (n, m) = (letters.len(), spots.len());
    if n == 0 || m == 0 {
        return Vec::new();
    }
    match order {
        Order::Inwards => {
            let mut spots: std::collections::VecDeque<Spot> = spots.into();
            let mut letters: std::collections::VecDeque<u8> = letters.iter().copied().collect();
            let mut out = Vec::new();
            while let Some(pair) = letters.pop_front().zip(spots.pop_front()) {
                out.push(pair);
                out.extend(letters.pop_back().zip(spots.pop_back()));
            }
            out
        }
        Order::Spread if m > n => letters
            .iter()
            .enumerate()
            .map(|(i, &letter)| (letter, spots[i * (m - 1) / (n - 1).max(1)].clone()))
            .collect(),
        _ => letters.iter().copied().zip(spots).collect(),
    }
}

impl Rules {
    /// Where these put the hot cues on a record, in time order.
    ///
    /// `grid` is every beat from the first downbeat, `start` the memory cue a
    /// player parks on, and `candidates` every moment found in the record, as
    /// [`super::cues::assemble`] takes them. With no beats there are no cues:
    /// rule 9.4.
    pub fn place(&self, start: u32, grid: &[u32], candidates: &[Candidate]) -> Vec<Cue> {
        if grid.is_empty() {
            return Vec::new();
        }
        let mut candidates = candidates.to_vec();
        mark_the_main_ones(&mut candidates, grid, &super::energy::Shape::default());
        candidates.sort_by_key(|candidate| candidate.time_ms);
        let phrases: Vec<(u32, Kind)> = candidates
            .iter()
            .filter(|candidate| is_a_phrase(candidate))
            .filter_map(|candidate| match candidate.reason {
                Reason::Section(kind) => Some((candidate.time_ms, kind)),
                _ => None,
            })
            .collect();
        // The intro and the outro are what the record opens and ends on. One
        // named in the middle of it is a phrase like any other: 11.22.
        let from = match self.without.contains(&Kind::Intro) {
            true => phrases.iter().find(|(_, kind)| *kind != Kind::Intro).map_or(0, |(at, _)| *at),
            false => 0,
        };
        let until = match self.without.contains(&Kind::Outro) {
            true => {
                let outros = phrases.iter().rev().take_while(|(_, kind)| *kind == Kind::Outro);
                outros.last().map_or(u32::MAX, |(at, _)| *at)
            }
            false => u32::MAX,
        };
        let record =
            Record { grid, start, candidates, phrases, from, until, without: self.without.clone() };

        let loop_of = |letter: u8, statement: &Statement| {
            let said = |whose: &dyn Fn(&Statement) -> bool| {
                self.statements
                    .iter()
                    .find(|s| s.places.is_empty() && whose(s))
                    .and_then(|s| s.loops)
            };
            said(&|s| s.letters.contains(&letter))
                .or(statement.loops)
                .or_else(|| said(&|s| s.letters.is_empty()))
        };
        let mut placed: Vec<(u8, Spot, Option<u32>)> = Vec::new();
        // The buttons named first, whatever order they were said in: a
        // leftover is what is left once they have theirs.
        let (named, left): (Vec<&Statement>, Vec<&Statement>) =
            self.statements.iter().partition(|statement| !statement.letters.is_empty());
        for statement in named.into_iter().chain(left) {
            let empty = |placed: &[(u8, Spot, Option<u32>)], letter: u8| {
                placed.iter().all(|(taken, _, _)| *taken != letter)
            };
            // One moment is one button, except that a jump to it and a loop
            // on it are two things to do with it.
            let free = |placed: &[(u8, Spot, Option<u32>)], spot: &Spot, looping: bool| {
                placed.iter().all(|(_, other, loops)| {
                    other.at.abs_diff(spot.at) >= TOGETHER_MS || loops.is_some() != looping
                })
            };
            let untouched = |placed: &[(u8, Spot, Option<u32>)], spot: &Spot| {
                placed.iter().all(|(_, other, _)| other.at.abs_diff(spot.at) >= TOGETHER_MS)
            };
            if statement.paired() || statement.letters.len() == 1 {
                for (i, &letter) in statement.letters.iter().enumerate() {
                    if !empty(&placed, letter) {
                        continue;
                    }
                    let loops = loop_of(letter, statement);
                    let places = match statement.paired() {
                        true => &statement.places[i..=i],
                        false => &statement.places[..],
                    };
                    let spot = places
                        .iter()
                        .flat_map(|place| record.spots(place))
                        .find(|spot| free(&placed, spot, loops.is_some()));
                    placed.extend(spot.map(|spot| (letter, spot, loops)));
                }
                continue;
            }
            let letters: Vec<u8> = match statement.letters.is_empty() {
                true => (1..=HOT_CUES as u8).collect(),
                false => statement.letters.clone(),
            };
            let letters: Vec<u8> = letters.into_iter().filter(|&l| empty(&placed, l)).collect();
            let mut spots: Vec<Spot> =
                statement.places.iter().flat_map(|place| record.spots(place)).collect();
            if !statement.either {
                spots.sort_by_key(|spot| spot.at);
                spots.dedup_by(|b, a| b.at.abs_diff(a.at) < TOGETHER_MS);
            }
            spots.retain(|spot| untouched(&placed, spot));
            for (letter, spot) in deal(self.order, &letters, spots) {
                placed.push((letter, spot, loop_of(letter, statement)));
            }
        }

        placed.sort_by_key(|(letter, spot, _)| (spot.at, *letter));
        placed
            .into_iter()
            .map(|(letter, spot, loops)| {
                // A loop that would run off the end of the grid is still a
                // place worth jumping to.
                let looped = loops.and_then(|beats| {
                    Some((beats, *grid.get(record.beat(spot.at) + beats as usize)?))
                });
                let label = match looped {
                    Some(_) => format!("{} loop", capital(&spot.label)),
                    None => spot.label,
                };
                let mut cue = Cue::hot(letter, spot.at).with_comment(&label);
                if let Some(color) = spot.reason.map(Reason::color) {
                    cue = cue.with_color(color.r, color.g, color.b);
                }
                if let Some((beats, end)) = looped {
                    cue = cue.looping(end);
                    cue.loop_beats = u16::try_from(beats).ok().map(|beats| (beats, 1));
                }
                cue
            })
            .collect()
    }
}

fn capital(said: &str) -> String {
    let mut chars = said.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::CueKind;

    /// The ruleset as the owner asked for it, word for word.
    const ASKED: &str = "put one hotcue at the start of each song phrase starting after any intro \
                         and ending before any outro, A should go to the first, H to the last and \
                         work inwards from both sides, A and H are 2 bar loops";

    /// 120 BPM: a bar is two seconds.
    fn grid(bars: usize) -> Vec<u32> {
        (0..bars * 4).map(|beat| beat as u32 * 500).collect()
    }

    const BAR: u32 = 2_000;

    /// Sections of eight bars, one after another.
    fn arranged(kinds: &[Kind]) -> (Vec<u32>, Vec<Candidate>) {
        let candidates = kinds.iter().enumerate().map(|(i, &kind)| Candidate {
            bars: Some(8),
            ..Candidate::new(i as u32 * 8 * BAR, Reason::Section(kind))
        });
        (grid(kinds.len() * 8), candidates.collect())
    }

    /// Each button with the eight-bar section it is on, counting from 0.
    fn on(text: &str, kinds: &[Kind]) -> String {
        let (grid, candidates) = arranged(kinds);
        let mut cues = read(text).rules.place(0, &grid, &candidates);
        cues.sort_by_key(|cue| cue.hot_cue);
        let said = cues.iter().map(|cue| {
            let bar = cue.time_ms / BAR;
            let at = match bar % 8 {
                0 => format!("{}", bar / 8),
                _ => format!("bar{bar}"),
            };
            let looped = match cue.kind {
                CueKind::Loop { end_ms } => format!("~{}", (end_ms - cue.time_ms) / BAR),
                CueKind::Point => String::new(),
            };
            format!("{}{at}{looped}", char::from(b'A' + cue.hot_cue - 1))
        });
        said.collect::<Vec<_>>().join(" ")
    }

    use Kind::{Chorus as Drop, Down as Break, Intro, Outro, Up as Build};

    fn understood(text: &str) -> Vec<String> {
        let reading = read(text);
        assert_eq!(reading.missed, [], "{text}");
        reading.rules.said()
    }

    #[test]
    fn the_ruleset_as_it_was_asked_for_is_understood_whole() {
        assert_eq!(
            understood(ASKED),
            [
                "A: the first phrase",
                "H: the last phrase",
                "A and H: loops 2 bars",
                "The buttons left over: each phrase, from both ends inwards",
                "Nothing goes in the intro or the outro",
            ]
        );
        assert_eq!(read(BUILT_IN[0].1).rules, read(ASKED).rules, "and is the one that ships");
    }

    #[test]
    fn phrases_go_on_the_buttons_from_both_ends_with_the_intro_and_outro_left_out() {
        let ten = [Intro, Build, Drop, Break, Build, Drop, Break, Build, Drop, Outro];
        assert_eq!(on(ASKED, &ten), "A1~2 B2 C3 D4 E5 F6 G7 H8~2");
        // Fewer phrases than buttons leaves the middle ones empty.
        assert_eq!(on(ASKED, &[Intro, Build, Drop, Break, Drop, Outro]), "A1~2 B2 G3 H4~2");
        // More leaves out the phrases in the middle of the record.
        let mut long = vec![Intro];
        long.extend([Build, Drop, Break, Drop, Break].repeat(2));
        long.push(Outro);
        assert_eq!(on(ASKED, &long), "A1~2 B2 C3 D4 E7 F8 G9 H10~2");
    }

    #[test]
    fn a_record_with_one_phrase_has_one_button_and_not_two_on_the_same_place() {
        assert_eq!(on(ASKED, &[Intro, Drop, Outro]), "A1~2");
        assert_eq!(on(ASKED, &[Intro, Outro]), "");
    }

    #[test]
    fn a_record_with_no_intro_or_outro_starts_on_its_first_phrase_and_ends_on_its_last() {
        assert_eq!(on(ASKED, &[Drop, Break, Drop]), "A0~2 B1 H2~2");
    }

    #[test]
    fn every_ruleset_that_ships_is_understood_whole() {
        for (name, text) in BUILT_IN {
            let reading = read(text);
            assert_eq!(reading.missed, [], "{name}");
            assert!(!reading.rules.is_empty(), "{name}");
        }
        let ten = [Intro, Build, Drop, Break, Build, Drop, Break, Build, Drop, Outro];
        assert_eq!(on(BUILT_IN[1].1, &ten), "A1 B2 C3 D4 E5 F6 G7 H8");
    }

    #[test]
    fn a_button_can_be_named_before_its_place_or_after_it() {
        let song = [Intro, Build, Drop, Break, Build, Drop, Outro];
        let want = "A2 B3 C5";
        for text in [
            "A on the first drop, B on the first break, C on the second drop",
            "Put the first drop on A, the first break on B and the second drop on C.",
            "A: first drop\nB: first break\nC: second drop",
            "hot cue a goes on the first drop. hot cue b goes on the first break. c is the 2nd drop",
            "A, B and C on the first drop, the first break and the second drop",
        ] {
            assert!(!understood(text).is_empty());
            assert_eq!(on(text, &song), want, "{text}");
        }
    }

    #[test]
    fn a_button_whose_place_the_record_lacks_is_left_empty_rather_than_given_the_next() {
        let text = "A, B and C on the first drop, the first break and the second drop";
        assert_eq!(on(text, &[Intro, Drop, Build, Drop, Outro]), "A1 C3");
    }

    #[test]
    fn a_range_of_buttons_is_dealt_out_in_time() {
        let song = [Intro, Drop, Break, Drop, Break, Drop, Outro];
        assert_eq!(on("A to C on each drop, E-F on the breaks", &song), "A1 B3 C5 E2 F4");
        assert_eq!(on("G and H on the last two phrases, skip the outro", &song), "G4 H5");
        assert_eq!(on("A and H on the first and last drops", &song), "A1 H5");
    }

    #[test]
    fn a_second_choice_is_taken_where_the_record_lacks_the_first() {
        let text = "A on the first build, otherwise the first break";
        assert_eq!(understood(text), ["A: the first build, or failing that the first break"]);
        assert_eq!(on(text, &[Intro, Build, Break, Drop]), "A1");
        assert_eq!(on(text, &[Intro, Drop, Break, Drop]), "A2");
    }

    #[test]
    fn a_cue_can_be_so_many_bars_before_or_after_a_place() {
        let song = [Intro, Drop, Break, Drop, Outro];
        assert_eq!(on("A 4 bars before the second drop", &song), "Abar20");
        assert_eq!(on("A 8 bars after the first drop", &song), "A2");
        // Off the front of the record there is nowhere to put it.
        assert_eq!(on("A 16 bars before the first drop", &song), "");
    }

    #[test]
    fn loops_can_be_said_in_the_ways_people_say_them() {
        let song = [Intro, Drop, Break, Drop, Outro];
        for text in [
            "A on the first drop. H on the last phrase. Loop A and H for 4 bars.",
            "A on the first drop as a 4 bar loop, H on the last phrase as a 4-bar loop",
            "4 bar loops on A and H. A on the first drop, H on the last phrase.",
            "A loops the first 4 bars of the first drop, H loops the first four bars of the last phrase",
        ] {
            assert_eq!(on(text, &song), "A1~4 H4~4", "{text}");
        }
        assert_eq!(on("A 4 bar loop on each drop", &song), "A1~4 B3~4");
        assert_eq!(on("One on each drop. Make every hot cue a 1 bar loop.", &song), "A1~1 B3~1");
        // With no length said, two bars, as G and H are in Booth's own rules.
        assert_eq!(on("Loop on each drop", &song), "A1~2 B3~2");
    }

    #[test]
    fn a_jump_and_a_loop_can_share_a_moment_but_two_jumps_cannot() {
        let song = [Intro, Drop, Outro];
        assert_eq!(
            on("A on the first drop. E on the first drop as a 4 bar loop.", &song),
            "A1 E1~4"
        );
        assert_eq!(on("A on the first drop. E on the last drop.", &song), "A1");
    }

    #[test]
    fn the_rest_of_the_buttons_go_to_what_is_left() {
        let song = [Intro, Drop, Break, Build, Drop, Outro];
        assert_eq!(
            on("D on the last drop, then fill the rest with the remaining phrases", &song),
            "A0 B1 C2 D4 E3 F5"
        );
        assert_eq!(on("A on the last phrase, B to H on the rest", &song), "A5 B0 C1 D2 E3 F4");
    }

    #[test]
    fn a_cue_every_so_many_bars_starts_where_the_rules_do() {
        let song = [Intro, Drop, Break, Drop, Outro];
        assert_eq!(on("A cue every 16 bars", &song), "A0 B2 C4");
        assert_eq!(on("A cue every 8 bars, not in the intro or the outro", &song), "A1 B2 C3");
    }

    #[test]
    fn spread_reaches_the_end_of_a_record_with_more_moments_than_buttons() {
        let song = [Drop; 15];
        assert_eq!(on("each phrase, spread evenly", &song), "A0 B2 C4 D6 E8 F10 G12 H14");
        assert_eq!(on("each phrase", &song), "A0 B1 C2 D3 E4 F5 G6 H7");
    }

    #[test]
    fn a_word_that_means_something_and_was_not_understood_is_handed_back() {
        let reading = read("A on the first drop unless it has a saxophone, B on the second drop");
        assert_eq!(reading.missed.len(), 1, "{:?}", reading.missed);
        assert_eq!(reading.missed[0].words, "unless saxophone");
        assert!(reading.missed[0].within.starts_with("A on the first drop unless"));
        // And what was understood stands.
        assert_eq!(reading.rules.said(), ["A: the first drop", "B: the second drop"]);
        // A place named only to say where another is isn't a place for a cue.
        let reading = read("A on the first build before the main drop");
        assert_eq!(reading.rules.said(), ["A: the first build"]);
        assert_eq!(reading.missed[0].words, "before the main drop");
        for nonsense in ["never loop", "not the last drop", "4 cues on the drops", "make it good"] {
            assert_ne!(read(nonsense).missed, [], "{nonsense}");
        }
        assert!(read("").rules.is_empty());
    }

    #[test]
    fn what_people_write_is_read_as_they_meant_it_or_said_to_be_missed() {
        for (text, want) in [
            (
                "D is the main drop, everything else goes on phrases",
                "D: the main drop | The buttons left over: each phrase, earliest first",
            ),
            (
                "Use A for the hook. Leave everything else empty.",
                "A: the hook, where it lands best",
            ),
            (
                "Set A at the first beat of the track, B at the first vocal",
                "A: the start of the track | B: the first sung line",
            ),
            (
                "Put A on the intro, H on the outro, both as 8 bar loops",
                "A: the intro | H: the outro | A and H: loops 8 bars",
            ),
            (
                "A and H are 2 bar loops, the others are 4 bar loops",
                "A and H: loops 2 bars | Every other hot cue: loops 4 bars",
            ),
            (
                "D on the main drop, E one bar before it",
                "D: the main drop | E: 1 bar before the main drop",
            ),
            (
                "A on the biggest drop, if there isn't one use the hook",
                "A: the main drop, or failing that the hook, where it lands best",
            ),
            (
                "hot cues A through D mark the first four phrases",
                "A, B, C and D: the first 4 phrases, earliest first",
            ),
        ] {
            assert_eq!(understood(text).join(" | "), want, "{text}");
        }
        // These ask for what Booth can't do, and must not pass for understood.
        for text in [
            "Loop the last 4 bars of the last phrase on H",
            "Start at the first drop and put a cue every 32 bars",
            "no hot cues before the first drop",
            "A on the drop if the track is fast",
            "Every other phrase",
        ] {
            assert_ne!(read(text).missed, [], "{text}");
        }
    }

    #[test]
    fn no_text_however_odd_stops_the_reader() {
        let words = [
            "A", "a", "H", "to", "and", ",", ".", "first", "last", "but", "one", "2", "bar",
            "bars", "loop", "drop", "phrases", "before", "after", "not", "or", "rest", "every",
            "start", "of", "the", "track", "both", "if", "it", "no", "-", "0", "ends", "hook",
            "999", "longest", "é",
        ];
        let (grid, candidates) = arranged(&[Intro, Build, Drop, Break, Drop, Outro]);
        // A fixed walk rather than chance, so a failure is the same twice.
        let mut seed = 7usize;
        for _ in 0..20_000 {
            let mut text = Vec::new();
            for _ in 0..9 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
                text.push(words[(seed >> 8) % words.len()]);
            }
            let reading = read(&text.join(" "));
            reading.rules.said();
            let cues = reading.rules.place(0, &grid, &candidates);
            let mut letters: Vec<u8> = cues.iter().map(|cue| cue.hot_cue).collect();
            letters.sort_unstable();
            letters.dedup();
            assert_eq!(letters.len(), cues.len(), "{text:?}");
            assert!(letters.iter().all(|l| (1..=8).contains(l)), "{text:?}");
        }
    }

    #[test]
    fn the_hook_and_the_vocal_are_found_in_the_words() {
        let (grid, mut candidates) = arranged(&[Intro, Break, Drop, Break, Drop, Outro]);
        candidates.push(Candidate::named(9 * BAR, Reason::Vocal, "walking in the city"));
        // The button's airing is the second; the first is only a marker.
        candidates.push(
            Candidate::named(12 * BAR, Reason::Hook, "hold me closer").of_line(0).memory_only(),
        );
        candidates.push(Candidate::named(26 * BAR, Reason::Hook, "hold me closer").of_line(0));
        let text = "A on the hook, B where the vocals come in, C on the last vocal line, \
                    D on the first time the hook is sung";
        let reading = read(text);
        assert_eq!(reading.missed, []);
        let cues = reading.rules.place(0, &grid, &candidates);
        let at = |letter: u8| cues.iter().find(|c| c.hot_cue == letter).map(|c| c.time_ms / BAR);
        assert_eq!((at(1), at(2), at(4)), (Some(26), Some(9), Some(12)));
        // The last line is the hook A already has.
        assert_eq!(at(3), None);
    }

    #[test]
    fn a_track_with_no_beats_gets_no_cues() {
        let (_, candidates) = arranged(&[Intro, Drop]);
        assert!(read(ASKED).rules.place(0, &[], &candidates).is_empty());
    }
}
