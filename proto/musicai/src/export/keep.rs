//! Writing to a drive that holds more than this collection put there.
//!
//! A stick is carried between computers, and each of them knows only what it
//! wrote itself. A database made from one collection's record alone therefore
//! takes everybody else's playlists off the player: the audio is still on the
//! stick, and nothing lists it. That is what a sync did to a stick prepared on
//! one computer and given one more playlist on a second.
//!
//! So before a drive is written, its databases are read and set against what
//! this collection put there last time ([`Put`]). What the collection put on
//! is its own to change or take off. Everything else stays.
//!
//! The rules, worked out once here for both databases by [`settle`]:
//!
//! - A playlist this collection never put on is left as it is.
//! - A playlist of the same name in the same folder as one going on becomes
//!   one playlist: the collection's order, then whatever was in the drive's
//!   that the collection did not put there.
//! - A track is taken off only if this collection put it on, no longer wants
//!   it, and no playlist being left refers to it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use super::{onelibrary, pdb};
use crate::rekordbox::pdb::{Library, Node};
use crate::volume::LEGACY_DATABASE;

/// A playlist a collection put on a drive, and what it put in it.
///
/// The files as well as the name, because a playlist can be shared: what the
/// collection did not put in it is somebody else's, even in a list the
/// collection also writes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Put {
    pub name: String,
    /// The folder it sits in, or empty for the top level.
    pub folder: String,
    /// Paths on the drive, `/Contents/…`.
    pub files: Vec<String>,
}

impl Put {
    /// What a write put on, from the playlists it was asked for and the rows it
    /// reports. A file with no row did not land, so it is not claimed.
    pub fn from_write(
        playlists: &[crate::cli::PlaylistSpec],
        rows: &[(PathBuf, pdb::Track)],
    ) -> Vec<Self> {
        let landed: HashMap<&PathBuf, &String> =
            rows.iter().map(|(from, row)| (from, &row.file_path)).collect();
        playlists
            .iter()
            .map(|spec| Self {
                name: spec.name.clone(),
                folder: spec.folder.clone(),
                files: spec.tracks.iter().filter_map(|t| landed.get(t).copied().cloned()).collect(),
            })
            .collect()
    }
}

/// FAT does not tell `a.mp3` from `A.MP3`, so neither does anything here.
fn folded(path: &str) -> String {
    path.to_lowercase()
}

/// What a drive's databases say, read before anything is written to it.
#[derive(Default)]
pub struct OnDrive {
    /// `export.pdb`: its bytes and what they list.
    pub legacy: Option<(Vec<u8>, Library)>,
    /// `exportLibrary.db`, the same way.
    pub newer: Option<(Vec<u8>, Library)>,
}

impl OnDrive {
    /// Read both databases. One that is not there is `None`; one that is there
    /// and cannot be read is an error, because what cannot be read cannot be
    /// kept and writing over it would lose it unseen.
    pub fn read(root: &Path, key: Option<&str>) -> Result<Self> {
        let at = root.join(LEGACY_DATABASE);
        let legacy = match at.is_file() {
            false => None,
            true => {
                let bytes =
                    std::fs::read(&at).with_context(|| format!("reading {LEGACY_DATABASE}"))?;
                let library = crate::rekordbox::pdb::read(&bytes).with_context(|| {
                    format!("{LEGACY_DATABASE} did not read as a player's database")
                })?;
                Some((bytes, library))
            }
        };

        let at = root.join(onelibrary::DRIVE_PATH.trim_start_matches('/'));
        let newer = match at.is_file() {
            false => None,
            true => {
                nothing_waiting(&at)?;
                let Some(key) = key else {
                    bail!("the drive has a {} and there is no key for it", onelibrary::DRIVE_PATH);
                };
                let bytes = std::fs::read(&at)
                    .with_context(|| format!("reading {}", onelibrary::DRIVE_PATH))?;
                let library = onelibrary::library_in(&bytes, key)
                    .with_context(|| format!("{} did not read", onelibrary::DRIVE_PATH))?;
                Some((bytes, library))
            }
        };
        Ok(Self { legacy, newer })
    }

    fn libraries(&self) -> impl Iterator<Item = &Library> {
        self.legacy.iter().chain(&self.newer).map(|(_, library)| library)
    }

