//! Every tag a file carries, not only the ones this tool has a field for.
//!
//! [`super::read_metadata`] reads the fifteen fields Booth itself uses, through
//! one mapping per format, and that is right for the collection: it wants a
//! title, not a `TIT2`. Somebody looking at a file wants the rest as well —
//! the comment a store wrote, the label, the key another program measured, the
//! ISRC — and wants to correct it. So this reads every entry in the tag block
//! as the format names it, and writes back exactly the entries that were
//! changed, leaving every other byte of the block as it was read.
//!
//! An entry is a key and a value, the key in the format's own spelling: a
//! Vorbis comment's name, an ID3 frame id (with the description that tells two
//! `TXXX` frames apart), an MP4 atom. A key that holds several values comes
//! back as several entries under the same key, in the order the file has them,
//! because that is the only spelling of "two artists" that survives being
//! written back.
//!
//! What cannot be shown as text — a picture, a play count, a private frame —
//! is listed with a description of what it is, and is never written: it is in
//! the list so that nobody thinks it is not in the file.

use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};

use super::{tag_kind, TagKind};

/// One entry in a tag block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The key in the format's own spelling: see the module documentation.
    pub key: String,
    pub value: Value,
}

impl Entry {
    pub fn text(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self { key: key.into(), value: Value::Text(value.into()) }
    }

