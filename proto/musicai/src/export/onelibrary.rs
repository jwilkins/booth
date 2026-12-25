//! Writing the OneLibrary database, which is what the newer players read.
//!
//! # What this is
//!
//! `PIONEER/rekordbox/exportLibrary.db` is the library a CDJ-3000X, CDJ-1500X,
//! XDJ-AZ, XDJ-AN, OPUS-QUAD or OMNIS-DUO reads off a drive. Those players do
//! not fall back to `export.pdb`, and every older player reads only
//! `export.pdb`, so a drive that has to work in an unknown booth needs both —
//! which is what [`super::pdb`] and this module are for. Both are built from
//! the same [`Database`], on purpose: the two files disagreeing about what is
//! on the drive is the failure that firmware 3.30 turned into a room full of
//! DJs with no playlists, and the cheapest way not to have it is to have no
//! second source of truth.
//!
//! It is an ordinary SQLite database encrypted with SQLCipher 4 at its default
//! settings, under a passphrase that is fixed and identical on every drive in
//! the world, and that this build carries — see
//! [`crate::rekordbox::BUNDLED_ONELIBRARY_KEY`]. The encryption is not a
//! defence of anything and never was: it is what the file happens to be
//! wrapped in, and reading or writing one is a matter of using the same
//! wrapping rekordbox does.
//!
//! # Where the shape of it comes from
//!
//! AlphaTheta publishes no specification. `docs/onelibrary.md` sets out what is
//! known, from whom, and how sure it is; what matters here is which parts of
//! the file below are copied and which are reconstructed:
//!
//! - The **schema** is verbatim from a real rekordbox export (the fixture in
//!   rekordcrate's pull request), and agrees with two independent writers.
//! - The **browse menu** is the same twenty-seven entries, with the same kind
//!   codes and the same order, as the legacy database's own menu table — so it
//!   is generated from [`super::menu::COLUMNS`] rather than written out twice.
//!   That the two formats agree here was checked against a third party's copy
//!   of a real export, item for item.
//! - The **category and sort rows** come from [`super::menu`] as well, and are
//!   the legacy database's tables 17 and 18 in another shape: the same ids,
//!   columns, visible set and order, which both real exports carry and both
//!   working writers reproduce. They decide what the browse screen offers.
//! - The **`cue` table is left empty**, because rekordbox leaves it empty. The
//!   cues a player shows come from the analysis files, exactly as they do on a
//!   legacy drive.
//! - `analysedBits` and `contentLink` are the values a writer whose drive
//!   played on a CDJ-3000 used. Real exports carry other values whose meaning
//!   nobody has established.
//!
//! # What has and has not been seen on a player
//!
//! A CDJ-3000X has read a drive this wrote: the playlists, the track list and
//! the key search all came up. That is the database — the part this module is
//! responsible for — and it is the first evidence any of it is right.
//!
//! It is not the whole drive, but it is more of it than it was. **The
//! waveforms come up instantly**, which was the open question here and is now
//! answered: a player that had measured its own would have paused to do it, so
//! the analysis files are being read rather than recomputed. That also settles
//! the directory naming — the hash in `docs/onelibrary.md` §5.1 is the name
//! the player looks under, and `analysisDataFilePath` is decoration.
//!
//! A CDJ-3000 plays one too, from the legacy database beside it. It used to
//! reboot loading a track, and a CDJ-3000X drew the browse column's preview in
//! monochrome: both were the three-band waveform bytes, written on a 0–255
//! scale in a format that stops at 127. See [`super::waveform`] and §6 of
//! `docs/onelibrary-gist.md`.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

use super::menu::{CATEGORIES, COLUMNS, SORTS};
use super::pdb::{Database, Track};

/// Where the database goes on the drive.
pub const DRIVE_PATH: &str = "/PIONEER/rekordbox/exportLibrary.db";

/// Where to look for the key when none was passed in.
pub const KEY_ENV: &str = "ONELIBRARY_KEY";

