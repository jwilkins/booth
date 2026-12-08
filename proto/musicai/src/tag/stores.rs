//! Where a track that is not on this computer could come from.
//!
//! Two kinds of answer, kept apart because they promise different things. A
//! **search link** is a store's own search page for the artist and title: it
//! costs no request and always exists, and whether the record is behind it is
//! for the person to see. A **match** is a store saying it has this record, at
//! this length and this price — only the iTunes Store answers that without an
//! account, through its public Search API, so it is the only one asked.
//!
//! Spotify and Apple Music are listed for listening, not buying. Neither sells
//! a file, and a DJ library is files; saying "found on Spotify" as if that
//! solved anything would be a promise the next drive write breaks.

use std::time::Duration;

use anyhow::Result;

use super::http::Http;
use super::lyrics::urlencoding;

/// A place a record can be bought or heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Store {
    Beatport,
    Bandcamp,
    Juno,
    Traxsource,
    ItunesStore,
    Spotify,
    AppleMusic,
}

impl Store {
    /// Every store, the ones that sell files first, in the order a dance-music
    /// DJ is likeliest to find a club record at.
    pub const ALL: [Store; 7] = [
        Store::Beatport,
        Store::Bandcamp,
        Store::Juno,
        Store::Traxsource,
        Store::ItunesStore,
        Store::Spotify,
        Store::AppleMusic,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Store::Beatport => "Beatport",
            Store::Bandcamp => "Bandcamp",
            Store::Juno => "Juno Download",
            Store::Traxsource => "Traxsource",
            Store::ItunesStore => "iTunes Store",
            Store::Spotify => "Spotify",
            Store::AppleMusic => "Apple Music",
        }
    }

    /// Whether the store sells a file to keep, rather than a stream.
    pub fn sells_files(self) -> bool {
        !matches!(self, Store::Spotify | Store::AppleMusic)
    }

    /// The store's own search page for this artist and title.
    pub fn search_url(self, artist: &str, title: &str) -> String {
        let words = format!("{} {}", artist.trim(), title.trim());
        let q = urlencoding(words.trim());
        match self {
            Store::Beatport => format!("https://www.beatport.com/search/tracks?q={q}"),
            Store::Bandcamp => format!("https://bandcamp.com/search?q={q}&item_type=t"),
            Store::Juno => format!("https://www.junodownload.com/search/?q%5Ball%5D%5B%5D={q}"),
            Store::Traxsource => format!("https://www.traxsource.com/search?term={q}"),
            // The web search lands on music.apple.com, which offers the
            // purchase where the storefront still sells one.
            Store::ItunesStore => format!("https://music.apple.com/search?term={q}"),
            Store::Spotify => format!("https://open.spotify.com/search/{q}"),
            Store::AppleMusic => format!("https://music.apple.com/search?term={q}"),
        }
    }
}

/// A store saying it has the record.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub store: Store,
    pub artist: String,
    pub title: String,
    /// Where to buy it: the store's own page for the track.
    pub url: String,
    /// What it costs, as the store wrote it, with its currency.
    pub price: Option<String>,
    pub duration_secs: Option<f64>,
}

/// How far apart two lengths may be and still be the same version of a record.
///
/// Wider than the lyrics lookup's, because a store's length and a file's are
/// measured by different encoders, and narrower than a radio edit is shorter
/// than an extended mix — which is the confusion this exists to prevent. A
/// guess, not a measurement: see `live_services.rs`.
pub const SAME_VERSION_SECS: f64 = 4.0;

/// Ask the iTunes Store for this record.
///
/// The Search API wants no key, and Apple asks for no more than about twenty
/// requests a minute, hence the three-second spacing. `country` is the
/// storefront, which decides price and availability: `US`, `GB`, `DE`.
pub fn itunes(
    http: &mut Http,
    artist: &str,
    title: &str,
    duration_secs: Option<f64>,
    country: &str,
) -> Result<Option<Offer>> {
    let term = urlencoding(format!("{} {}", artist.trim(), title.trim()).trim());
    let url = format!(
        "https://itunes.apple.com/search?term={term}&media=music&entity=song&limit=25&country={}",
        urlencoding(country)
    );
    let body = http.get_json(&url)?;
    Ok(best_itunes_match(&body, artist, title, duration_secs))
}

/// A client spaced the way the iTunes Search API asks.
pub fn itunes_client() -> Http {
    Http::new(Duration::from_secs(3))
}