    /// The text, for an entry that is text.
    pub fn as_text(&self) -> Option<&str> {
        match &self.value {
            Value::Text(text) => Some(text),
            Value::Other(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// Text, which can be edited and written back.
    Text(String),
    /// Something that is not text, described: `front cover, image/jpeg,
    /// 600×600, 84 KB`. Shown, never written.
    Other(String),
}

/// A key whose values are to change: from `was`, as the file had them when
/// they were read, to `now`. An empty `now` takes the key out of the file; an
/// empty `was` is a key the file did not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub key: String,
    pub was: Vec<String>,
    pub now: Vec<String>,
}

/// Every entry in the file's tag block, in the order the format keeps them
/// (Vorbis comments, which `metaflac` holds in a hash map, by key).
///
/// A file with no tag block at all has no entries, which is not an error: an
/// MP3 nobody has tagged is an ordinary MP3.
pub fn read(path: &Path) -> Result<Vec<Entry>> {
    match tag_kind(path) {
        Some(TagKind::Flac) => {
            let tag = metaflac::Tag::read_from_path(path)
                .with_context(|| format!("reading the tags of {}", path.display()))?;
            Ok(flac_entries(&tag))
        }
        Some(TagKind::Id3) => match id3::Tag::read_from_path(path) {
            Ok(tag) => Ok(id3_entries(&tag)),
            Err(e) if matches!(e.kind, id3::ErrorKind::NoTag) => Ok(Vec::new()),
            Err(e) => Err(anyhow!("reading the tags of {}: {e}", path.display())),
        },
        Some(TagKind::Mp4) => {
            let tag = mp4ameta::Tag::read_from_path(path)
                .map_err(|e| anyhow!("reading the tags of {}: {e}", path.display()))?;
            Ok(mp4_entries(&tag))
        }
        Some(TagKind::Ogg) => Ok(super::ogg_comments(path)?
            .into_iter()
            .map(|(key, value)| Entry::text(key, value))
            .collect()),
        Some(TagKind::Wma) => Ok(crate::audio::ffmpeg::tags(path)?
            .into_iter()
            .map(|(key, value)| Entry::text(key, value))
            .collect()),
        Some(TagKind::None) => Ok(Vec::new()),
        None => bail!("cannot tell what kind of file {} is", path.display()),
    }
}

/// What it would take to turn `before` into `after`, one [`Change`] per key
/// whose text values differ. Keys come in the order `after` has them, then
/// the ones only `before` had; entries that are not text are ignored on both
/// sides, since they are never written.
pub fn changes(before: &[Entry], after: &[Entry]) -> Vec<Change> {
    let mut keys: Vec<&str> = Vec::new();
    for entry in after.iter().chain(before) {
        if entry.as_text().is_some() && !keys.contains(&entry.key.as_str()) {
            keys.push(&entry.key);
        }
    }
    let values = |entries: &[Entry], key: &str| -> Vec<String> {
        entries
            .iter()
            .filter(|e| e.key == key)
            .filter_map(|e| e.as_text().map(str::to_string))
            .collect()
    };
    keys.into_iter()
        .filter_map(|key| {
            let (was, now) = (values(before, key), values(after, key));
            (was != now).then(|| Change { key: key.to_string(), was, now })
        })
        .collect()
}

/// Whether `key` is one that can be written into a file of this kind, and if
/// not, what is wrong with it in words somebody typing it can act on.
pub fn check_key(kind: TagKind, key: &str) -> std::result::Result<(), String> {
    if key.is_empty() {
        return Err("a tag needs a name".into());
    }
    match kind {
        TagKind::Flac => {
            // The Vorbis comment specification: printable ASCII apart from
            // `=`, which is what separates the name from the value.
            match key.chars().all(|c| (' '..='}').contains(&c) && c != '=') {
                true => Ok(()),
                false => Err("a FLAC tag's name is plain letters, digits and punctuation, \
                              without an ="
                    .into()),
            }
        }
        TagKind::Id3 => match Id3Key::parse(key) {
            Some(_) => Ok(()),
            None => Err("an ID3 tag is a four-letter frame starting with T or W (TPUB, \
                         WOAR), or TXXX:name for one of your own"
                .into()),
        },
        TagKind::Mp4 => match mp4_ident(key) {
            Some(_) => Ok(()),
            None => Err("an MP4 tag is a four-character atom (©cmt) or \
                         ----:com.apple.iTunes:name for one of your own"
                .into()),
        },
        TagKind::Ogg | TagKind::Wma => {
            Err("this kind of file's tags are read here and not written".into())
        }
        TagKind::None => Err("this kind of file has nowhere to keep tags".into()),
    }
}

/// Write `changes` into the file's tag block, and nothing else.
///
/// Refused, with nothing written, if the file no longer holds what each change
/// says it `was`: the tags were read, somebody edited them, and in between
/// another program — or another of this one's own jobs — wrote to the file.
/// Writing over that would lose a change nobody here has seen.
///
/// Read back afterwards, and an error if a key does not then hold what it was
/// given. A format can quietly refuse a value (an MP4 track number that is not
/// a number), and that is worth hearing about rather than assuming.
pub fn write(path: &Path, changes: &[Change]) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let kind = tag_kind(path).ok_or_else(|| anyhow!("cannot tell what kind of file this is"))?;
    if !kind.writable() {
        bail!("{}'s tags are read here and not written", path.display());
    }
    for change in changes {
        check_key(kind, &change.key).map_err(|e| anyhow!("{}: {e}", change.key))?;
    }

    let current = read(path)?;
    for change in changes {
        let there: Vec<&str> =
            current.iter().filter(|e| e.key == change.key).filter_map(Entry::as_text).collect();
        if there != change.was.iter().map(String::as_str).collect::<Vec<_>>() {
            bail!(
                "{} has changed in the file since it was read (it now says {}); nothing was \
                 written",
                change.key,
                match there.is_empty() {
                    true => "nothing".to_string(),
                    false => format!("{:?}", there.join(" / ")),
                }
            );
        }
    }

    match kind {
        TagKind::Flac => write_flac(path, changes),
        TagKind::Id3 => write_id3(path, changes),
        TagKind::Mp4 => write_mp4(path, changes),
        _ => unreachable!("refused above"),
    }
    .with_context(|| format!("writing the tags of {}", path.display()))?;

    let after = read(path)?;
    for change in changes {
        let there: Vec<&str> =
            after.iter().filter(|e| e.key == change.key).filter_map(Entry::as_text).collect();
        if there != change.now.iter().map(String::as_str).collect::<Vec<_>>() {
            bail!(
                "{} was written as {:?} but reads back as {:?}",
                change.key,
                change.now.join(" / "),
                there.join(" / ")
            );
        }
    }
    Ok(())
}

/// A plain name for the keys somebody is likely to recognise by name rather
/// than by spelling, in any of the three formats. `None` for the rest, which
/// are shown as the format spells them.
pub fn label(key: &str) -> Option<&'static str> {
    let upper = key.to_ascii_uppercase();
    let bare = upper.strip_prefix("----:COM.APPLE.ITUNES:").or_else(|| upper.strip_prefix("TXXX:"));
    Some(match (upper.as_str(), bare) {
        ("TIT2" | "TITLE" | "©NAM", _) => "Title",
        ("TPE1" | "ARTIST" | "©ART", _) => "Artist",
        ("TALB" | "ALBUM" | "©ALB", _) => "Album",
        ("TPE2" | "ALBUMARTIST" | "ALBUM ARTIST" | "AART", _) => "Album artist",
        ("TCON" | "GENRE" | "©GEN" | "GNRE", _) => "Genre",
        ("TDRC" | "TYER" | "DATE" | "YEAR" | "©DAY", _) => "Year",
        ("TRCK" | "TRACKNUMBER" | "TRKN", _) => "Track",
        ("TOTALTRACKS" | "TRACKTOTAL", _) => "Tracks",
        ("TPOS" | "DISCNUMBER" | "DISK", _) => "Disc",
        ("TOTALDISCS" | "DISCTOTAL", _) => "Discs",
        ("TBPM" | "BPM" | "TMPO", _) => "BPM",
        ("TKEY" | "INITIALKEY" | "KEY", _) | (_, Some("INITIALKEY")) => "Key",
        ("TCOM" | "COMPOSER" | "©WRT", _) => "Composer",
        ("TPE4" | "REMIXER" | "MIXARTIST", _) => "Remixer",
        ("TPUB" | "LABEL" | "PUBLISHER" | "ORGANIZATION", _) | (_, Some("LABEL")) => "Label",
        ("TIT1" | "GROUPING" | "©GRP", _) => "Grouping",
        ("TIT3" | "SUBTITLE", _) => "Subtitle",
        ("TCOP" | "COPYRIGHT" | "CPRT", _) => "Copyright",
        ("TSRC" | "ISRC", _) | (_, Some("ISRC")) => "ISRC",
        ("TSSE" | "TENC" | "ENCODER" | "ENCODED-BY" | "©TOO", _) => "Encoder",
        ("COMMENT" | "DESCRIPTION" | "©CMT", _) => "Comment",
        ("LYRICS" | "UNSYNCEDLYRICS" | "©LYR", _) => "Lyrics",
        ("APIC" | "PICTURE" | "COVR" | "METADATA_BLOCK_PICTURE", _) => "Picture",
        ("POPM", _) => "Rating",
        (_, Some("CATALOGNUMBER")) | ("CATALOGNUMBER", _) => "Catalogue number",
        (_, Some("ACOUSTID FINGERPRINT")) | ("ACOUSTID_FINGERPRINT", _) => "AcoustID fingerprint",
        _ if upper.starts_with("COMM:") => "Comment",
        _ if upper.starts_with("USLT:") => "Lyrics",
        _ => return None,
    })
}

