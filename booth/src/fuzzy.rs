//! Whether two spellings of an artist or a title are the same name.
//!
//! The same record is `Björk` in one place and `Bjork` in another, `Gigi
//! D'Agostino` and `Gigi Dagostino`, `Sirens` and `Sirens (Original Mix)`. A
//! single score for how alike two whole strings are will not do for these:
//! `Part 1` and `Part 2`, or a dub and a vocal mix of one long title, are far
//! more alike letter for letter than any of those pairs, and are different
//! records. So names are compared a word at a time. Every word has to have its
//! counterpart, a long word may be a typo away from it, and numbers and the
//! words that name a version have to be exact.

/// Words that say which version of a record this is. A dub is not a misspelt
/// edit, so these are never matched loosely, and a bracket with one in it is
/// part of the name.
const VERSION: [&str; 26] = [
    "acapella",
    "acappella",
    "bootleg",
    "club",
    "cover",
    "demo",
    "dub",
    "edit",
    "extended",
    "flip",
    "instrumental",
    "live",
    "mashup",
    "mix",
    "radio",
    "rebuild",
    "refix",
    "remaster",
    "remastered",
    "remix",
    "reprise",
    "rework",
    "rmx",
    "version",
    "vip",
    "vocal",
];

/// Words that come and go between spellings and tell no two names apart.
const NOISE: [&str; 2] = ["the", "and"];

/// What comes before a guest, who is as often left out.
const GUEST: [&str; 3] = ["feat", "ft", "featuring"];

/// The most letters [`alike`] ever lets differ.
pub const MOST_SLACK: usize = 2;

/// An artist or a title, split into what another spelling has to have.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Name {
    needed: Vec<String>,
    /// Words the other spelling may leave out: a guest, or a bracket that
    /// names no version, like `(Like A Record)`.
    spare: Vec<String>,
}

impl Name {
    pub fn new(text: &str) -> Self {
        let mut name = Self::default();
        let mut bracketed = false;
        // Splitting at every bracket, open or closed, is enough: nested ones
        // are rare, and are asides either way.
        for (at, part) in text.split_inclusive(['(', ')', '[', ']']).enumerate() {
            let mut words = words(part);
            let aside = at > 0 && bracketed;
            bracketed = part.ends_with(['(', '[']);
            // "Original Mix" is how a shop says "no version in particular".
            if words.ends_with(&["original".to_string(), "mix".to_string()]) {
                words.truncate(words.len() - 2);
            }
            let guest = words.iter().position(|w| GUEST.contains(&w.as_str()));
            let guests = guest.map(|at| words.split_off(at)).unwrap_or_default();
            let versioned = |words: &[String]| words.iter().any(|w| VERSION.contains(&w.as_str()));
            let numbered = words.iter().any(|w| has_digit(w));
            match aside && !versioned(&words) && !numbered {
                true => name.spare.extend(words),
                false => name.needed.extend(words),
            }
            let after = guests.get(1..).unwrap_or_default();
            match versioned(after) {
                true => name.needed.extend_from_slice(after),
                false => name.spare.extend_from_slice(after),
            }
        }
        if name.needed.is_empty() {
            name.needed = std::mem::take(&mut name.spare);
        }
        // Unless it is all there is: The The are a band.
        if name.needed.iter().any(|w| !NOISE.contains(&w.as_str())) {
            name.needed.retain(|w| !NOISE.contains(&w.as_str()));
        }
        name
    }

    pub fn is_empty(&self) -> bool {
        self.needed.is_empty()
    }

    /// The words another spelling has to have.
    pub fn needed(&self) -> &[String] {
        &self.needed
    }

    /// Whether `other` is another spelling of this name.
    pub fn same(&self, other: &Name) -> bool {
        if self.is_empty() || other.is_empty() {
            return false;
        }
        // "Dagostino" and "D Agostino": the same letters, spaced differently.
        self.needed.concat() == other.needed.concat()
            || (found_in(&self.needed, other.needed.iter().chain(&other.spare))
                && found_in(&other.needed, self.needed.iter().chain(&self.spare)))
    }

    /// Whether this name is somewhere in `words`, as in a file name with other
    /// things in it.
    pub fn within(&self, words: &[String]) -> bool {
        !self.is_empty() && found_in(&self.needed, words.iter())
    }
}