/// The result that is this record, out of an iTunes Search API answer.
///
/// The artist and title have to agree once case and punctuation are set
/// aside — the title may carry more, "(Original Mix)" or "(Extended Mix)", but
/// must start with what was asked — and where the length is known, it has to
/// be within [`SAME_VERSION_SECS`]. Of those, the closest in length wins.
pub fn best_itunes_match(
    body: &serde_json::Value,
    artist: &str,
    title: &str,
    duration_secs: Option<f64>,
) -> Option<Offer> {
    let want_artist = simplify(artist);
    let want_title = simplify(title);
    if want_title.is_empty() {
        return None;
    }
    let results = body.get("results")?.as_array()?;
    let mut best: Option<(f64, Offer)> = None;
    for result in results {
        let text = |key: &str| result.get(key).and_then(|v| v.as_str()).unwrap_or_default();
        let their_artist = simplify(text("artistName"));
        let their_title = simplify(text("trackName"));
        let url = text("trackViewUrl");
        if url.is_empty() || !their_title.starts_with(&want_title) {
            continue;
        }
        // "A & B" against "A": a collaboration is listed under all of its
        // names on one side and the first on the other.
        if !want_artist.is_empty()
            && !their_artist.contains(&want_artist)
            && !want_artist.contains(&their_artist)
        {
            continue;
        }
        let length = result.get("trackTimeMillis").and_then(|v| v.as_f64()).map(|ms| ms / 1000.0);
        let apart = match (length, duration_secs) {
            (Some(theirs), Some(ours)) if ours > 0.0 => (theirs - ours).abs(),
            _ => SAME_VERSION_SECS,
        };
        if apart > SAME_VERSION_SECS {
            continue;
        }
        let price = result
            .get("trackPrice")
            .and_then(|v| v.as_f64())
            .filter(|p| *p > 0.0)
            .map(|p| format!("{p:.2} {}", text("currency")));
        let offer = Offer {
            store: Store::ItunesStore,
            artist: text("artistName").to_string(),
            title: text("trackName").to_string(),
            url: url.to_string(),
            price,
            duration_secs: length,
        };
        if best.as_ref().is_none_or(|(was, _)| apart < *was) {
            best = Some((apart, offer));
        }
    }
    best.map(|(_, offer)| offer)
}

/// Lower case, letters and digits, single spaces.
fn simplify(text: &str) -> String {
    let mut out = String::new();
    for word in text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(word.chars().flat_map(char::to_lowercase));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer() -> serde_json::Value {
        serde_json::json!({
            "resultCount": 3,
            "results": [
                {"artistName": "Peverelist", "trackName": "Roll With the Punches (Radio Edit)",
                 "trackTimeMillis": 201_000, "trackPrice": 1.29, "currency": "USD",
                 "trackViewUrl": "https://music.apple.com/us/album/x?i=1"},
                {"artistName": "Peverelist", "trackName": "Roll With the Punches",
                 "trackTimeMillis": 372_500, "trackPrice": 1.29, "currency": "USD",
                 "trackViewUrl": "https://music.apple.com/us/album/x?i=2"},
                {"artistName": "Somebody Else", "trackName": "Roll With the Punches",
                 "trackTimeMillis": 372_000, "trackPrice": 0.99, "currency": "USD",
                 "trackViewUrl": "https://music.apple.com/us/album/y?i=3"}
            ]
        })
    }

    #[test]
    fn the_match_is_the_same_artist_title_and_length_not_the_radio_edit() {
        let offer =
            best_itunes_match(&answer(), "Peverelist", "Roll With The Punches", Some(372.0))
                .unwrap();
        assert_eq!(offer.url, "https://music.apple.com/us/album/x?i=2");
        assert_eq!(offer.price.as_deref(), Some("1.29 USD"));
    }

    #[test]
    fn a_length_nothing_agrees_with_is_no_match() {
        assert_eq!(
            best_itunes_match(&answer(), "Peverelist", "Roll With The Punches", Some(600.0)),
            None
        );
    }

    #[test]
    fn another_artists_record_of_the_same_name_is_not_a_match() {
        assert_eq!(best_itunes_match(&answer(), "Pinch", "Roll With The Punches", None), None);
    }

    #[test]
    fn a_search_link_carries_the_artist_and_title_encoded() {
        let url = Store::Beatport.search_url("Kerri Chandler", "Bar A Thym");
        assert_eq!(
            url,
            "https://www.beatport.com/search/tracks?q=Kerri%20Chandler%20Bar%20A%20Thym"
        );
        assert!(Store::Beatport.sells_files());
        assert!(!Store::Spotify.sells_files(), "a stream is not a file for a drive");
    }
}
