//! Reading `master.db` — rekordbox's library on your own machine.
//!
//! The schema moved between rekordbox 6 and 7 and will move again, so every
//! column is looked up rather than assumed: the table is asked what it has,
//! and anything missing is left empty instead of failing the import. A library
//! that comes across with no colours is worth having; one that refuses to come
//! across because a column was renamed is not.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// A whole rekordbox library, in terms that mean something outside rekordbox.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collection {
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
}

/// One track, as rekordbox had it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    /// rekordbox's own row id, which is what the playlists and cues point at.
    pub id: String,
    pub path: PathBuf,
    pub artist: String,
    pub title: String,
    pub album: String,
    pub genre: String,
    /// The Remixer field rekordbox's browser shows (`djmdContent.RemixerID`,
    /// a row of `djmdArtist`), or empty.
    pub remixer: String,
    pub year: Option<u32>,
    pub bpm: f64,
    /// Camelot or whatever rekordbox stored as the key's name.
    pub key: String,
    /// Stars, 0 to 5.
    pub rating: u8,
    pub comment: String,
    pub play_count: u32,
    pub duration_secs: f64,
    pub cues: Vec<Cue>,
    /// My Tags, which are rekordbox's nearest thing to this program's tags.
    pub my_tags: Vec<String>,
    /// `AnalysisDataPath` as rekordbox wrote it: `/PIONEER/USBANLZ/…/ANLZ0000.DAT`,
    /// relative to the `share` folder beside `master.db`. Empty when the track
    /// was never analysed. [`Installation::analysis_files`] turns it into files.
    pub analysis: String,
    /// What kind of entry this is, which decides whether there is a file to
    /// bring across at all.
    pub source: Source,
    /// Where the file was before rekordbox uploaded it to its cloud
    /// (`OrgFolderPath`), or empty. On the library this was measured on, 174
    /// of 188 cloud entries had one, most under `~/Music` or on a drive: the
    /// upload copies, so the original is often still there.
    pub original: PathBuf,
    /// The file's size in bytes as rekordbox recorded it, or 0. With the
    /// name, what tells a copy of the file from another record.
    pub bytes: u64,
}

/// Where a track in `master.db` actually lives.
///
/// Measured on a real rekordbox 7 library of 8,704 rows: 1,167 were Beatport
/// streaming entries (`/v4/catalog/tracks/…`), 173 rekordbox's own cloud
/// copies (`/contents_…`, `ServiceID` 3), dozens more `tidal:tracks:…`,
/// `soundcloud:tracks:…` and `apple-music:tracks:…`, and 60 the Sampler's own
/// one-shots under `~/Music/rekordbox/Sampler`. None of those is a record on
/// this computer, and every one of them came across as a missing file before
/// this was told apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// A file, whether or not it is where rekordbox last saw it.
    #[default]
    File,
    /// A streaming or cloud entry, with no file anywhere on this computer.
    Streaming,
    /// One of the sounds rekordbox installs for its sampler decks.
    Sampler,
}

impl Source {
    /// Tell an entry's kind from what `master.db` says about it.
    pub fn of(path: &Path, service: Option<f64>) -> Self {
        if service.is_some_and(|service| service != 0.0) {
            return Self::Streaming;
        }
        let text = path.to_string_lossy();
        // `tidal:tracks:123` and its kind. A Windows drive letter is a colon
        // too, but only ever after a single letter.
        let scheme = text
            .split(['/', '\\'])
            .next()
            .and_then(|first| first.find(':'))
            .is_some_and(|colon| colon > 1);
        let first_folder = text.trim_start_matches('/').split('/').next().unwrap_or_default();
        if scheme || text.starts_with("/v4/catalog/") || first_folder.starts_with("contents_") {
            return Self::Streaming;
        }
        if text.contains("/rekordbox/Sampler/") || text.contains("\\rekordbox\\Sampler\\") {
            return Self::Sampler;
        }
        Self::File
    }
}

/// A cue point, in the terms the rest of this program uses: nought is the
/// memory cue and one to eight are hot cues A to H.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cue {
    pub letter: u8,
    pub time_ms: u32,
    pub label: String,
    /// Where a saved loop ends, for a cue that is one.
    pub loop_end_ms: Option<u32>,
}