    /// The row the drive has for a path, from whichever database has one.
    pub fn track(&self, file_path: &str) -> Option<&crate::rekordbox::pdb::Track> {
        let wanted = folded(file_path);
        self.libraries().flat_map(|l| &l.tracks).find(|t| folded(&t.file_path) == wanted)
    }

    pub fn tracks(&self) -> impl Iterator<Item = &crate::rekordbox::pdb::Track> {
        self.libraries().flat_map(|l| &l.tracks)
    }

    /// What is on the drive that `ours` did not put there.
    pub fn others(&self, ours: &[Put]) -> Others {
        let files = files_of(ours);
        let mut others = Others::default();
        let mut tracks = BTreeSet::new();
        // The two databases list the same playlists. Named once for each, one
        // playlist would read as two.
        let mut named = HashSet::new();
        for library in self.libraries() {
            let paths = paths_by_id(library);
            let mut here = Vec::new();
            for node in library.nodes.iter().filter(|n| !n.folder) {
                let place = place(library, node);
                let put = place.as_ref().and_then(|at| find(ours, at));
                let count = library
                    .entries
                    .iter()
                    .filter(|e| e.playlist == node.id)
                    .filter(|e| !put.is_some_and(|p| holds(p, paths.get(&e.track))))
                    .count();
                if put.is_some() && count == 0 {
                    continue;
                }
                let folder = library.nodes.iter().find(|n| n.id == node.parent);
                let at = (folder.map(|f| f.name.clone()), node.name.clone());
                if !named.contains(&at) {
                    others.playlists.push((node.name.clone(), count));
                    here.push(at);
                }
            }
            named.extend(here);
            tracks.extend(paths.into_values().filter(|path| !files.contains(path)));
        }
        others.tracks = tracks.len();
        others
    }

    /// Both databases with this write's tracks and playlists put into them, or
    /// `None` when the drive holds nothing but what is being written: then
    /// there is nothing to keep, and a database made fresh says it all.
    pub fn with(
        &self,
        ours: &[Put],
        database: &pdb::Database,
        key: Option<&str>,
        analysed_bits: i64,
    ) -> Result<Option<Merged>> {
        // One new number for each track, past every id in either database, so
        // that the two give a track they both gain the same one.
        let mut next =
            self.libraries().flat_map(|l| l.tracks.iter().map(|t| t.id)).max().unwrap_or(0);
        let fresh: HashMap<u32, u32> = database
            .tracks
            .iter()
            .map(|track| {
                next += 1;
                (track.id, next)
            })
            .collect();
        let settle = |library: &Library| settle(library, ours, database, &fresh);
        let legacy = self.legacy.as_ref().map(|(bytes, library)| (bytes, settle(library)));
        let newer = self.newer.as_ref().map(|(bytes, library)| (bytes, settle(library)));
        if !legacy.iter().chain(&newer).any(|(_, settled)| settled.keeps) {
            return Ok(None);
        }

        let (legacy, tracks) = match legacy {
            Some((bytes, settled)) => (pdb::merge(bytes, &settled)?, settled.tracks),
            // Only the newer database was there, so the older players had
            // nothing to lose and get what this write brings.
            None => (database.to_bytes()?, database.tracks.clone()),
        };
        let newer = match newer {
            Some((bytes, settled)) => {
                let key = key.context("no key for the drive's OneLibrary database")?;
                Some(onelibrary::merge(bytes, key, &settled, analysed_bits)?)
            }
            None => None,
        };
        Ok(Some(Merged { legacy, newer, tracks }))
    }
}

/// Refuse a OneLibrary database with changes still in the log beside it.
///
/// They are not in the file yet. Changing the file alone and putting it back
/// would lose them, or leave the log describing a file it no longer matches.
pub fn nothing_waiting(database: &Path) -> Result<()> {
    let mut log = database.to_path_buf().into_os_string();
    log.push("-wal");
    if std::fs::metadata(PathBuf::from(log)).is_ok_and(|m| m.len() > 0) {
        bail!(
            "{} has a write-ahead log beside it that has not been folded in. Eject the drive \
             from rekordbox, plug it back in, and try again",
            onelibrary::DRIVE_PATH
        );
    }
    Ok(())
}