/// Whether every word wanted has a counterpart of its own in `among`: one
/// "love" does not answer for both in "Love Love".
fn found_in<'a>(wanted: &[String], among: impl Iterator<Item = &'a String>) -> bool {
    let mut left: Vec<&String> = among.collect();
    // The exact ones first, so that a near miss does not take the word that
    // another has an exact claim to.
    let mut rest = Vec::new();
    for word in wanted {
        match left.iter().position(|w| *w == word) {
            Some(at) => drop(left.swap_remove(at)),
            None => rest.push(word),
        }
    }
    rest.iter().all(|word| match left.iter().position(|w| alike(w, word)) {
        Some(at) => {
            left.swap_remove(at);
            true
        }
        None => false,
    })
}

/// Whether two words are one word spelt two ways.
///
/// One letter wrong, missing, extra or swapped with its neighbour in a word of
/// five or more, two in a word of nine or more. Never the first, which people
/// seldom get wrong and which is all there is between "night" and "light"; and
/// never in a shorter word, where one letter makes another word more often
/// than a typo ("love" and "live").
pub fn alike(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (long_a, long_b) = (a.chars().count(), b.chars().count());
    let slack = match long_a.min(long_b) {
        0..=4 => return false,
        5..=8 => 1,
        _ => MOST_SLACK,
    };
    long_a.abs_diff(long_b) <= slack
        && a.chars().next() == b.chars().next()
        && ![a, b].iter().any(|w| has_digit(w) || VERSION.contains(w))
        && strsim::osa_distance(a, b) <= slack
}

fn has_digit(word: &str) -> bool {
    word.chars().any(char::is_numeric)
}

/// The words of `text`: lower case, accents off, and an apostrophe holding a
/// word together rather than splitting it.
pub fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            // macOS hands back file names with accents as marks of their own
            // after the letter.
            '\u{300}'..='\u{36f}' | '\'' | '\u{2019}' | '\u{2018}' | '`' => {}
            c if c.is_alphanumeric() => match plain(c) {
                Some(letters) => word.push_str(letters),
                None => word.push(c),
            },
            _ if word.is_empty() => {}
            _ => words.push(std::mem::take(&mut word)),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// A lower-case Latin letter without its accent, where it has one.
fn plain(c: char) -> Option<&'static str> {
    Some(match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĺ' | 'ļ' | 'ľ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ß' => "ss",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ţ' | 'ť' | 'ț' => "t",
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ý' | 'ÿ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(a: &str, b: &str) -> bool {
        let (a, b) = (Name::new(a), Name::new(b));
        assert_eq!(a.same(&b), b.same(&a), "the same both ways round: {a:?} {b:?}");
        a.same(&b)
    }

    #[test]
    fn spellings_of_one_name_are_the_same() {
        for (a, b) in [
            ("Peverelist", "Peverlist"),
            ("Kerri Chandler", "Kerri Chandelr"),
            ("Björk", "Bjork"),
            ("Bjo\u{308}rk", "Björk"),
            ("Gigi D'Agostino", "Gigi Dagostino"),
            ("Gigi D\u{2019}Agostino", "Gigi D Agostino"),
            ("The Chemical Brothers", "Chemical Brothers"),
            ("Simon & Garfunkel", "Garfunkel and Simon"),
            ("Sirens", "Sirens (Original Mix)"),
            ("Sirens - Original Mix", "Sirens"),
            ("Sirens (feat. Kowton)", "Sirens"),
            ("Sirens ft. Kowton (Dub)", "Sirens [Dub]"),
            ("You Spin Me Round (Like A Record)", "You Spin Me Round"),
            ("The The", "The The"),
        ] {
            assert!(same(a, b), "{a} / {b}");
        }
    }

    #[test]
    fn another_version_or_number_or_word_is_another_name_however_few_letters_differ() {
        for (a, b) in [
            ("Sirens", "Sirens (VIP)"),
            ("Sirens (Dub Mix)", "Sirens (Vocal Mix)"),
            ("A Long Title With Many Words Part 1", "A Long Title With Many Words Part 2"),
            ("Untitled", "Untitled (2)"),
            ("Bar A Thym (Kerri Remix)", "Bar A Thym (Peverelist Remix)"),
            ("Night Moves", "Light Moves"),
            ("Love", "Live"),
            ("Love Love", "Love"),
            ("Sirens", ""),
            ("", ""),
        ] {
            assert!(!same(a, b), "{a} / {b}");
        }
    }

    #[test]
    fn a_name_is_found_in_a_file_name_with_other_things_in_it() {
        let file = words("03_kerri_chandelr-bar_a_thym-www.example.mp3");
        assert!(Name::new("Kerri Chandler").within(&file));
        assert!(Name::new("Bar A Thym").within(&file));
        assert!(!Name::new("Bar A Thym (Dub)").within(&file));
        assert!(!Name::new("").within(&file));
    }
}