/// Whether a key holds an AcoustID fingerprint, however the format spells it:
/// `ACOUSTID_FINGERPRINT` in a FLAC, `Acoustid Fingerprint` as an MP3's user
/// frame or an M4A's freeform atom, which are the names Picard writes. It is
/// thousands of characters for a program to compare and nobody to read, so
/// whatever shows tags has to treat it apart. `ACOUSTID_ID` is not one.
pub fn is_fingerprint(key: &str) -> bool {
    label(key) == Some("AcoustID fingerprint")
}

fn kilobytes(bytes: usize) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        _ => format!("{} KB", bytes.div_ceil(1024)),
    }
}

// -- FLAC ------------------------------------------------------------------

fn flac_entries(tag: &metaflac::Tag) -> Vec<Entry> {
    let mut entries = Vec::new();
    if let Some(comments) = tag.vorbis_comments() {
        let mut keys: Vec<&String> = comments.comments.keys().collect();
        keys.sort();
        for key in keys {
            for value in &comments.comments[key] {
                entries.push(Entry::text(key.clone(), value.clone()));
            }
        }
    }
    for picture in tag.pictures() {
        entries.push(Entry {
            key: "PICTURE".into(),
            value: Value::Other(format!(
                "{}, {}, {}×{}, {}",
                picture_kind(&format!("{:?}", picture.picture_type)),
                picture.mime_type,
                picture.width,
                picture.height,
                kilobytes(picture.data.len())
            )),
        });
    }
    entries
}

/// `CoverFront` as "front cover": both libraries name picture types with the
/// same enum spellings.
fn picture_kind(debug: &str) -> String {
    match debug {
        "CoverFront" => "front cover".into(),
        "CoverBack" => "back cover".into(),
        "Other" => "picture".into(),
        other => other.to_lowercase(),
    }
}

fn write_flac(path: &Path, changes: &[Change]) -> Result<()> {
    let mut tag = metaflac::Tag::read_from_path(path)?;
    // The map itself, rather than `set_vorbis`, which upper-cases the key: a
    // file that spells it `Title` would gain a second `TITLE` beside it.
    let comments = &mut tag.vorbis_comments_mut().comments;
    for change in changes {
        match change.now.is_empty() {
            true => comments.remove(&change.key),
            false => comments.insert(change.key.clone(), change.now.clone()),
        };
    }
    tag.save()?;
    Ok(())
}

// -- ID3 -------------------------------------------------------------------