/// A playlist, flattened to the folder it sits in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playlist {
    pub name: String,
    /// The folders above it, joined with `/`. Empty at the top level.
    pub folder: String,
    /// rekordbox track ids, in playlist order.
    pub track_ids: Vec<String>,
    /// Smart playlists come across as their contents at the moment of import,
    /// because their rules are a rekordbox dialect this program does not speak.
    pub was_smart: bool,
}

/// A rekordbox installation on this computer: where its library is, and so
/// where its analysis files are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installation {
    /// `master.db` itself.
    pub db: PathBuf,
}

impl Installation {
    /// Look for rekordbox on this computer, the way rekordbox itself does.
    ///
    /// First the path its agent writes down (`db-path` in
    /// `rekordboxAgent/storage/options.json`), because a library can be moved
    /// and that file is how rekordbox finds it again; then the place a library
    /// is unless somebody moved it. Only a `master.db` counts: rekordbox 5
    /// left `datafile.edb` in the same folder, which is not this format, and
    /// an installation that has never been opened has neither.
    pub fn find() -> Option<Self> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let app_data = std::env::var_os("APPDATA").map(PathBuf::from);
        Self::find_from(home.as_deref(), app_data.as_deref())
    }

    /// [`Installation::find`] with the two places it starts from passed in:
    /// the home folder (macOS) and `%APPDATA%` (Windows).
    pub fn find_from(home: Option<&Path>, app_data: Option<&Path>) -> Option<Self> {
        let pioneer: Vec<PathBuf> = [
            home.map(|home| home.join("Library/Application Support/Pioneer")),
            app_data.map(|data| data.join("Pioneer")),
        ]
        .into_iter()
        .flatten()
        .collect();
        let written_down = pioneer
            .iter()
            .filter_map(|dir| written_db_path(&dir.join("rekordboxAgent/storage/options.json")));
        let usual = [
            home.map(|home| home.join("Library/Pioneer/rekordbox/master.db")),
            app_data.map(|data| data.join("Pioneer/rekordbox/master.db")),
        ];
        written_down
            .chain(usual.into_iter().flatten())
            .find(|db| db.is_file())
            .map(|db| Self { db })
    }

    /// An installation from a `master.db`, or the folder holding one, that
    /// somebody pointed at.
    pub fn at(picked: &Path) -> Self {
        match picked.is_dir() {
            true => Self { db: picked.join("master.db") },
            false => Self { db: picked.to_path_buf() },
        }
    }

    /// The folder rekordbox keeps analysis files under. `AnalysisDataPath`
    /// is relative to it — `/PIONEER/USBANLZ/797/a6d9f-…/ANLZ0000.DAT` is
    /// `share/PIONEER/USBANLZ/797/a6d9f-…/ANLZ0000.DAT` beside `master.db`,
    /// checked against a real installation.
    pub fn share(&self) -> PathBuf {
        self.db.parent().unwrap_or(Path::new("")).join("share")
    }

    /// A track's `.DAT` and `.EXT`, where it has a `.DAT` that is there.
    ///
    /// rekordbox 6 and 7 keep the grid in the `.DAT` and the phrases in the
    /// `.EXT`, and **not** the cues: those live in `djmdCue` only, and the
    /// analysis files of a real library hold none. So this is for the grid
    /// and the phrases, and the cues come from [`read`].
    pub fn analysis_files(&self, track: &Track) -> Option<(PathBuf, PathBuf)> {
        let relative = track.analysis.trim().trim_start_matches(['/', '\\']);
        if relative.is_empty() {
            return None;
        }
        let dat = self.share().join(relative);
        let ext = dat.with_extension("EXT");
        dat.is_file().then_some((dat, ext))
    }
}

/// `db-path` out of rekordbox's agent options, which is a list of pairs:
/// `{"options": [["db-path", "/Users/…/master.db"], …]}`.
fn written_db_path(options: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(options).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("options")?.as_array()?.iter().find_map(|pair| {
        let pair = pair.as_array()?;
        (pair.first()?.as_str()? == "db-path")
            .then(|| pair.get(1)?.as_str().map(PathBuf::from))
            .flatten()
    })
}