/// The schema, as a real rekordbox export declares it.
///
/// Copied statement for statement, including the two misspellings
/// (`isComplation`, `OutFileOffsetInBlock`), because a column named something
/// else is a column a player does not find. Twenty-two tables and four indexes.
pub const SCHEMA: &str = "\
CREATE TABLE content(content_id integer primary key, title varchar, titleForSearch varchar, \
subtitle varchar, bpmx100 integer, length integer, trackNo integer, discNo integer, \
artist_id_artist integer, artist_id_remixer integer, artist_id_originalArtist integer, \
artist_id_composer integer, artist_id_lyricist integer, album_id integer, genre_id integer, \
label_id integer, key_id integer, color_id integer, image_id integer, djComment varchar, \
rating integer, releaseYear integer, releaseDate varchar, dateCreated varchar, \
dateAdded varchar, path varchar, fileName varchar, fileSize integer, fileType integer, \
bitrate integer, bitDepth integer, samplingRate integer, isrc varchar, djPlayCount integer, \
isHotCueAutoLoadOn integer, isKuvoDeliverStatusOn integer, kuvoDeliveryComment varchar, \
masterDbId integer, masterContentId integer, analysisDataFilePath varchar, \
analysedBits integer, contentLink integer, hasModified integer, cueUpdateCount integer, \
analysisDataUpdateCount integer, informationUpdateCount integer);
CREATE TABLE genre(genre_id integer primary key, name varchar);
CREATE TABLE artist(artist_id integer primary key, name varchar, nameForSearch varchar);
CREATE TABLE album(album_id integer primary key, name varchar, artist_id integer, \
image_id integer, isComplation integer, nameForSearch varchar);
CREATE TABLE label(label_id integer primary key, name varchar);
CREATE TABLE key(key_id integer primary key, name varchar);
CREATE TABLE color(color_id integer primary key, name varchar);
CREATE TABLE image(image_id integer primary key, path varchar);
CREATE TABLE playlist(playlist_id integer primary key, sequenceNo integer, name varchar, \
image_id integer, attribute integer, playlist_id_parent integer);
CREATE TABLE playlist_content(playlist_id integer, content_id integer, sequenceNo integer);
CREATE TABLE history(history_id integer primary key, sequenceNo integer, name varchar, \
attribute integer, history_id_parent integer);
CREATE TABLE history_content(history_id integer, content_id integer, sequenceNo integer);
CREATE TABLE hotCueBankList(hotCueBankList_id integer primary key, sequenceNo integer, \
name varchar, image_id integer, attribute integer, hotCueBankList_id_parent integer);
CREATE TABLE hotCueBankList_cue(hotCueBankList_id integer, cue_id integer, sequenceNo integer);
CREATE TABLE cue(cue_id integer primary key, content_id integer, kind integer, \
colorTableIndex integer, cueComment varchar, isActiveLoop integer, beatLoopNumerator integer, \
beatLoopDenominator integer, inUsec integer, outUsec integer, in150FramePerSec integer, \
out150FramePerSec integer, inMpegFrameNumber integer, outMpegFrameNumber integer, \
inMpegAbs integer, outMpegAbs integer, inDecodingStartFramePosition integer, \
outDecodingStartFramePosition integer, inFileOffsetInBlock integer, \
OutFileOffsetInBlock integer, inNumberOfSampleInBlock integer, \
outNumberOfSampleInBlock integer);
CREATE TABLE myTag(myTag_id integer primary key, sequenceNo integer, name varchar, \
attribute integer, myTag_id_parent integer);
CREATE TABLE myTag_content(myTag_id integer, content_id integer);
CREATE TABLE menuItem(menuItem_id integer primary key, kind integer, name varchar);
CREATE TABLE category(category_id integer primary key, menuItem_id integer, \
sequenceNo integer, isVisible integer);
CREATE TABLE sort(sort_id integer primary key, menuItem_id integer, sequenceNo integer, \
isVisible integer, isSelectedAsSubColumn integer);
CREATE TABLE property(deviceName varchar, dbVersion varchar, numberOfContents integer, \
createdDate varchar, backGroundColorType integer, myTagMasterDBID integer);
CREATE TABLE recommendedLike(content_id_1 integer, content_id_2 integer, rating integer, \
createdDate integer);
CREATE INDEX index_playlist_content_playlist_id on playlist_content(playlist_id);
CREATE INDEX index_myTag_content_myTag_id on myTag_content(myTag_id);
CREATE INDEX index_myTag_content_content_id on myTag_content(content_id);
CREATE INDEX index_hotCueBankList_cue_hotCueBankList_id on hotCueBankList_cue(hotCueBankList_id);
";

/// The version every export written since 2023 declares.
const DB_VERSION: &str = "1000";

/// The eight colours, in the order their ids run. Same list as the legacy
/// database's, because it is the same palette on the same players.
const COLORS: [&str; 8] = ["Pink", "Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple"];

/// The twenty-four keys, in the order their ids run: twelve major, then twelve
/// minor. A player shows this name, so the spelling is rekordbox's rather than
/// whatever the library happens to use.
const KEYS: [&str; 24] = [
    "C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B", "Cm", "C#m", "Dm", "Ebm",
    "Em", "Fm", "F#m", "Gm", "Abm", "Am", "Bbm", "Bm",
];

/// Camelot wheel positions to key ids, so a library that thinks in "8A" writes
/// the row a player will read as "Am".
const CAMELOT: [(&str, i64); 24] = [
    ("1A", 21),
    ("1B", 12),
    ("2A", 16),
    ("2B", 7),
    ("3A", 23),
    ("3B", 2),
    ("4A", 18),
    ("4B", 9),
    ("5A", 13),
    ("5B", 5),
    ("6A", 20),
    ("6B", 11),
    ("7A", 15),
    ("7B", 6),
    ("8A", 22),
    ("8B", 1),
    ("9A", 17),
    ("9B", 8),
    ("10A", 24),
    ("10B", 3),
    ("11A", 19),
    ("11B", 10),
    ("12A", 14),
    ("12B", 4),
];

/// rekordbox's own four My Tag groups, and nothing under them.
///
/// A drive this program writes has no My Tags on it — the collection has no
/// such thing yet — so the groups are here for the player's tag editor to hang
/// its own on, and the tags themselves are the user's to make.
const MY_TAG_GROUPS: [(i64, &str); 4] =
    [(1, "Genre"), (2, "Components"), (3, "Situation"), (4, "Untitled Column")];

/// A fully analysed track, as the writer whose drive played on a CDJ-3000
/// marked one. Real exports have been reported carrying other values, and
/// nobody has established what the bits mean.
const ANALYSED: i64 = 105;

/// The environment variable that overrides it, for finding out what the bits
/// mean on hardware.
pub const ANALYSED_BITS_VAR: &str = "BOOTH_ANALYSED_BITS";

/// What to write in each track's `analysedBits`.
///
/// Settable because it is the one field on a content row that is both
/// undetermined and known to change what a player does with the analysis
/// files: told a track is analysed, a CDJ does not re-measure it, and simply
/// shows nothing where an analysis it will not read would have gone. A drive
/// takes minutes to write and the only way to learn what a bit means is to try
/// it on a deck, so this can be changed without a rebuild — by
/// `--analysed-bits` on the command line, or by `BOOTH_ANALYSED_BITS` for the
/// window, which has no control for it and should not grow one for a number
/// nobody has established the meaning of.
pub fn analysed_bits(asked: Option<i64>) -> i64 {
    asked.or_else(|| std::env::var(ANALYSED_BITS_VAR).ok()?.trim().parse().ok()).unwrap_or(ANALYSED)
}

/// Whether this looks like the key for the *other* encrypted rekordbox
/// database.
///
/// `master.db`'s key is sixty-four hex digits; this one is sixty-four
/// characters of ordinary text. Somebody who has been reading their own
/// library will have the first one to hand, and writing a drive with it
/// produces a file that is perfectly valid, encrypted with the wrong key, and
/// silently unreadable by every player — which is worth one comparison to
/// avoid.
pub fn is_the_other_key(key: &str) -> bool {
    key.len() == 64 && key.chars().all(|c| c.is_ascii_hexdigit())
}