/// What a drive holds that a collection did not put there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Others {
    /// Each playlist, and how many of its tracks are not the collection's.
    pub playlists: Vec<(String, usize)>,
    pub tracks: usize,
}

impl Others {
    pub fn is_empty(&self) -> bool {
        self.playlists.is_empty() && self.tracks == 0
    }
}

/// Both databases, ready to write.
pub struct Merged {
    pub legacy: Vec<u8>,
    pub newer: Option<Vec<u8>>,
    /// The tracks of this write, in the order given, under the ids they have
    /// on the drive.
    pub tracks: Vec<pdb::Track>,
}

/// The change to make to one database.
#[derive(Debug, Default)]
pub struct Settled {
    /// Track rows to take out. One whose id is also in `tracks` is being
    /// replaced rather than removed, and what refers to it still holds.
    pub gone_tracks: BTreeSet<u32>,
    pub tracks: Vec<pdb::Track>,
    /// Playlist rows to take out, with their entries.
    pub gone_playlists: BTreeSet<u32>,
    pub playlists: Vec<pdb::Playlist>,
    /// Whether anything that was there stays.
    pub keeps: bool,
}

fn files_of(ours: &[Put]) -> HashSet<String> {
    ours.iter().flat_map(|p| p.files.iter().map(|f| folded(f))).collect()
}

fn paths_by_id(library: &Library) -> HashMap<u32, String> {
    library.tracks.iter().map(|t| (t.id, folded(&t.file_path))).collect()
}

/// The folder and name of a playlist, where it is somewhere this program could
/// have put it: at the top, or one folder down. A smart playlist is a query
/// rather than a list, and is never one of ours.
fn place(library: &Library, node: &Node) -> Option<(String, String)> {
    if node.folder || node.smart {
        return None;
    }
    if node.parent == 0 {
        return Some((String::new(), node.name.clone()));
    }
    let parent = library.nodes.iter().find(|n| n.id == node.parent)?;
    (parent.folder && parent.parent == 0).then(|| (parent.name.clone(), node.name.clone()))
}

fn find<'a>(ours: &'a [Put], (folder, name): &(String, String)) -> Option<&'a Put> {
    ours.iter().find(|p| p.folder == *folder && p.name == *name)
}

fn holds(put: &Put, path: Option<&String>) -> bool {
    path.is_some_and(|path| put.files.iter().any(|f| folded(f) == *path))
}