/// Read a whole library out of an already-opened database.
pub fn read(connection: &rusqlite::Connection) -> Result<Collection> {
    let artists = names(connection, "djmdArtist")?;
    let albums = names(connection, "djmdAlbum")?;
    let genres = names(connection, "djmdGenre")?;
    let keys = names_from(connection, "djmdKey", "ScaleName")?;

    let mut cues = cues_by_track(connection).unwrap_or_default();
    let mut my_tags = my_tags_by_track(connection).unwrap_or_default();
    let tracks =
        read_tracks(connection, &artists, &albums, &genres, &keys, &mut cues, &mut my_tags)
            .context("reading djmdContent")?;
    let playlists = read_playlists(connection).unwrap_or_default();

    Ok(Collection { tracks, playlists })
}

/// The `ID` to `Name` mapping of one of the little lookup tables.
fn names(connection: &rusqlite::Connection, table: &str) -> Result<HashMap<String, String>> {
    names_from(connection, table, "Name")
}

fn names_from(
    connection: &rusqlite::Connection,
    table: &str,
    column: &str,
) -> Result<HashMap<String, String>> {
    if !super::columns(connection, table).map(|c| c.iter().any(|n| n == column)).unwrap_or(false) {
        return Ok(HashMap::new());
    }
    let mut statement = connection.prepare(&format!("SELECT ID, \"{column}\" FROM \"{table}\""))?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
    let mut found = HashMap::new();
    for row in rows.flatten() {
        if let (Some(id), Some(name)) = row {
            found.insert(id, name);
        }
    }
    Ok(found)
}

/// Which of the columns this build knows about the table in front of it has.
///
/// Everything downstream reads by name through this, so a rekordbox version
/// that dropped or renamed something loses that field rather than the import.
struct Present(Vec<String>);

impl Present {
    fn of(connection: &rusqlite::Connection, table: &str) -> Self {
        Self(super::columns(connection, table).unwrap_or_default())
    }

    fn has(&self, column: &str) -> bool {
        self.0.iter().any(|name| name == column)
    }