/// Build the database, and hand back the bytes to put on the drive.
///
/// SQLCipher writes files, not buffers, so this builds one in a temporary
/// place and reads it back — which also means the drive never sees a
/// half-written database, and that a FAT image gets the same bytes a folder
/// does.
pub fn to_bytes(
    database: &Database,
    key: &str,
    device_name: &str,
    analysed_bits: i64,
) -> Result<Vec<u8>> {
    if key.trim().is_empty() {
        bail!("no OneLibrary key");
    }
    if is_the_other_key(key) {
        bail!(
            "that is the master.db key, not the OneLibrary one — they are different keys, and \
             a drive written with the wrong one is unreadable by every player"
        );
    }

    let scratch = Scratch::new()?;
    {
        let connection = Connection::open(&scratch.path)
            .with_context(|| format!("creating {}", scratch.path.display()))?;
        connection
            .execute_batch(&format!("PRAGMA key = '{}'", key.replace('\'', "''")))
            .context("setting the key")?;
        // Everything in the one file. rekordbox leaves most of a fresh export
        // in a write-ahead log beside the database and checkpoints it when the
        // drive is ejected; a drive that is unplugged before that looks empty
        // to a player. Journalling in the file we are about to copy has the
        // same end state with nothing to forget.
        connection.execute_batch("PRAGMA journal_mode = DELETE").context("journal mode")?;
        connection.execute_batch(SCHEMA).context("creating the tables")?;
        fill(&connection, database, device_name, analysed_bits)?;
    }

    let bytes = std::fs::read(&scratch.path)
        .with_context(|| format!("reading back {}", scratch.path.display()))?;
    Ok(bytes)
}

/// A drive's OneLibrary database with tracks added to it, and nothing else
/// changed.
///
/// The partner of [`super::pdb::add_to`], and for the same reason: the file on
/// a drive rekordbox wrote holds a great deal this program does not write, and
/// adding to it in place keeps every row of that. The tracks keep the ids the
/// legacy database gives them, so the two still describe one drive; an id
/// already taken here is refused rather than written over, because that is the
/// two databases disagreeing about what is on the drive.
///
/// Names already in a lookup table are matched without regard to case, as
/// [`fill`] matches them, and new ones are numbered after the highest id there.
pub fn add_to(
    existing: &[u8],
    key: &str,
    tracks: &[Track],
    playlist: &str,
    analysed_bits: i64,
) -> Result<Vec<u8>> {
    changed(existing, key, |connection| append(connection, tracks, playlist, analysed_bits))
}

/// A drive's OneLibrary database with the change [`super::keep`] settled on
/// made to it, and nothing else touched. The partner of [`super::pdb::merge`].
pub fn merge(
    existing: &[u8],
    key: &str,
    change: &super::keep::Settled,
    analysed_bits: i64,
) -> Result<Vec<u8>> {
    changed(existing, key, |connection| {
        connection.execute_batch("BEGIN")?;
        for id in &change.gone_tracks {
            // Its cues go even when the track is being replaced: they are the
            // ones from the write before, and what this one says is in the
            // analysis files.
            connection.execute(
                "DELETE FROM hotCueBankList_cue WHERE cue_id IN \
                 (SELECT cue_id FROM cue WHERE content_id = ?1)",
                params![id],
            )?;
            connection.execute("DELETE FROM cue WHERE content_id = ?1", params![id])?;
            connection.execute("DELETE FROM content WHERE content_id = ?1", params![id])?;
            if change.tracks.iter().any(|t| t.id == *id) {
                continue;
            }
            for table in ["playlist_content", "history_content", "myTag_content"] {
                connection
                    .execute(&format!("DELETE FROM {table} WHERE content_id = ?1"), params![id])?;
            }
            connection.execute(
                "DELETE FROM recommendedLike WHERE content_id_1 = ?1 OR content_id_2 = ?1",
                params![id],
            )?;
        }
        for id in &change.gone_playlists {
            connection
                .execute("DELETE FROM playlist_content WHERE playlist_id = ?1", params![id])?;
            connection.execute("DELETE FROM playlist WHERE playlist_id = ?1", params![id])?;
        }
        append_tracks(connection, &change.tracks, analysed_bits)?;
        for playlist in &change.playlists {
            insert_playlist(connection, playlist)?;
        }
        connection
            .execute("UPDATE property SET numberOfContents = (SELECT count(*) FROM content)", [])?;
        connection.execute_batch("COMMIT")?;
        Ok(())
    })
}

/// The tracks and playlists in a OneLibrary database held as bytes.
pub fn library_in(existing: &[u8], key: &str) -> Result<crate::rekordbox::pdb::Library> {
    let scratch = Scratch::new()?;
    std::fs::write(&scratch.path, existing)
        .with_context(|| format!("writing {}", scratch.path.display()))?;
    crate::rekordbox::onelibrary::library(&crate::rekordbox::open(&scratch.path, key)?)
}

/// Open a copy of a database, change it, and hand back what it became.
fn changed(
    existing: &[u8],
    key: &str,
    change: impl FnOnce(&Connection) -> Result<()>,
) -> Result<Vec<u8>> {
    let scratch = Scratch::new()?;
    std::fs::write(&scratch.path, existing)
        .with_context(|| format!("writing {}", scratch.path.display()))?;
    {
        let connection = Connection::open(&scratch.path)
            .with_context(|| format!("opening {}", scratch.path.display()))?;
        connection
            .execute_batch(&format!("PRAGMA key = '{}'", key.replace('\'', "''")))
            .context("setting the key")?;
        connection
            .query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get::<_, i64>(0))
            .context("the key did not open the drive's OneLibrary database")?;
        connection.execute_batch("PRAGMA journal_mode = DELETE").context("journal mode")?;
        change(&connection)?;
    }
    let bytes = std::fs::read(&scratch.path)
        .with_context(|| format!("reading back {}", scratch.path.display()))?;
    Ok(bytes)
}