/// An ID3 key, which is a frame id and, for the frames there can be several
/// of, what tells them apart.
#[derive(Debug, PartialEq, Eq)]
enum Id3Key<'a> {
    /// A text frame (`TIT2`) or a link frame (`WOAR`).
    Plain(&'a str),
    /// `TXXX:description`.
    UserText(&'a str),
    /// `WXXX:description`.
    UserLink(&'a str),
    /// `COMM:lang:description`.
    Comment { lang: &'a str, description: &'a str },
    /// `USLT:lang:description`.
    Lyrics { lang: &'a str, description: &'a str },
}

impl<'a> Id3Key<'a> {
    fn parse(key: &'a str) -> Option<Self> {
        let (id, rest) = match key.split_once(':') {
            Some((id, rest)) => (id, Some(rest)),
            None => (key, None),
        };
        let languaged = |rest: &'a str| {
            let (lang, description) = rest.split_once(':')?;
            (lang.len() == 3).then_some((lang, description))
        };
        match (id, rest) {
            ("TXXX", Some(description)) => Some(Id3Key::UserText(description)),
            ("WXXX", Some(description)) => Some(Id3Key::UserLink(description)),
            ("COMM", Some(rest)) => {
                languaged(rest).map(|(lang, description)| Id3Key::Comment { lang, description })
            }
            ("USLT", Some(rest)) => {
                languaged(rest).map(|(lang, description)| Id3Key::Lyrics { lang, description })
            }
            (id, None)
                if id.len() == 4
                    && (id.starts_with('T') || id.starts_with('W'))
                    && !matches!(id, "TXXX" | "WXXX")
                    && id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) =>
            {
                Some(Id3Key::Plain(id))
            }
            _ => None,
        }
    }
}

fn id3_entries(tag: &id3::Tag) -> Vec<Entry> {
    use id3::Content;
    let mut entries = Vec::new();
    for frame in tag.frames() {
        let id = frame.id();
        match frame.content() {
            // Several values in one frame are written NUL-separated (ID3v2.4),
            // and each is its own entry here: see the module documentation.
            Content::Text(text) => {
                entries.extend(text.split('\0').map(|value| Entry::text(id, value)))
            }
            Content::Link(link) => entries.push(Entry::text(id, link.clone())),
            Content::ExtendedText(t) => entries.extend(
                t.value.split('\0').map(|v| Entry::text(format!("TXXX:{}", t.description), v)),
            ),
            Content::ExtendedLink(l) => {
                entries.push(Entry::text(format!("WXXX:{}", l.description), l.link.clone()))
            }
            Content::Comment(c) => entries
                .push(Entry::text(format!("COMM:{}:{}", c.lang, c.description), c.text.clone())),
            Content::Lyrics(l) => entries
                .push(Entry::text(format!("USLT:{}:{}", l.lang, l.description), l.text.clone())),
            Content::Picture(p) => entries.push(Entry {
                key: id.into(),
                value: Value::Other(format!(
                    "{}, {}, {}",
                    picture_kind(&format!("{:?}", p.picture_type)),
                    p.mime_type,
                    kilobytes(p.data.len())
                )),
            }),
            Content::Popularimeter(p) => entries.push(Entry {
                key: id.into(),
                value: Value::Other(format!(
                    "{} of 255{}, played {}",
                    p.rating,
                    match p.user.is_empty() {
                        true => String::new(),
                        false => format!(" by {}", p.user),
                    },
                    p.counter
                )),
            }),
            Content::Private(p) => entries.push(Entry {
                key: id.into(),
                value: Value::Other(format!(
                    "{}, {}",
                    p.owner_identifier,
                    kilobytes(p.private_data.len())
                )),
            }),
            Content::UniqueFileIdentifier(u) => entries.push(Entry {
                key: id.into(),
                value: Value::Other(format!(
                    "{}: {}",
                    u.owner_identifier,
                    String::from_utf8_lossy(&u.identifier)
                )),
            }),
            other => entries.push(Entry {
                key: id.into(),
                value: Value::Other(match other.to_unknown() {
                    Ok(unknown) => kilobytes(unknown.data.len()),
                    Err(_) => "not text".into(),
                }),
            }),
        }
    }
    entries
}