    /// The wanted columns that exist, as a `SELECT` list, with the missing
    /// ones standing in as nulls so the column positions still line up.
    fn select(&self, wanted: &[&str]) -> String {
        wanted
            .iter()
            .map(|column| match self.has(column) {
                true => format!("\"{column}\""),
                false => format!("NULL AS \"{column}\""),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// rekordbox soft-deletes: a row that is gone from the app is still in the
    /// file with a flag set. Importing those would bring back everything the
    /// user has ever thrown away.
    fn alive(&self) -> &'static str {
        match self.has("rb_local_deleted") {
            true => " WHERE COALESCE(rb_local_deleted, 0) = 0",
            false => "",
        }
    }
}

const TRACK_COLUMNS: [&str; 20] = [
    "ID",
    "FolderPath",
    "FileNameL",
    "Title",
    "ArtistID",
    "AlbumID",
    "GenreID",
    "KeyID",
    "BPM",
    "Length",
    "Rating",
    "ReleaseYear",
    "Commnt",
    "DJPlayCount",
    "StockDate",
    "AnalysisDataPath",
    "ServiceID",
    "OrgFolderPath",
    "FileSize",
    "RemixerID",
];

fn read_tracks(
    connection: &rusqlite::Connection,
    artists: &HashMap<String, String>,
    albums: &HashMap<String, String>,
    genres: &HashMap<String, String>,
    keys: &HashMap<String, String>,
    cues: &mut HashMap<String, Vec<Cue>>,
    my_tags: &mut HashMap<String, Vec<String>>,
) -> Result<Vec<Track>> {
    let present = Present::of(connection, "djmdContent");
    let query =
        format!("SELECT {} FROM djmdContent{}", present.select(&TRACK_COLUMNS), present.alive());
    let mut statement = connection.prepare(&query)?;
    let rows = statement.query_map([], |row| {
        let text = |at: usize| row.get::<_, Option<String>>(at).unwrap_or_default();
        let number = |at: usize| row.get::<_, Option<f64>>(at).unwrap_or_default();
        Ok((
            text(0),
            text(1),
            text(2),
            text(3),
            text(4),
            text(5),
            text(6),
            text(7),
            number(8),
            number(9),
            number(10),
            text(11),
            text(12),
            number(13),
            text(14),
            text(15),
            number(16),
            text(17),
            number(18),
            text(19),
        ))
    })?;

    let mut tracks = Vec::new();
    for row in rows.flatten() {
        let (
            id,
            folder,
            filename,
            title,
            artist,
            album,
            genre,
            key,
            bpm,
            length,
            rating,
            year,
            comment,
            plays,
            _stock,
            analysis,
            service,
            original,
            size,
            remixer,
        ) = row;
        let Some(id) = id else { continue };
        let path = join_path(folder.as_deref(), filename.as_deref());
        if path.as_os_str().is_empty() {
            continue;
        }
        let lookup = |table: &HashMap<String, String>, id: Option<String>| {
            id.and_then(|id| table.get(&id).cloned()).unwrap_or_default()
        };
        tracks.push(Track {
            path: path.clone(),
            artist: lookup(artists, artist),
            title: title.unwrap_or_default(),
            album: lookup(albums, album),
            genre: lookup(genres, genre),
            remixer: lookup(artists, remixer),
            key: lookup(keys, key),
            // Stored as hundredths, so that a 128.02 grid stays 128.02.
            bpm: bpm.unwrap_or_default() / 100.0,
            duration_secs: length.unwrap_or_default(),
            rating: rating.unwrap_or_default().clamp(0.0, 5.0) as u8,
            year: year.and_then(|y| y.trim().get(..4)?.parse().ok()),
            comment: comment.unwrap_or_default(),
            play_count: plays.unwrap_or_default().max(0.0) as u32,
            cues: cues.remove(&id).unwrap_or_default(),
            my_tags: my_tags.remove(&id).unwrap_or_default(),
            analysis: analysis.unwrap_or_default().trim().to_string(),
            source: Source::of(&path, service),
            original: PathBuf::from(original.unwrap_or_default().trim()),
            bytes: size.unwrap_or_default().max(0.0) as u64,
            id,
        });
    }
    Ok(tracks)
}

/// Put a track's folder and file name back together.
///
/// `FolderPath` is sometimes the folder and sometimes the whole path, which is
/// not a thing that can be told from the schema — only by looking. Both
/// readings are tried rather than one being assumed, because assuming produces
/// `/music/track.flac/track.flac` and a library that appears to have no files.
fn join_path(folder: Option<&str>, filename: Option<&str>) -> PathBuf {
    let folder = folder.unwrap_or_default().trim();
    let filename = filename.unwrap_or_default().trim();
    if folder.is_empty() {
        return PathBuf::from(filename);
    }
    if filename.is_empty() {
        return PathBuf::from(folder);
    }
    let already_whole =
        Path::new(folder).file_name().is_some_and(|name| name.to_string_lossy() == filename);
    match already_whole {
        true => PathBuf::from(folder),
        false => Path::new(folder).join(filename),
    }
}

const CUE_COLUMNS: [&str; 5] = ["ContentID", "InMsec", "Kind", "Comment", "OutMsec"];

fn cues_by_track(connection: &rusqlite::Connection) -> Result<HashMap<String, Vec<Cue>>> {
    let present = Present::of(connection, "djmdCue");
    if !present.has("ContentID") {
        return Ok(HashMap::new());
    }
    let query = format!("SELECT {} FROM djmdCue{}", present.select(&CUE_COLUMNS), present.alive());
    let mut statement = connection.prepare(&query)?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0).unwrap_or_default(),
            row.get::<_, Option<f64>>(1).unwrap_or_default(),
            row.get::<_, Option<f64>>(2).unwrap_or_default(),
            row.get::<_, Option<String>>(3).unwrap_or_default(),
            row.get::<_, Option<f64>>(4).unwrap_or_default(),
        ))
    })?;

    let mut found: HashMap<String, Vec<Cue>> = HashMap::new();
    for (content, at, kind, comment, out) in rows.flatten() {
        let Some(content) = content else { continue };
        let Some(at) = at else { continue };
        if at < 0.0 {
            continue;
        }
        let Some(letter) = letter_of_kind(kind.unwrap_or(-1.0)) else { continue };
        found.entry(content).or_default().push(Cue {
            letter,
            time_ms: at as u32,
            label: comment.unwrap_or_default(),
            // rekordbox keeps -1 here for a cue, and the loop's end for a
            // saved loop: only an end after the start is one.
            loop_end_ms: out.filter(|&end| end > at).map(|end| end as u32),
        });
    }
    for cues in found.values_mut() {
        cues.sort_by_key(|cue| (cue.letter, cue.time_ms));
        // One of each hot cue, but every memory cue: a track has as many of
        // those as somebody placed, and they all share the letter nought.
        cues.dedup_by(|later, earlier| later.letter != 0 && later.letter == earlier.letter);
    }
    Ok(found)
}