/// The highest track id a drive's OneLibrary database uses, so that a write
/// adding to both databases can number its tracks past both.
pub fn highest_content_id(existing: &[u8], key: &str) -> Result<u32> {
    let scratch = Scratch::new()?;
    std::fs::write(&scratch.path, existing)
        .with_context(|| format!("writing {}", scratch.path.display()))?;
    let connection = crate::rekordbox::open(&scratch.path, key)?;
    let highest: i64 =
        connection
            .query_row("SELECT coalesce(max(content_id), 0) FROM content", [], |row| row.get(0))?;
    Ok(u32::try_from(highest).unwrap_or(u32::MAX))
}

fn append(
    connection: &Connection,
    tracks: &[Track],
    playlist: &str,
    analysed_bits: i64,
) -> Result<()> {
    connection.execute_batch("BEGIN")?;
    append_tracks(connection, tracks, analysed_bits)?;

    if !tracks.is_empty() {
        let found: Option<i64> = connection
            .query_row(
                "SELECT playlist_id FROM playlist WHERE name = ?1 AND attribute = 0 \
                 AND coalesce(playlist_id_parent, 0) = 0 ORDER BY playlist_id LIMIT 1",
                params![playlist],
                |row| row.get(0),
            )
            .optional()?;
        let id = match found {
            Some(id) => id,
            None => {
                let id: i64 = connection.query_row(
                    "SELECT coalesce(max(playlist_id), 0) + 1 FROM playlist",
                    [],
                    |row| row.get(0),
                )?;
                let sequence: i64 = connection.query_row(
                    "SELECT coalesce(max(sequenceNo), 0) + 1 FROM playlist \
                     WHERE coalesce(playlist_id_parent, 0) = 0",
                    [],
                    |row| row.get(0),
                )?;
                connection.execute(
                    "INSERT INTO playlist (playlist_id, sequenceNo, name, image_id, attribute, \
                     playlist_id_parent) VALUES (?1, ?2, ?3, 0, 0, 0)",
                    params![id, sequence, playlist],
                )?;
                id
            }
        };
        let after: i64 = connection.query_row(
            "SELECT coalesce(max(sequenceNo), 0) FROM playlist_content WHERE playlist_id = ?1",
            params![id],
            |row| row.get(0),
        )?;
        for (n, track) in tracks.iter().enumerate() {
            connection.execute(
                "INSERT INTO playlist_content (playlist_id, content_id, sequenceNo) \
                 VALUES (?1, ?2, ?3)",
                params![id, track.id, after + n as i64 + 1],
            )?;
        }
    }

    connection
        .execute("UPDATE property SET numberOfContents = (SELECT count(*) FROM content)", [])?;
    connection.execute_batch("COMMIT")?;
    Ok(())
}

fn append_tracks(connection: &Connection, tracks: &[Track], analysed_bits: i64) -> Result<()> {
    let today: String = connection.query_row("SELECT date('now')", [], |row| row.get(0))?;
    for track in tracks {
        let taken: i64 = connection.query_row(
            "SELECT count(*) FROM content WHERE content_id = ?1",
            params![track.id],
            |row| row.get(0),
        )?;
        if taken > 0 {
            bail!(
                "track id {} is already in the drive's OneLibrary database, so its two \
                 databases disagree about what is on it",
                track.id
            );
        }
        let artist_id = named(connection, "artist", &track.artist, |id, name| {
            connection.execute(
                "INSERT INTO artist (artist_id, name, nameForSearch) VALUES (?1, ?2, ?3)",
                params![id, name, name.to_lowercase()],
            )
        })?;
        let album_id = named(connection, "album", &track.album, |id, name| {
            connection.execute(
                "INSERT INTO album (album_id, name, artist_id, image_id, isComplation, \
                 nameForSearch) VALUES (?1, ?2, ?3, 0, 0, ?4)",
                params![id, name, artist_id, name.to_lowercase()],
            )
        })?;
        let genre_id = named(connection, "genre", &track.genre, |id, name| {
            connection
                .execute("INSERT INTO genre (genre_id, name) VALUES (?1, ?2)", params![id, name])
        })?;
        let label_id = named(connection, "label", &track.label, |id, name| {
            connection
                .execute("INSERT INTO label (label_id, name) VALUES (?1, ?2)", params![id, name])
        })?;
        insert_track(
            connection,
            track,
            &today,
            Links { artist_id, album_id, genre_id, label_id },
            analysed_bits,
        )?;
    }
    Ok(())
}

/// The id of `name` in one of the lookup tables, inserting it with the next
/// free id when it is not there. Blank is no row at all, which is id 0.
fn named(
    connection: &Connection,
    table: &str,
    name: &str,
    insert: impl Fn(i64, &str) -> rusqlite::Result<usize>,
) -> Result<i64> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(0);
    }
    // `table` is one of four names written in this file, never input.
    let found: Option<i64> = connection
        .query_row(
            &format!("SELECT {table}_id FROM {table} WHERE lower(name) = lower(?1) LIMIT 1"),
            params![name],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        return Ok(id);
    }
    let id: i64 = connection.query_row(
        &format!("SELECT coalesce(max({table}_id), 0) + 1 FROM {table}"),
        [],
        |row| row.get(0),
    )?;
    insert(id, name)?;
    Ok(id)
}