fn write_id3(path: &Path, changes: &[Change]) -> Result<()> {
    use id3::frame::{Comment, ExtendedLink, ExtendedText, Lyrics};
    use id3::{Content, Frame, TagLike};

    let mut tag = match id3::Tag::read_from_path(path) {
        Ok(tag) => tag,
        Err(e) if matches!(e.kind, id3::ErrorKind::NoTag) => id3::Tag::new(),
        Err(e) => return Err(e.into()),
    };
    // Kept at the version it was read at where that can be written, because a
    // player that reads only v2.3 — older CDJs among them — would otherwise
    // lose every tag in the file to a change somebody made to one of them.
    let version = match tag.version() {
        id3::Version::Id3v23 => id3::Version::Id3v23,
        _ => id3::Version::Id3v24,
    };

    for change in changes {
        let key = Id3Key::parse(&change.key).expect("checked before writing");
        let now = &change.now;
        let joined = now.join("\0");
        // Every frame this key names comes out, and what it now holds goes
        // back in: `add_frame` replaces by id and description but not by
        // language, so a comment in two languages would otherwise keep one.
        let named = |frame: &Frame| match (&key, frame.content()) {
            (Id3Key::Plain(id), _) => frame.id() == *id,
            (Id3Key::UserText(d), Content::ExtendedText(t)) => t.description == *d,
            (Id3Key::UserLink(d), Content::ExtendedLink(l)) => l.description == *d,
            (Id3Key::Comment { lang, description }, Content::Comment(c)) => {
                c.lang == *lang && c.description == *description
            }
            (Id3Key::Lyrics { lang, description }, Content::Lyrics(l)) => {
                l.lang == *lang && l.description == *description
            }
            _ => false,
        };
        let kept: Vec<Frame> = tag.frames().filter(|frame| !named(frame)).cloned().collect();
        let mut fresh = id3::Tag::with_version(tag.version());
        for frame in kept {
            fresh.add_frame(frame);
        }
        tag = fresh;
        if now.is_empty() {
            continue;
        }
        match key {
            Id3Key::Plain(id) if id.starts_with('T') => {
                tag.add_frame(Frame::with_content(id, Content::new_text_values(now.clone())));
            }
            Id3Key::Plain(id) => {
                tag.add_frame(Frame::with_content(id, Content::Link(now[0].clone())));
            }
            Id3Key::UserText(description) => {
                tag.add_frame(ExtendedText { description: description.into(), value: joined });
            }
            Id3Key::UserLink(description) => {
                tag.add_frame(ExtendedLink { description: description.into(), link: joined });
            }
            Id3Key::Comment { lang, description } => {
                tag.add_frame(Comment {
                    lang: lang.into(),
                    description: description.into(),
                    text: joined,
                });
            }
            Id3Key::Lyrics { lang, description } => {
                tag.add_frame(Lyrics {
                    lang: lang.into(),
                    description: description.into(),
                    text: joined,
                });
            }
        }
    }
    tag.write_to_path(path, version)?;
    Ok(())
}

// -- MP4 -------------------------------------------------------------------

/// The atoms that hold numbers in a binary layout of their own, shown and
/// written as the text they stand for: `3/12`, `124`.
const MP4_TRACK: &str = "trkn";
const MP4_DISC: &str = "disk";
const MP4_BPM: &str = "tmpo";

fn mp4_entries(tag: &mp4ameta::Tag) -> Vec<Entry> {
    use mp4ameta::Data;
    let pair = |number: Option<u16>, total: Option<u16>| match (number, total) {
        (Some(n), Some(t)) if t > 0 => format!("{n}/{t}"),
        (Some(n), _) => n.to_string(),
        (None, Some(t)) => format!("0/{t}"),
        (None, None) => String::new(),
    };
    let mut entries = Vec::new();
    for (ident, data) in tag.data() {
        let key = ident.to_string();
        let value = match (key.as_str(), data) {
            (MP4_TRACK, _) => Value::Text(pair(tag.track_number(), tag.total_tracks())),
            (MP4_DISC, _) => Value::Text(pair(tag.disc_number(), tag.total_discs())),
            (MP4_BPM, _) => match tag.bpm() {
                Some(bpm) => Value::Text(bpm.to_string()),
                None => Value::Other("not a number".into()),
            },
            (_, Data::Utf8(text) | Data::Utf16(text)) => Value::Text(text.clone()),
            (_, Data::Jpeg(bytes)) => {
                Value::Other(format!("image/jpeg, {}", kilobytes(bytes.len())))
            }
            (_, Data::Png(bytes)) => Value::Other(format!("image/png, {}", kilobytes(bytes.len()))),
            (_, Data::Bmp(bytes)) => Value::Other(format!("image/bmp, {}", kilobytes(bytes.len()))),
            (_, Data::BeSigned(bytes)) if bytes.len() <= 8 => {
                let mut number: i64 =
                    if bytes.first().is_some_and(|b| b & 0x80 != 0) { -1 } else { 0 };
                for byte in bytes {
                    number = (number << 8) | i64::from(*byte);
                }
                Value::Other(format!("the number {number}"))
            }
            (_, Data::Reserved(bytes) | Data::BeSigned(bytes)) => {
                Value::Other(kilobytes(bytes.len()))
            }
            (_, Data::Unknown { data, .. }) => Value::Other(kilobytes(data.len())),
        };
        entries.push(Entry { key, value });
    }
    entries
}