/// The letter a `djmdCue.Kind` stands for, in this program's terms: nought for
/// a memory cue and one to eight for hot cues A to H.
///
/// **Not** the Kind itself. rekordbox skips 4: A, B and C are 1, 2 and 3, and
/// D to H are 5 to 9. Measured on a real rekordbox 7 library, 8,700 tracks
/// with up to eight hot cues each: Kinds 1, 2, 3 and 5 to 9 each appear on
/// about 8,400 tracks, and Kind 4 on none. Reading the Kind as the letter put
/// D on E, E on F, F on G, G on H, and threw H away.
///
/// Kinds 10 to 17 are rekordbox 7's second bank of eight, I to P, which the
/// players this program writes for have no buttons for. They are left out
/// rather than folded onto A to H, where they would land on top of cues that
/// are already there.
pub fn letter_of_kind(kind: f64) -> Option<u8> {
    match kind as i64 {
        0 => Some(0),
        k @ 1..=3 => Some(k as u8),
        k @ 5..=9 => Some(k as u8 - 1),
        _ => None,
    }
}

fn my_tags_by_track(connection: &rusqlite::Connection) -> Result<HashMap<String, Vec<String>>> {
    let tags = names(connection, "djmdMyTag")?;
    if tags.is_empty() {
        return Ok(HashMap::new());
    }
    let present = Present::of(connection, "djmdSongMyTag");
    if !present.has("ContentID") || !present.has("MyTagID") {
        return Ok(HashMap::new());
    }
    let mut statement = connection
        .prepare(&format!("SELECT ContentID, MyTagID FROM djmdSongMyTag{}", present.alive()))?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0).unwrap_or_default(),
            row.get::<_, Option<String>>(1).unwrap_or_default(),
        ))
    })?;

    let mut found: HashMap<String, Vec<String>> = HashMap::new();
    for (content, tag) in rows.flatten() {
        let (Some(content), Some(tag)) = (content, tag) else { continue };
        if let Some(name) = tags.get(&tag) {
            found.entry(content).or_default().push(name.clone());
        }
    }
    for names in found.values_mut() {
        names.sort();
        names.dedup();
    }
    Ok(found)
}

fn read_playlists(connection: &rusqlite::Connection) -> Result<Vec<Playlist>> {
    let present = Present::of(connection, "djmdPlaylist");
    if !present.has("Name") {
        return Ok(Vec::new());
    }
    let mut statement = connection.prepare(&format!(
        "SELECT {} FROM djmdPlaylist{}",
        present.select(&["ID", "Name", "ParentID", "Attribute", "Seq"]),
        present.alive()
    ))?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0).unwrap_or_default(),
            row.get::<_, Option<String>>(1).unwrap_or_default(),
            row.get::<_, Option<String>>(2).unwrap_or_default(),
            row.get::<_, Option<f64>>(3).unwrap_or_default(),
            row.get::<_, Option<f64>>(4).unwrap_or_default(),
        ))
    })?;

    struct Node {
        name: String,
        parent: Option<String>,
        attribute: i64,
        seq: i64,
    }
    let mut nodes: HashMap<String, Node> = HashMap::new();
    for (id, name, parent, attribute, seq) in rows.flatten() {
        let Some(id) = id else { continue };
        nodes.insert(
            id,
            Node {
                name: name.unwrap_or_default(),
                // rekordbox writes a literal "root" as well as null; both mean
                // the same thing and neither is a folder anybody named.
                parent: parent.filter(|p| !p.is_empty() && p != "root" && p != "0"),
                attribute: attribute.unwrap_or_default() as i64,
                seq: seq.unwrap_or_default() as i64,
            },
        );
    }

    let tree: Tree =
        nodes.iter().map(|(id, n)| (id.clone(), (n.name.clone(), n.parent.clone()))).collect();
    let contents = playlist_contents(connection).unwrap_or_default();
    let mut playlists: Vec<(i64, Playlist)> = Vec::new();
    for (id, node) in &nodes {
        // Attribute 1 is a folder, and a folder is not a playlist — it is the
        // path to one, and it comes across as part of the name of what is
        // inside it.
        if node.attribute == 1 {
            continue;
        }
        playlists.push((
            node.seq,
            Playlist {
                name: node.name.clone(),
                folder: folder_of(&tree, node.parent.as_deref()),
                track_ids: contents.get(id).cloned().unwrap_or_default(),
                was_smart: node.attribute == 4,
            },
        ));
    }
    playlists.sort_by(|a, b| {
        a.1.folder.cmp(&b.1.folder).then(a.0.cmp(&b.0)).then(a.1.name.cmp(&b.1.name))
    });
    Ok(playlists.into_iter().map(|(_, playlist)| playlist).collect())
}