/// Everything that goes in the file, in one transaction.
fn fill(
    connection: &Connection,
    database: &Database,
    device_name: &str,
    analysed_bits: i64,
) -> Result<()> {
    let today: String = connection.query_row("SELECT date('now')", [], |row| row.get(0))?;

    connection.execute_batch("BEGIN")?;
    seed(connection)?;

    // The lookups, before the tracks that point at them. Case-insensitively
    // deduplicated, because "Peverelist" and "peverelist" are one artist to
    // everyone except a string comparison.
    let artists = Lookup::build(database.tracks.iter().map(|t| t.artist.as_str()));
    let genres = Lookup::build(database.tracks.iter().map(|t| t.genre.as_str()));
    let labels = Lookup::build(database.tracks.iter().map(|t| t.label.as_str()));
    let albums = Lookup::build(database.tracks.iter().map(|t| t.album.as_str()));

    for (name, id) in artists.rows() {
        connection.execute(
            "INSERT INTO artist (artist_id, name, nameForSearch) VALUES (?1, ?2, ?3)",
            params![id, name, name.to_lowercase()],
        )?;
    }
    for (name, id) in genres.rows() {
        connection
            .execute("INSERT INTO genre (genre_id, name) VALUES (?1, ?2)", params![id, name])?;
    }
    for (name, id) in labels.rows() {
        connection
            .execute("INSERT INTO label (label_id, name) VALUES (?1, ?2)", params![id, name])?;
    }
    // An album belongs to an artist, and which one is a question a track
    // answers: the first track that names the album says whose it is.
    let mut album_artist: HashMap<i64, i64> = HashMap::new();
    for track in &database.tracks {
        if let (Some(album), Some(artist)) = (albums.get(&track.album), artists.get(&track.artist))
        {
            album_artist.entry(album).or_insert(artist);
        }
    }
    for (name, id) in albums.rows() {
        connection.execute(
            "INSERT INTO album (album_id, name, artist_id, image_id, isComplation, nameForSearch) \
             VALUES (?1, ?2, ?3, 0, 0, ?4)",
            params![id, name, album_artist.get(&id).copied().unwrap_or(0), name.to_lowercase()],
        )?;
    }

    for track in &database.tracks {
        insert_track(
            connection,
            track,
            &today,
            Links {
                artist_id: artists.get(&track.artist).unwrap_or(0),
                album_id: albums.get(&track.album).unwrap_or(0),
                genre_id: genres.get(&track.genre).unwrap_or(0),
                label_id: labels.get(&track.label).unwrap_or(0),
            },
            analysed_bits,
        )?;
    }

    for playlist in &database.playlists {
        insert_playlist(connection, playlist)?;
    }

    connection.execute(
        "INSERT INTO property (deviceName, dbVersion, numberOfContents, createdDate, \
         backGroundColorType, myTagMasterDBID) VALUES (?1, ?2, ?3, ?4, 0, 0)",
        params![device_name, DB_VERSION, database.tracks.len() as i64, today],
    )?;
    connection.execute_batch("COMMIT")?;
    Ok(())
}

fn insert_playlist(connection: &Connection, playlist: &super::pdb::Playlist) -> Result<()> {
    connection.execute(
        "INSERT INTO playlist (playlist_id, sequenceNo, name, image_id, attribute, \
             playlist_id_parent) VALUES (?1, ?2, ?3, 0, ?4, ?5)",
        params![
            playlist.id,
            playlist.sort_order,
            playlist.name,
            i64::from(playlist.is_folder),
            playlist.parent_id
        ],
    )?;
    for (n, id) in playlist.track_ids.iter().enumerate() {
        connection.execute(
            "INSERT INTO playlist_content (playlist_id, content_id, sequenceNo) \
                 VALUES (?1, ?2, ?3)",
            params![playlist.id, id, n as i64 + 1],
        )?;
    }
    Ok(())
}

/// The rows a track's own row points at, already interned.
///
/// Together rather than as four more arguments: they are one thing — where
/// this track sits among the names the database keeps once each — and passing
/// them separately is four chances to hand `album_id` the genre.
struct Links {
    artist_id: i64,
    album_id: i64,
    genre_id: i64,
    label_id: i64,
}

/// One track's row. Forty-six columns, in the order a real export declares
/// them.
fn insert_track(
    connection: &Connection,
    track: &Track,
    today: &str,
    links: Links,
    analysed_bits: i64,
) -> Result<()> {
    let Links { artist_id, album_id, genre_id, label_id } = links;
    let added = match track.date_added.is_empty() {
        true => today,
        false => track.date_added.as_str(),
    };
    let file_name = track.file_path.rsplit('/').next().unwrap_or(&track.file_path);
    connection.execute(
        "INSERT INTO content (\
            content_id, title, titleForSearch, subtitle, bpmx100, length, trackNo, discNo, \
            artist_id_artist, artist_id_remixer, artist_id_originalArtist, artist_id_composer, \
            artist_id_lyricist, album_id, genre_id, label_id, key_id, color_id, image_id, \
            djComment, rating, releaseYear, releaseDate, dateCreated, dateAdded, path, \
            fileName, fileSize, fileType, bitrate, bitDepth, samplingRate, isrc, djPlayCount, \
            isHotCueAutoLoadOn, isKuvoDeliverStatusOn, kuvoDeliveryComment, masterDbId, \
            masterContentId, analysisDataFilePath, analysedBits, contentLink, hasModified, \
            cueUpdateCount, analysisDataUpdateCount, informationUpdateCount) \
         VALUES (?1, ?2, ?3, '', ?4, ?5, ?6, ?7, ?8, 0, 0, 0, 0, ?9, ?10, ?11, ?12, ?13, 0, \
            ?14, ?15, ?16, '', ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, '', ?26, 0, 0, '', \
            0, 0, ?27, ?28, 0, 0, 0, 0, 0)",
        params![
            track.id,
            track.title,
            track.title.to_lowercase(),
            track.tempo_x100,
            track.duration_secs,
            track.track_number,
            track.disc_number,
            artist_id,
            album_id,
            genre_id,
            label_id,
            key_id(&track.key).unwrap_or(0),
            i64::from(track.color_id),
            track.comment,
            track.rating,
            track.year,
            added,
            added,
            track.file_path,
            file_name,
            track.file_size,
            file_type(&track.file_path),
            track.bitrate,
            track.sample_depth,
            track.sample_rate,
            track.play_count,
            track.analyze_path,
            analysed_bits,
        ],
    )?;
    Ok(())
}