/// Work out the change to one database. `fresh` gives the id each of this
/// write's tracks takes if the database has no row for its path already.
fn settle(
    there: &Library,
    ours: &[Put],
    database: &pdb::Database,
    fresh: &HashMap<u32, u32>,
) -> Settled {
    let files = files_of(ours);
    let paths = paths_by_id(there);
    let ids: HashMap<&String, u32> = paths.iter().map(|(id, path)| (path, *id)).collect();

    // A path already listed keeps its id, so that every playlist naming it,
    // whoever made it, goes on naming it.
    let mut renumbered = HashMap::new();
    let tracks: Vec<pdb::Track> = database
        .tracks
        .iter()
        .map(|track| {
            let id = ids.get(&folded(&track.file_path)).copied().unwrap_or(fresh[&track.id]);
            renumbered.insert(track.id, id);
            pdb::Track { id, ..track.clone() }
        })
        .collect();
    let arriving: BTreeSet<u32> = tracks.iter().map(|t| t.id).collect();

    let folder_of = |playlist: &pdb::Playlist| {
        database
            .playlists
            .iter()
            .find(|p| p.is_folder && p.id == playlist.parent_id)
            .map(|p| p.name.clone())
            .unwrap_or_default()
    };
    let going_on: HashSet<(String, String)> = database
        .playlists
        .iter()
        .filter(|p| !p.is_folder)
        .map(|p| (folder_of(p), p.name.clone()))
        .collect();

    // -- the playlists that were there
    let mut gone_playlists = BTreeSet::new();
    // What stays in a list that is ours or is becoming ours, with the node it
    // was in, by place.
    let mut left: Vec<((String, String), Node, Vec<u32>)> = Vec::new();
    let mut referred = BTreeSet::new();
    for node in there.nodes.iter().filter(|n| !n.folder) {
        let entries = there.entries.iter().filter(|e| e.playlist == node.id);
        let at = place(there, node);
        let put = at.as_ref().and_then(|at| find(ours, at));
        match at {
            Some(at) if put.is_some() || going_on.contains(&at) => {
                let staying: Vec<u32> = entries
                    .filter(|e| paths.contains_key(&e.track))
                    .filter(|e| !put.is_some_and(|p| holds(p, paths.get(&e.track))))
                    .map(|e| e.track)
                    .collect();
                referred.extend(staying.iter().copied());
                gone_playlists.insert(node.id);
                match left.iter_mut().find(|(have, ..)| *have == at) {
                    Some((_, _, more)) => more.extend(staying),
                    None => left.push((at, node.clone(), staying)),
                }
            }
            _ => referred.extend(entries.map(|e| e.track)),
        }
    }

    let gone_tracks: BTreeSet<u32> = paths
        .iter()
        .filter(|(id, path)| {
            arriving.contains(id) || (files.contains(*path) && !referred.contains(id))
        })
        .map(|(id, _)| *id)
        .collect();

    // -- the folders, of which ours go when nothing is left in them
    for folder in there.nodes.iter().filter(|n| n.folder && n.parent == 0) {
        let ours = ours.iter().any(|p| p.folder == folder.name);
        let used =
            there.nodes.iter().any(|n| n.parent == folder.id && !gone_playlists.contains(&n.id))
                || left
                    .iter()
                    .any(|(_, node, staying)| node.parent == folder.id && !staying.is_empty())
                || going_on.iter().any(|(name, _)| *name == folder.name);
        if ours && !used {
            gone_playlists.insert(folder.id);
        }
    }

    // -- and the ones going on. One that was there keeps its place among the
    // others; a new one goes after them.
    let mut next_id = there.nodes.iter().map(|n| n.id).max().unwrap_or(0);
    let mut last_sort: HashMap<u32, u32> = HashMap::new();
    for node in &there.nodes {
        let last = last_sort.entry(node.parent).or_insert(0);
        *last = (*last).max(node.sort_order);
    }
    let mut after = |parent: u32| {
        let last = last_sort.entry(parent).or_insert(0);
        *last += 1;
        *last
    };
    let mut folders: HashMap<String, u32> = there
        .nodes
        .iter()
        .filter(|n| n.folder && n.parent == 0 && !gone_playlists.contains(&n.id))
        .map(|n| (n.name.clone(), n.id))
        .collect();
    let mut playlists = Vec::new();
    for playlist in &database.playlists {
        if playlist.is_folder {
            if !folders.contains_key(&playlist.name) {
                next_id += 1;
                folders.insert(playlist.name.clone(), next_id);
                let mut row = pdb::Playlist::folder(next_id, &playlist.name);
                row.sort_order = after(0);
                playlists.push(row);
            }
            continue;
        }
        let at = (folder_of(playlist), playlist.name.clone());
        let mut row = pdb::Playlist::new(
            0,
            &playlist.name,
            playlist.track_ids.iter().map(|id| renumbered[id]).collect(),
        );
        row.parent_id = folders.get(&at.0).copied().unwrap_or(0);
        match left.iter().position(|(have, ..)| *have == at) {
            Some(which) => {
                let (_, node, staying) = left.swap_remove(which);
                row.id = node.id;
                row.sort_order = node.sort_order;
                for id in staying {
                    if !row.track_ids.contains(&id) {
                        row.track_ids.push(id);
                    }
                }
            }
            None => {
                next_id += 1;
                row.id = next_id;
                row.sort_order = after(row.parent_id);
            }
        }
        playlists.push(row);
    }
    // One of ours that is coming off, with somebody else's tracks in it: only
    // ours come off.
    for (_, node, staying) in left.into_iter().filter(|(.., staying)| !staying.is_empty()) {
        playlists.push(pdb::Playlist {
            id: node.id,
            parent_id: node.parent,
            sort_order: node.sort_order,
            name: node.name,
            is_folder: false,
            track_ids: staying,
        });
    }

    let keeps = there.tracks.iter().any(|t| !gone_tracks.contains(&t.id))
        || there.nodes.iter().any(|n| {
            // A folder being written into again is not something being kept.
            !gone_playlists.contains(&n.id)
                && !(n.folder && n.parent == 0 && going_on.iter().any(|(f, _)| *f == n.name))
        });
    Settled { gone_tracks, tracks, gone_playlists, playlists, keeps }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rekordbox::pdb::{Entry, Track};

    /// A drive listing these playlists, `(folder, name, tracks)`, each track
    /// the file `/Contents/<letter>`.
    fn there(playlists: &[(&str, &str, &str)]) -> Library {
        let mut library = Library::default();
        for (folder, name, tracks) in playlists {
            let parent = match folder.is_empty() {
                true => 0,
                false => match library.nodes.iter().find(|n| n.folder && n.name == *folder) {
                    Some(n) => n.id,
                    None => {
                        let id = library.nodes.len() as u32 + 1;
                        library.nodes.push(Node {
                            id,
                            sort_order: id,
                            folder: true,
                            name: folder.to_string(),
                            ..Default::default()
                        });
                        id
                    }
                },
            };
            let id = library.nodes.len() as u32 + 1;
            library.nodes.push(Node {
                id,
                parent,
                sort_order: id,
                name: name.to_string(),
                ..Default::default()
            });
            for (n, letter) in tracks.chars().enumerate() {
                let path = format!("/Contents/{letter}");
                let track = match library.tracks.iter().find(|t| t.file_path == path) {
                    Some(t) => t.id,
                    None => {
                        let id = library.tracks.len() as u32 + 1;
                        library.tracks.push(Track { id, file_path: path, ..Default::default() });
                        id
                    }
                };
                library.entries.push(Entry { playlist: id, index: n as u32 + 1, track });
            }
        }
        library
    }

    fn put(playlists: &[(&str, &str, &str)]) -> Vec<Put> {
        playlists
            .iter()
            .map(|(folder, name, tracks)| Put {
                name: name.to_string(),
                folder: folder.to_string(),
                files: tracks.chars().map(|c| format!("/Contents/{c}")).collect(),
            })
            .collect()
    }

    /// A write of these playlists, from a collection that numbers its tracks
    /// from one like every other.
    fn writing(playlists: &[(&str, &str, &str)]) -> pdb::Database {
        let library = there(playlists);
        pdb::Database {
            tracks: library
                .tracks
                .iter()
                .map(|t| pdb::Track {
                    id: t.id,
                    file_path: t.file_path.clone(),
                    ..Default::default()
                })
                .collect(),
            playlists: library
                .nodes
                .iter()
                .map(|n| pdb::Playlist {
                    id: n.id,
                    parent_id: n.parent,
                    sort_order: n.sort_order,
                    name: n.name.clone(),
                    is_folder: n.folder,
                    track_ids: library
                        .entries
                        .iter()
                        .filter(|e| e.playlist == n.id)
                        .map(|e| e.track)
                        .collect(),
                })
                .collect(),
            ..Default::default()
        }
    }

    /// What the drive lists afterwards, as `folder/name:tracks`, in order, and
    /// its tracks.
    fn after(there: &Library, ours: &[Put], database: &pdb::Database) -> (Vec<String>, String) {
        let mut next = there.tracks.iter().map(|t| t.id).max().unwrap_or(0);
        let fresh = database
            .tracks
            .iter()
            .map(|t| {
                next += 1;
                (t.id, next)
            })
            .collect();
        let settled = settle(there, ours, database, &fresh);
        let mut letters: HashMap<u32, String> = HashMap::new();
        for track in there.tracks.iter().filter(|t| !settled.gone_tracks.contains(&t.id)) {
            letters.insert(track.id, track.file_path.replace("/Contents/", ""));
        }
        for track in &settled.tracks {
            let clash = letters.insert(track.id, track.file_path.replace("/Contents/", ""));
            assert_eq!(clash, None, "two tracks under one id");
        }
        let mut rows: Vec<pdb::Playlist> = there
            .nodes
            .iter()
            .filter(|n| !settled.gone_playlists.contains(&n.id))
            .map(|n| pdb::Playlist {
                id: n.id,
                parent_id: n.parent,
                sort_order: n.sort_order,
                name: n.name.clone(),
                is_folder: n.folder,
                track_ids: there
                    .entries
                    .iter()
                    .filter(|e| e.playlist == n.id)
                    .map(|e| e.track)
                    .collect(),
            })
            .chain(settled.playlists)
            .collect();
        rows.sort_by_key(|p| p.sort_order);
        let ids: BTreeSet<u32> = rows.iter().map(|p| p.id).collect();
        assert_eq!(ids.len(), rows.len(), "two playlists under one id");
        let lists = rows
            .iter()
            .map(|p| {
                let folder = rows.iter().find(|f| f.id == p.parent_id).map(|f| f.name.as_str());
                assert!(p.parent_id == 0 || folder.is_some(), "{} is in no folder", p.name);
                let tracks: String = p.track_ids.iter().map(|id| letters[id].as_str()).collect();
                format!("{}/{}:{tracks}", folder.unwrap_or_default(), p.name)
            })
            .collect();
        let mut tracks: Vec<String> = letters.into_values().collect();
        tracks.sort();
        (lists, tracks.concat())
    }

    #[test]
    fn a_second_computers_playlist_goes_after_the_ones_already_there() {
        let drive = there(&[("", "warm", "ab"), ("Sat", "peak", "bc")]);
        let (lists, tracks) = after(&drive, &[], &writing(&[("", "new", "xa")]));
        assert_eq!(lists, ["/warm:ab", "/Sat:", "Sat/peak:bc", "/new:xa"]);
        assert_eq!(tracks, "abcx");
    }

    #[test]
    fn what_this_collection_put_on_still_comes_off() {
        let drive = there(&[("", "theirs", "a"), ("Sat", "mine", "bc")]);
        let ours = put(&[("Sat", "mine", "bc")]);
        let (lists, tracks) = after(&drive, &ours, &writing(&[("", "other", "c")]));
        assert_eq!(lists, ["/theirs:a", "/other:c"], "the emptied folder went with its list");
        assert_eq!(tracks, "ac");
    }

    #[test]
    fn a_track_of_ours_stays_while_somebody_elses_playlist_has_it() {
        let drive = there(&[("", "theirs", "ab"), ("", "mine", "b")]);
        let (lists, tracks) =
            after(&drive, &put(&[("", "mine", "b")]), &writing(&[("", "mine", "x")]));
        assert_eq!(lists, ["/theirs:ab", "/mine:x"]);
        assert_eq!(tracks, "abx");
    }

    #[test]
    fn two_playlists_of_one_name_become_one_and_stay_that_way_on_the_next_write() {
        let drive = there(&[("", "Saturday", "abc")]);
        let (lists, _) = after(&drive, &[], &writing(&[("", "Saturday", "xb")]));
        assert_eq!(lists, ["/Saturday:xbac"]);

        // The next write knows it put x and b there and nothing about a or c.
        let drive = there(&[("", "Saturday", "xbac")]);
        let ours = put(&[("", "Saturday", "xb")]);
        let (lists, tracks) = after(&drive, &ours, &writing(&[("", "Saturday", "x")]));
        assert_eq!(lists, ["/Saturday:xac"], "b was ours to take off and the rest was not");
        assert_eq!(tracks, "acx");
    }

    #[test]
    fn a_playlist_of_ours_with_their_tracks_in_it_loses_only_ours() {
        let drive = there(&[("Sat", "mine", "ab")]);
        let ours = put(&[("Sat", "mine", "a")]);
        let (lists, tracks) = after(&drive, &ours, &writing(&[("", "new", "x")]));
        assert_eq!(lists, ["/Sat:", "/new:x", "Sat/mine:b"]);
        assert_eq!(tracks, "bx");
    }

    #[test]
    fn a_drive_holding_only_what_is_being_written_has_nothing_to_keep() {
        let lists = [("Sat", "mine", "ab")];
        let database = writing(&lists);
        let fresh = database.tracks.iter().map(|t| (t.id, t.id + 10)).collect();
        assert!(!settle(&there(&lists), &put(&lists), &database, &fresh).keeps);
        // Nor has one a reinstalled copy of the same collection wrote.
        assert!(!settle(&there(&lists), &[], &database, &fresh).keeps);
        let more = there(&[("Sat", "mine", "ab"), ("", "theirs", "a")]);
        assert!(settle(&more, &put(&lists), &database, &fresh).keeps);
    }
}