/// A folder tree, as id to (name, parent).
type Tree = HashMap<String, (String, Option<String>)>;

/// The path down to a folder, joining names with a slash.
///
/// Bounded rather than recursive: a parent link that points at itself is a
/// corrupt row, not a reason to run out of stack.
const MAX_DEPTH: usize = 32;

fn folder_of(tree: &Tree, from: Option<&str>) -> String {
    let mut parts = Vec::new();
    let mut at = from.map(str::to_string);
    for _ in 0..MAX_DEPTH {
        let Some(id) = at else { break };
        let Some((name, parent)) = tree.get(&id) else { break };
        parts.push(name.clone());
        at = parent.clone();
    }
    parts.reverse();
    parts.join("/")
}

fn playlist_contents(connection: &rusqlite::Connection) -> Result<HashMap<String, Vec<String>>> {
    let present = Present::of(connection, "djmdSongPlaylist");
    if !present.has("PlaylistID") || !present.has("ContentID") {
        return Ok(HashMap::new());
    }
    let mut statement = connection.prepare(&format!(
        "SELECT {} FROM djmdSongPlaylist{}",
        present.select(&["PlaylistID", "ContentID", "TrackNo"]),
        present.alive()
    ))?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0).unwrap_or_default(),
            row.get::<_, Option<String>>(1).unwrap_or_default(),
            row.get::<_, Option<f64>>(2).unwrap_or_default(),
        ))
    })?;

    let mut found: HashMap<String, Vec<(i64, String)>> = HashMap::new();
    for (playlist, content, at) in rows.flatten() {
        let (Some(playlist), Some(content)) = (playlist, content) else { continue };
        found.entry(playlist).or_default().push((at.unwrap_or_default() as i64, content));
    }
    Ok(found
        .into_iter()
        .map(|(id, mut entries)| {
            entries.sort_by_key(|(at, _)| *at);
            (id, entries.into_iter().map(|(_, content)| content).collect())
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_cue_kinds_skip_four_so_d_is_five_and_h_is_nine() {
        assert_eq!(letter_of_kind(0.0), Some(0), "a memory cue");
        assert_eq!(letter_of_kind(1.0), Some(1), "A");
        assert_eq!(letter_of_kind(3.0), Some(3), "C");
        assert_eq!(letter_of_kind(4.0), None, "rekordbox never writes 4");
        assert_eq!(letter_of_kind(5.0), Some(4), "D");
        assert_eq!(letter_of_kind(9.0), Some(8), "H");
        assert_eq!(letter_of_kind(10.0), None, "I, which no player has a button for");
        assert_eq!(letter_of_kind(-1.0), None);
    }

    #[test]
    fn streaming_cloud_and_sampler_entries_are_told_apart_from_files() {
        let of = |path: &str, service: Option<f64>| Source::of(Path::new(path), service);
        assert_eq!(of("/Users/j/Music/a.flac", Some(0.0)), Source::File);
        assert_eq!(of("/Volumes/USB/a.mp3", None), Source::File);
        assert_eq!(of("C:/Users/j/Music/a.mp3", None), Source::File, "a drive letter");
        assert_eq!(of("/v4/catalog/tracks/3661838/", Some(0.0)), Source::Streaming);
        assert_eq!(of("tidal:tracks:71866290", Some(0.0)), Source::Streaming);
        assert_eq!(of("apple-music:tracks:1", None), Source::Streaming);
        assert_eq!(of("/contents_478273883/x/y.flac", Some(3.0)), Source::Streaming);
        assert_eq!(of("/contents_478273883/x/y.flac", Some(0.0)), Source::Streaming);
        assert_eq!(
            of("/Users/j/Music/rekordbox/Sampler/OSC_SAMPLER/PRESET ONESHOT/NOISE.wav", None),
            Source::Sampler
        );
    }

    #[test]
    fn an_installation_is_found_where_rekordbox_wrote_it_down_before_the_usual_place() {
        let home = std::env::temp_dir().join(format!("rb-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(Installation::find_from(Some(&home), None), None, "nothing there");

        let usual = home.join("Library/Pioneer/rekordbox");
        std::fs::create_dir_all(&usual).unwrap();
        std::fs::write(usual.join("datafile.edb"), b"rekordbox 5").unwrap();
        assert_eq!(Installation::find_from(Some(&home), None), None, "rekordbox 5 is not this");
        std::fs::write(usual.join("master.db"), b"x").unwrap();
        assert_eq!(Installation::find_from(Some(&home), None).unwrap().db, usual.join("master.db"));

        let moved = home.join("Elsewhere/master.db");
        std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
        std::fs::write(&moved, b"x").unwrap();
        let storage = home.join("Library/Application Support/Pioneer/rekordboxAgent/storage");
        std::fs::create_dir_all(&storage).unwrap();
        std::fs::write(
            storage.join("options.json"),
            format!(r#"{{"options": [["language", "en"], ["db-path", "{}"]]}}"#, moved.display()),
        )
        .unwrap();
        let found = Installation::find_from(Some(&home), None).unwrap();
        assert_eq!(found.db, moved);
        assert_eq!(found.share(), home.join("Elsewhere/share"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn analysis_files_are_under_share_beside_master_db() {
        let root = std::env::temp_dir().join(format!("rb-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("share/PIONEER/USBANLZ/797/a6d9f");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ANLZ0000.DAT"), b"x").unwrap();
        let installation = Installation { db: root.join("master.db") };
        let track = |analysis: &str| Track { analysis: analysis.to_string(), ..Track::default() };

        let (dat, ext) =
            installation.analysis_files(&track("/PIONEER/USBANLZ/797/a6d9f/ANLZ0000.DAT")).unwrap();
        assert_eq!(dat, dir.join("ANLZ0000.DAT"));
        assert_eq!(ext, dir.join("ANLZ0000.EXT"));
        assert_eq!(installation.analysis_files(&track("")), None, "never analysed");
        assert_eq!(
            installation.analysis_files(&track("/PIONEER/USBANLZ/000/gone/ANLZ0000.DAT")),
            None,
            "a file that is not there"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_path_that_is_already_the_whole_path_is_not_doubled() {
        // Both readings are in the wild, and getting this wrong produces
        // /music/a.flac/a.flac — a library that appears to have no files.
        assert_eq!(
            join_path(Some("/music/a.flac"), Some("a.flac")),
            PathBuf::from("/music/a.flac")
        );
        assert_eq!(join_path(Some("/music"), Some("a.flac")), PathBuf::from("/music/a.flac"));
        assert_eq!(join_path(Some("/music/"), Some("a.flac")), PathBuf::from("/music/a.flac"));
    }

    #[test]
    fn half_a_path_is_better_than_none() {
        assert_eq!(join_path(None, Some("a.flac")), PathBuf::from("a.flac"));
        assert_eq!(join_path(Some("/music"), None), PathBuf::from("/music"));
        assert_eq!(join_path(None, None), PathBuf::new());
        assert_eq!(join_path(Some("  "), Some(" ")), PathBuf::new());
    }

    #[test]
    fn a_folder_chain_becomes_a_path_and_a_loop_does_not_hang() {
        let mut tree = Tree::new();
        tree.insert("1".into(), ("2026".into(), None));
        tree.insert("2".into(), ("March".into(), Some("1".into())));
        assert_eq!(folder_of(&tree, Some("2")), "2026/March");
        assert_eq!(folder_of(&tree, None), "", "the top level is not a folder called anything");
        assert_eq!(folder_of(&tree, Some("nope")), "", "a parent that is not there");

        // A row that points at itself is corrupt, not a reason to hang.
        tree.insert("3".into(), ("loop".into(), Some("3".into())));
        assert_eq!(folder_of(&tree, Some("3")).matches('/').count(), MAX_DEPTH - 1);
    }
}