/// The rows every drive carries whatever is on it: the palette, the keys, the
/// browse menu and the tag groups.
fn seed(connection: &Connection) -> Result<()> {
    for (i, name) in COLORS.iter().enumerate() {
        connection.execute(
            "INSERT INTO color (color_id, name) VALUES (?1, ?2)",
            params![i as i64 + 1, name],
        )?;
    }
    for (i, name) in KEYS.iter().enumerate() {
        connection.execute(
            "INSERT INTO key (key_id, name) VALUES (?1, ?2)",
            params![i as i64 + 1, name],
        )?;
    }
    for (i, (kind, name)) in COLUMNS.iter().enumerate() {
        // Wrapped the way rekordbox wraps them, which is how a player knows it
        // is looking at a label to translate rather than one to print.
        connection.execute(
            "INSERT INTO menuItem (menuItem_id, kind, name) VALUES (?1, ?2, ?3)",
            params![i as i64 + 1, kind, format!("\u{fffa}{name}\u{fffb}")],
        )?;
    }
    for category in CATEGORIES {
        connection.execute(
            "INSERT INTO category (category_id, menuItem_id, sequenceNo, isVisible) \
             VALUES (?1, ?2, ?3, ?4)",
            params![category.id, category.column as i64 + 1, category.position, category.visible],
        )?;
    }
    for sort in SORTS {
        connection.execute(
            "INSERT INTO sort (sort_id, menuItem_id, sequenceNo, isVisible, \
             isSelectedAsSubColumn) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![sort.id, sort.column as i64 + 1, sort.position, sort.visible, sort.sub_column],
        )?;
    }
    for (id, name) in MY_TAG_GROUPS {
        connection.execute(
            "INSERT INTO myTag (myTag_id, sequenceNo, name, attribute, myTag_id_parent) \
             VALUES (?1, ?2, ?3, 1, 0)",
            params![id, id, name],
        )?;
    }
    Ok(())
}

/// The id of a key named either way round, or `None` for anything else.
///
/// A library that stores "8A" and one that stores "Am" mean the same key, and
/// a player only knows the second. Anything unrecognised is no key rather than
/// a wrong one.
pub fn key_id(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let upper = text.to_uppercase();
    if let Some((_, id)) = CAMELOT.iter().find(|(name, _)| *name == upper) {
        return Some(*id);
    }
    KEYS.iter().position(|name| name.eq_ignore_ascii_case(text)).map(|i| i as i64 + 1)
}

/// The code a player expects for a container, from its extension.
///
/// The one field in the row where the published sources disagree: these are
/// the codes three writers and `pyrekordbox`'s own enumeration use, and one
/// other library's enumeration says something different. Nobody has published
/// the codes read back out of a real export beside the files they describe.
pub fn file_type(path: &str) -> i64 {
    let lower = path.to_lowercase();
    match () {
        _ if lower.ends_with(".mp3") => 1,
        _ if lower.ends_with(".m4a") || lower.ends_with(".aac") => 4,
        _ if lower.ends_with(".flac") => 5,
        _ if lower.ends_with(".wav") => 11,
        _ if lower.ends_with(".aif") || lower.ends_with(".aiff") => 12,
        _ => 0,
    }
}

/// Names to ids, one id per distinct name, blanks skipped.
struct Lookup {
    ids: HashMap<String, i64>,
    order: Vec<(String, i64)>,
}

impl Lookup {
    fn build<'a>(names: impl Iterator<Item = &'a str>) -> Self {
        let mut lookup = Lookup { ids: HashMap::new(), order: Vec::new() };
        for name in names {
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            let folded = name.to_lowercase();
            if lookup.ids.contains_key(&folded) {
                continue;
            }
            let id = lookup.order.len() as i64 + 1;
            lookup.ids.insert(folded, id);
            lookup.order.push((name.to_string(), id));
        }
        lookup
    }

    fn get(&self, name: &str) -> Option<i64> {
        self.ids.get(&name.trim().to_lowercase()).copied()
    }

    fn rows(&self) -> impl Iterator<Item = (&str, i64)> {
        self.order.iter().map(|(name, id)| (name.as_str(), *id))
    }
}

/// A file to build in and then take away, including the journal SQLite may
/// leave beside it.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new() -> Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let name = format!(
            "musicai-onelibrary-{}-{}-{}.db",
            std::process::id(),
            stamp,
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&path);
        Ok(Scratch { path })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        for side in ["-wal", "-shm", "-journal"] {
            let mut beside = self.path.clone().into_os_string();
            beside.push(side);
            let _ = std::fs::remove_file(PathBuf::from(beside));
        }
    }
}

/// What a written database says, read back the way a reader would read it.
///
/// The export is not finished until this works: the bytes go on the drive, and
/// then they come off it again and get opened, keyed and counted. A database
/// that only this program's writer can read is not evidence of anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub tables: usize,
    pub tracks: i64,
    pub playlists: i64,
    pub entries: i64,
}