/// The atom a key names: four characters, each one byte (`©` is 0xA9, which
/// is how [`mp4ameta::Fourcc`]'s display writes it), or a freeform
/// `----:mean:name`.
fn mp4_ident(key: &str) -> Option<mp4ameta::DataIdent> {
    if let Some(rest) = key.strip_prefix("----:") {
        let (mean, name) = rest.split_once(':')?;
        if mean.is_empty() || name.is_empty() {
            return None;
        }
        return Some(mp4ameta::DataIdent::freeform(mean.to_string(), name.to_string()));
    }
    let bytes: Vec<u8> = key.chars().map(u8::try_from).collect::<Result<_, _>>().ok()?;
    let fourcc: [u8; 4] = bytes.try_into().ok()?;
    (fourcc != *b"----").then_some(mp4ameta::DataIdent::Fourcc(mp4ameta::Fourcc(fourcc)))
}

fn write_mp4(path: &Path, changes: &[Change]) -> Result<()> {
    let mut tag =
        mp4ameta::Tag::read_from_path(path).map_err(|e| anyhow!("reading the MP4 tags: {e}"))?;
    for change in changes {
        let ident = mp4_ident(&change.key).expect("checked before writing");
        let numbers = |text: &str| -> Result<(u16, Option<u16>)> {
            let bad = || anyhow!("{}: {text:?} is not a number, or a number/total", change.key);
            let (number, total) = match text.split_once('/') {
                Some((n, t)) => (n.trim(), Some(t.trim())),
                None => (text.trim(), None),
            };
            Ok((
                number.parse().map_err(|_| bad())?,
                total.map(|t| t.parse()).transpose().map_err(|_| bad())?,
            ))
        };
        if change.now.len() > 1 && matches!(change.key.as_str(), MP4_TRACK | MP4_DISC | MP4_BPM) {
            bail!("{} holds one value", change.key);
        }
        match (change.key.as_str(), change.now.first()) {
            (MP4_TRACK, Some(text)) => {
                let (number, total) = numbers(text)?;
                tag.set_track(number, total.unwrap_or(0));
            }
            (MP4_DISC, Some(text)) => {
                let (number, total) = numbers(text)?;
                tag.set_disc(number, total.unwrap_or(0));
            }
            (MP4_BPM, Some(text)) => match numbers(text)? {
                (bpm, None) => tag.set_bpm(bpm),
                _ => bail!("{}: a tempo is one whole number", change.key),
            },
            (_, None) => tag.remove_data_of(&ident),
            (_, Some(_)) => {
                tag.set_all_data(ident, change.now.iter().cloned().map(mp4ameta::Data::Utf8))
            }
        }
    }
    tag.write_to_path(path).map_err(|e| anyhow!("{e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::encode::{write_file, Codec, EncodeOptions};
    use crate::audio::Audio;

    fn file(name: &str, codec: Codec) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("booth-every-tag-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.{}", codec.extension()));
        let tone: Vec<f32> = (0..44_100).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
        let audio = Audio::new(44_100, vec![tone.clone(), tone]).unwrap();
        write_file(&path, &audio, codec, &EncodeOptions::default()).unwrap();
        path
    }

    fn texts<'a>(entries: &'a [Entry], key: &str) -> Vec<&'a str> {
        entries.iter().filter(|e| e.key == key).filter_map(Entry::as_text).collect()
    }

    /// A file made by ffmpeg, which CI does not have: run on purpose with
    /// `--ignored`, as the measurement the MP4 and AIFF paths rest on.
    fn made_by_ffmpeg(name: &str, extension: &str, codec: &[&str]) -> std::path::PathBuf {
        let wav = file(name, Codec::Wav);
        let path = wav.with_extension(extension);
        let status = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-i"])
            .arg(&wav)
            .args(codec)
            .args(["-metadata", "title=Creep", "-metadata", "comment=from the shop"])
            .arg(&path)
            .status()
            .expect("ffmpeg");
        assert!(status.success());
        path
    }

    #[test]
    #[ignore = "needs ffmpeg"]
    fn an_m4a_reads_and_writes_its_atoms_and_its_track_number_as_text() {
        let path = made_by_ffmpeg("m4a", "m4a", &["-c:a", "aac"]);
        let before = read(&path).unwrap();
        assert_eq!(texts(&before, "\u{a9}nam"), ["Creep"]);
        assert_eq!(texts(&before, "\u{a9}cmt"), ["from the shop"]);

        let mut after = before.clone();
        after.push(Entry::text("trkn", "3/12"));
        after.push(Entry::text("tmpo", "124"));
        after.push(Entry::text("----:com.apple.iTunes:LABEL", "Parlophone"));
        write(&path, &changes(&before, &after)).unwrap();

        let read_back = read(&path).unwrap();
        assert_eq!(texts(&read_back, "\u{a9}nam"), ["Creep"]);
        assert_eq!(texts(&read_back, "trkn"), ["3/12"]);
        assert_eq!(texts(&read_back, "tmpo"), ["124"]);
        assert_eq!(texts(&read_back, "----:com.apple.iTunes:LABEL"), ["Parlophone"]);
    }

    #[test]
    #[ignore = "needs ffmpeg"]
    fn an_aiff_keeps_its_id3_chunk_through_a_change() {
        let path = made_by_ffmpeg("aiff", "aiff", &["-write_id3v2", "1"]);
        let before = read(&path).unwrap();
        assert_eq!(texts(&before, "TIT2"), ["Creep"]);

        let mut after = before.clone();
        after.push(Entry::text("TPUB", "Parlophone"));
        write(&path, &changes(&before, &after)).unwrap();

        let read_back = read(&path).unwrap();
        assert_eq!(texts(&read_back, "TIT2"), ["Creep"]);
        assert_eq!(texts(&read_back, "TPUB"), ["Parlophone"]);
        // Still audio a decoder will open: the chunk was rewritten, not the file.
        assert!(crate::audio::decode::decode_file(&path).is_ok());
    }

    #[test]
    fn a_flac_shows_every_comment_including_the_ones_booth_has_no_field_for() {
        let path = file("flac-every", Codec::Flac);
        let mut tag = metaflac::Tag::read_from_path(&path).unwrap();
        tag.set_vorbis("TITLE", vec!["Creep"]);
        tag.set_vorbis("LABEL", vec!["Parlophone"]);
        tag.set_vorbis("ARTIST", vec!["One", "Two"]);
        tag.save().unwrap();

        let entries = read(&path).unwrap();
        assert_eq!(texts(&entries, "LABEL"), ["Parlophone"]);
        assert_eq!(texts(&entries, "ARTIST"), ["One", "Two"]);
    }

    #[test]
    fn writing_a_flac_change_leaves_every_other_comment_as_it_was() {
        let path = file("flac-write", Codec::Flac);
        let mut tag = metaflac::Tag::read_from_path(&path).unwrap();
        tag.set_vorbis("TITLE", vec!["Creep"]);
        tag.set_vorbis("COMMENT", vec!["from the shop"]);
        tag.save().unwrap();
        let before = read(&path).unwrap();

        let mut after = before.clone();
        after.retain(|e| e.key != "COMMENT");
        after.push(Entry::text("LABEL", "Parlophone"));
        let wanted = changes(&before, &after);
        write(&path, &wanted).unwrap();

        let read_back = read(&path).unwrap();
        assert_eq!(texts(&read_back, "TITLE"), ["Creep"]);
        assert_eq!(texts(&read_back, "LABEL"), ["Parlophone"]);
        assert!(texts(&read_back, "COMMENT").is_empty());
    }

    #[test]
    fn a_change_to_a_file_that_changed_since_it_was_read_writes_nothing() {
        let path = file("flac-stale", Codec::Flac);
        let mut tag = metaflac::Tag::read_from_path(&path).unwrap();
        tag.set_vorbis("TITLE", vec!["Creep"]);
        tag.save().unwrap();
        let before = read(&path).unwrap();

        // Somebody else gets there first.
        let mut tag = metaflac::Tag::read_from_path(&path).unwrap();
        tag.set_vorbis("TITLE", vec!["Creep (Acoustic)"]);
        tag.save().unwrap();

        let mut after = before.clone();
        after.retain(|e| e.key != "TITLE");
        after.push(Entry::text("TITLE", "Creep (Live)"));
        let error = write(&path, &changes(&before, &after)).unwrap_err();
        assert!(error.to_string().contains("has changed"), "{error}");
        assert_eq!(texts(&read(&path).unwrap(), "TITLE"), ["Creep (Acoustic)"]);
    }

    #[test]
    fn an_mp3_shows_its_frames_by_id_with_user_frames_told_apart_by_description() {
        use id3::TagLike;
        let path = file("mp3-every", Codec::Mp3);
        let mut tag = id3::Tag::new();
        tag.set_title("Creep");
        tag.set_text("TPUB", "Parlophone");
        tag.add_frame(id3::frame::ExtendedText {
            description: "CATALOGNUMBER".into(),
            value: "CDP 7 81409 2".into(),
        });
        tag.add_frame(id3::frame::Comment {
            lang: "eng".into(),
            description: String::new(),
            text: "bought at the shop".into(),
        });
        tag.write_to_path(&path, id3::Version::Id3v24).unwrap();

        let entries = read(&path).unwrap();
        assert_eq!(texts(&entries, "TIT2"), ["Creep"]);
        assert_eq!(texts(&entries, "TPUB"), ["Parlophone"]);
        assert_eq!(texts(&entries, "TXXX:CATALOGNUMBER"), ["CDP 7 81409 2"]);
        assert_eq!(texts(&entries, "COMM:eng:"), ["bought at the shop"]);
    }

    #[test]
    fn an_mp3_change_keeps_the_frames_it_was_not_about_and_the_tag_version() {
        use id3::TagLike;
        let path = file("mp3-write", Codec::Mp3);
        let mut tag = id3::Tag::new();
        tag.set_title("Creep");
        tag.set_text("TPUB", "Parlophone");
        tag.add_frame(id3::frame::Comment {
            lang: "eng".into(),
            description: String::new(),
            text: "bought at the shop".into(),
        });
        tag.write_to_path(&path, id3::Version::Id3v23).unwrap();
        let before = read(&path).unwrap();

        let mut after: Vec<Entry> =
            before.iter().filter(|e| e.key != "COMM:eng:").cloned().collect();
        after.push(Entry::text("COMM:eng:", "a gift"));
        after.push(Entry::text("TXXX:MOOD", "late"));
        after.push(Entry::text("TKEY", "8A"));
        write(&path, &changes(&before, &after)).unwrap();

        let tag = id3::Tag::read_from_path(&path).unwrap();
        assert_eq!(tag.version(), id3::Version::Id3v23);
        let entries = read(&path).unwrap();
        assert_eq!(texts(&entries, "TIT2"), ["Creep"]);
        assert_eq!(texts(&entries, "TPUB"), ["Parlophone"]);
        assert_eq!(texts(&entries, "COMM:eng:"), ["a gift"]);
        assert_eq!(texts(&entries, "TXXX:MOOD"), ["late"]);
        assert_eq!(texts(&entries, "TKEY"), ["8A"]);
    }

    #[test]
    fn an_untagged_mp3_has_no_entries_and_can_be_given_some() {
        let path = file("mp3-bare", Codec::Mp3);
        assert!(read(&path).unwrap().is_empty());
        write(&path, &[Change { key: "TIT2".into(), was: vec![], now: vec!["Creep".into()] }])
            .unwrap();
        assert_eq!(texts(&read(&path).unwrap(), "TIT2"), ["Creep"]);
    }

    #[test]
    fn only_keys_whose_text_differs_are_changes() {
        let before = vec![
            Entry::text("TITLE", "Creep"),
            Entry::text("ARTIST", "One"),
            Entry { key: "PICTURE".into(), value: Value::Other("front cover".into()) },
        ];
        let after = vec![Entry::text("TITLE", "Creep"), Entry::text("ARTIST", "Two")];
        assert_eq!(
            changes(&before, &after),
            [Change { key: "ARTIST".into(), was: vec!["One".into()], now: vec!["Two".into()] }]
        );
    }

    #[test]
    fn a_key_the_format_cannot_hold_is_refused_in_words() {
        assert!(check_key(TagKind::Id3, "TPUB").is_ok());
        assert!(check_key(TagKind::Id3, "TXXX:mood").is_ok());
        assert!(check_key(TagKind::Id3, "COMM:eng:").is_ok());
        assert!(check_key(TagKind::Id3, "APIC").is_err());
        assert!(check_key(TagKind::Id3, "label").is_err());
        assert!(check_key(TagKind::Flac, "MY=KEY").is_err());
        assert!(check_key(TagKind::Flac, "LABEL").is_ok());
        assert!(check_key(TagKind::Mp4, "\u{a9}cmt").is_ok());
        assert!(check_key(TagKind::Mp4, "----:com.apple.iTunes:LABEL").is_ok());
        assert!(check_key(TagKind::Mp4, "toolong").is_err());
        assert!(check_key(TagKind::Ogg, "TITLE").is_err());
    }

    #[test]
    fn familiar_keys_have_plain_names_in_every_format() {
        assert_eq!(label("TIT2"), Some("Title"));
        assert_eq!(label("title"), Some("Title"));
        assert_eq!(label("\u{a9}nam"), Some("Title"));
        assert_eq!(label("TXXX:INITIALKEY"), Some("Key"));
        assert_eq!(label("----:com.apple.iTunes:LABEL"), Some("Label"));
        assert_eq!(label("COMM:eng:"), Some("Comment"));
        assert_eq!(label("MUSICBRAINZ_TRACKID"), None);
    }

    #[test]
    fn a_fingerprint_is_known_in_every_format_and_the_acoustid_id_is_not_one() {
        assert!(is_fingerprint("ACOUSTID_FINGERPRINT"));
        assert!(is_fingerprint("TXXX:Acoustid Fingerprint"));
        assert!(is_fingerprint("----:com.apple.iTunes:Acoustid Fingerprint"));
        assert!(!is_fingerprint("ACOUSTID_ID"));
        assert!(!is_fingerprint("TXXX:Acoustid Id"));
    }
}