/// Open a OneLibrary database held in memory and say what is in it.
pub fn inspect(bytes: &[u8], key: &str) -> Result<Summary> {
    let scratch = Scratch::new()?;
    std::fs::write(&scratch.path, bytes)
        .with_context(|| format!("writing {}", scratch.path.display()))?;
    let connection = crate::rekordbox::open(&scratch.path, key)?;
    let count = |sql: &str| -> Result<i64> {
        Ok(connection.query_row(sql, [], |row| row.get::<_, i64>(0))?)
    };
    Ok(Summary {
        tables: crate::rekordbox::tables(&connection)?.len(),
        tracks: count("SELECT count(*) FROM content")?,
        playlists: count("SELECT count(*) FROM playlist")?,
        entries: count("SELECT count(*) FROM playlist_content")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::pdb::{Database, Playlist, Track};

    /// Not the real one, on purpose: SQLCipher takes any passphrase, and what
    /// these tests check is that what was written reads back. Using the real
    /// key here would test the same thing while making every fixture a file
    /// that opens in rekordbox, which is not what a test is for.
    const KEY: &str = "a-key-that-is-not-the-real-one";

    fn a_track(id: u32, title: &str, artist: &str) -> Track {
        Track {
            id,
            title: title.into(),
            artist: artist.into(),
            album: "Livity Sound".into(),
            genre: "Techno".into(),
            label: "Livity".into(),
            key: "8A".into(),
            comment: "a comment".into(),
            file_path: format!("/Contents/{artist}/{title}.flac"),
            analyze_path: format!("/PIONEER/USBANLZ/P{:03}/{id:08X}/ANLZ0000.DAT", id % 1000),
            tempo_x100: 12400,
            duration_secs: 321,
            sample_rate: 44100,
            sample_depth: 16,
            bitrate: 1411,
            file_size: 40_000_000,
            track_number: 2,
            disc_number: 1,
            year: 2019,
            rating: 4,
            color_id: 3,
            play_count: 7,
            date_added: "2026-09-03".into(),
            analyze_date: "2026-09-03".into(),
        }
    }

    fn a_database() -> Database {
        Database {
            tracks: vec![
                a_track(1, "Roll With The Punches", "Peverelist"),
                a_track(2, "Undulate", "Peverelist"),
            ],
            playlists: vec![Playlist::new(1, "A night", vec![1, 2])],
            ..Default::default()
        }
    }

    #[test]
    fn what_was_written_reads_back_through_a_reader_that_shares_no_code_with_it() {
        let bytes = to_bytes(&a_database(), KEY, "TESTSTICK", ANALYSED).unwrap();
        let summary = inspect(&bytes, KEY).unwrap();
        assert_eq!(summary.tables, 22, "a real export has twenty-two tables");
        assert_eq!(summary.tracks, 2);
        assert_eq!(summary.playlists, 1);
        assert_eq!(summary.entries, 2);
    }

    #[test]
    fn it_is_encrypted_rather_than_a_sqlite_file_with_a_password_on_it() {
        let bytes = to_bytes(&a_database(), KEY, "TESTSTICK", ANALYSED).unwrap();
        assert!(!bytes.starts_with(b"SQLite format 3"), "the header is not in the clear");
        assert!(inspect(&bytes, "some-other-key").is_err(), "another key must not open it");
        assert!(
            !bytes.windows(9).any(|w| w == b"Peverelist"[..9].as_ref()),
            "no track name is readable in the file"
        );
    }

    #[test]
    fn a_track_row_says_what_the_track_says() {
        let bytes = to_bytes(&a_database(), KEY, "TESTSTICK", ANALYSED).unwrap();
        let scratch = Scratch::new().unwrap();
        std::fs::write(&scratch.path, &bytes).unwrap();
        let connection = crate::rekordbox::open(&scratch.path, KEY).unwrap();

        let (title, bpm, path, analysis, file_type, rating, plays): (
            String,
            i64,
            String,
            String,
            i64,
            i64,
            i64,
        ) = connection
            .query_row(
                "SELECT title, bpmx100, path, analysisDataFilePath, fileType, rating, djPlayCount \
                 FROM content WHERE content_id = 1",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(title, "Roll With The Punches");
        assert_eq!(bpm, 12400, "centi-BPM, not BPM");
        assert_eq!(path, "/Contents/Peverelist/Roll With The Punches.flac");
        assert_eq!(analysis, "/PIONEER/USBANLZ/P001/00000001/ANLZ0000.DAT");
        assert_eq!(file_type, 5, "FLAC");
        assert_eq!(rating, 4, "stars, not the legacy format's 0/51/…/255");
        assert_eq!(plays, 7);

        // The key came in as Camelot and has to leave as something a player
        // can print.
        let key: String = connection
            .query_row(
                "SELECT key.name FROM content JOIN key ON key.key_id = content.key_id \
                 WHERE content_id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(key, "Am", "8A is A minor");
    }

    #[test]
    fn the_browse_menu_is_the_one_the_other_database_writes() {
        // Both databases describe the same menu to the same players. If these
        // two ever disagree it is because somebody changed one of them, which
        // is exactly the thing worth failing a build over.
        let bytes = to_bytes(&a_database(), KEY, "TESTSTICK", ANALYSED).unwrap();
        let scratch = Scratch::new().unwrap();
        std::fs::write(&scratch.path, &bytes).unwrap();
        let connection = crate::rekordbox::open(&scratch.path, KEY).unwrap();

        let mut statement =
            connection.prepare("SELECT kind, name FROM menuItem ORDER BY menuItem_id").unwrap();
        let rows: Vec<(i64, String)> = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(rows.len(), 27);
        assert_eq!(rows[0], (128, "\u{fffa}GENRE\u{fffb}".to_string()));
        assert_eq!(rows[22], (151, "\u{fffa}DJ PLAY COUNT\u{fffb}".to_string()));
        for (n, (kind, name)) in rows.iter().enumerate() {
            assert_eq!(*kind, i64::from(COLUMNS[n].0));
            assert_eq!(name, &format!("\u{fffa}{}\u{fffb}", COLUMNS[n].1));
        }

        let counts = |table: &str| -> i64 {
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0))
                .unwrap()
        };
        assert_eq!(counts("category"), 22);
        assert_eq!(counts("sort"), 17);
        assert_eq!(counts("color"), 8);
        assert_eq!(counts("key"), 24);
        assert_eq!(counts("cue"), 0, "rekordbox leaves this empty; the cues are in the ANLZ");
    }

    #[test]
    fn the_wrong_one_of_the_two_rekordbox_keys_is_refused_rather_than_written() {
        // A file encrypted with the master.db key is a valid file no player can
        // read, and the mistake is easy: this build carries both keys, so the
        // wrong one is always to hand.
        let hex = crate::rekordbox::BUNDLED_KEY;
        assert!(is_the_other_key(hex));
        assert!(!is_the_other_key(crate::rekordbox::BUNDLED_ONELIBRARY_KEY));
        assert!(!is_the_other_key(KEY));
        let refused = to_bytes(&a_database(), hex, "TESTSTICK", ANALYSED).unwrap_err().to_string();
        assert!(refused.contains("master.db key"), "{refused}");
    }

    #[test]
    fn a_key_reads_either_way_round_and_an_unknown_one_is_no_key() {
        assert_eq!(key_id("8A"), Some(22));
        assert_eq!(key_id("am"), Some(22));
        assert_eq!(key_id("Am"), Some(22));
        assert_eq!(key_id("12B"), Some(4));
        assert_eq!(key_id("Eb"), Some(4));
        assert_eq!(key_id(""), None);
        assert_eq!(key_id("H sharp"), None);
    }

    #[test]
    fn the_lookups_hold_one_row_per_name_however_it_was_capitalised() {
        let mut database = a_database();
        database.tracks[1].artist = "PEVERELIST".into();
        database.tracks[1].genre = String::new();
        let bytes = to_bytes(&database, KEY, "TESTSTICK", ANALYSED).unwrap();
        let scratch = Scratch::new().unwrap();
        std::fs::write(&scratch.path, &bytes).unwrap();
        let connection = crate::rekordbox::open(&scratch.path, KEY).unwrap();

        let artists: i64 =
            connection.query_row("SELECT count(*) FROM artist", [], |row| row.get(0)).unwrap();
        assert_eq!(artists, 1, "one artist, spelled two ways");
        let genres: i64 =
            connection.query_row("SELECT count(*) FROM genre", [], |row| row.get(0)).unwrap();
        assert_eq!(genres, 1, "a track with no genre adds no row");
        let orphan: i64 = connection
            .query_row("SELECT genre_id FROM content WHERE content_id = 2", [], |row| row.get(0))
            .unwrap();
        assert_eq!(orphan, 0, "and points at nothing rather than at somebody else's genre");
    }

    #[test]
    fn the_drive_says_how_many_tracks_are_on_it() {
        let bytes = to_bytes(&a_database(), KEY, "MYSTICK", ANALYSED).unwrap();
        let scratch = Scratch::new().unwrap();
        std::fs::write(&scratch.path, &bytes).unwrap();
        let connection = crate::rekordbox::open(&scratch.path, KEY).unwrap();
        let (name, version, contents): (String, String, i64) = connection
            .query_row("SELECT deviceName, dbVersion, numberOfContents FROM property", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .unwrap();
        assert_eq!(name, "MYSTICK");
        assert_eq!(version, "1000");
        assert_eq!(contents, 2);
    }

    #[test]
    fn a_folder_of_playlists_keeps_its_shape() {
        let database = Database {
            tracks: vec![a_track(1, "One", "Peverelist")],
            playlists: vec![
                Playlist::folder(1, "Nights"),
                Playlist {
                    id: 2,
                    parent_id: 1,
                    sort_order: 1,
                    name: "Late".into(),
                    is_folder: false,
                    track_ids: vec![1],
                },
            ],
            ..Default::default()
        };
        let bytes = to_bytes(&database, KEY, "TESTSTICK", ANALYSED).unwrap();
        let scratch = Scratch::new().unwrap();
        std::fs::write(&scratch.path, &bytes).unwrap();
        let connection = crate::rekordbox::open(&scratch.path, KEY).unwrap();
        let (attribute, parent): (i64, i64) = connection
            .query_row(
                "SELECT attribute, playlist_id_parent FROM playlist WHERE playlist_id = 2",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(attribute, 0, "a list, not a folder");
        assert_eq!(parent, 1, "inside the folder it was written in");
        let folder: i64 = connection
            .query_row("SELECT attribute FROM playlist WHERE playlist_id = 1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(folder, 1);
    }

    fn opened(bytes: &[u8]) -> (Scratch, Connection) {
        let scratch = Scratch::new().unwrap();
        std::fs::write(&scratch.path, bytes).unwrap();
        let connection = crate::rekordbox::open(&scratch.path, KEY).unwrap();
        (scratch, connection)
    }

    #[test]
    fn adding_keeps_every_track_and_puts_the_new_one_at_the_end_of_its_playlist() {
        let before = to_bytes(&a_database(), KEY, "USB", 105).unwrap();
        assert_eq!(highest_content_id(&before, KEY).unwrap(), 2);
        let after =
            add_to(&before, KEY, &[a_track(3, "Sirens", "peverelist")], "A night", 105).unwrap();

        let (_scratch, connection) = opened(&after);
        let column = |sql: &str| -> Vec<i64> {
            let mut statement = connection.prepare(sql).unwrap();
            statement.query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect()
        };
        assert_eq!(column("SELECT content_id FROM content ORDER BY content_id"), [1, 2, 3]);
        assert_eq!(
            column("SELECT content_id FROM playlist_content ORDER BY sequenceNo"),
            [1, 2, 3]
        );
        assert_eq!(column("SELECT count(*) FROM playlist"), [1], "a second playlist was made");
        assert_eq!(column("SELECT count(*) FROM artist"), [1], "the same artist twice");
        assert_eq!(column("SELECT numberOfContents FROM property"), [3]);
    }

    #[test]
    fn an_id_the_drive_already_uses_is_refused_rather_than_written_twice() {
        let before = to_bytes(&a_database(), KEY, "USB", 105).unwrap();
        let error = add_to(&before, KEY, &[a_track(2, "Again", "X")], "A night", 105).unwrap_err();
        assert!(format!("{error:#}").contains("disagree"), "{error:#}");
    }

    #[test]
    fn writing_without_a_key_writes_nothing() {
        assert!(to_bytes(&a_database(), "", "TESTSTICK", ANALYSED).is_err());
        assert!(to_bytes(&a_database(), "   ", "TESTSTICK", ANALYSED).is_err());
    }

    #[test]
    fn the_scratch_file_does_not_outlive_the_write() {
        let path = {
            let scratch = Scratch::new().unwrap();
            std::fs::write(&scratch.path, b"something").unwrap();
            scratch.path.clone()
        };
        assert!(!path.exists(), "a database left in the temp directory is somebody's library");
    }
}
