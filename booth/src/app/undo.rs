//! Taking back a removal.
//!
//! Removing a track leaves the file alone, but what the collection knew about
//! it goes: its cues, its grid, its tags, and its place in every playlist.
//! None of that can be measured again, and the button for it sits one row
//! under a harmless one. So the last removal can be put back for a little
//! while, rather than every removal being asked about first: a question on
//! each one is answered without being read by the tenth.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui};

use super::{plural, App, View};
use crate::library::{Library, Playlist, Track, Written};
use crate::theme;

/// How long the offer stands. Long enough to notice the row has gone and
/// reach the button, short enough that the line is not furniture.
const STANDS_FOR: Duration = Duration::from_secs(30);

/// What went, and where all of it was.
pub(super) struct Removed {
    said: String,
    until: Instant,
    /// With where each was in the collection, lowest first, so that putting
    /// them back in this order lands each one where it came from.
    tracks: Vec<(usize, Track)>,
    /// Playlist, place in it, and track; lowest place first within each.
    places: Vec<(String, usize, u32)>,
    /// What each drive was recorded as holding of them.
    written: Vec<(PathBuf, Written)>,
    playlist: Option<RemovedPlaylist>,
}

struct RemovedPlaylist {
    at: usize,
    playlist: Playlist,
    /// The drives that carried it, and where in their lists.
    drives: Vec<(PathBuf, usize)>,
    sort: Option<crate::rows::Sort>,
}

/// Everything [`Library::remove`] is about to take out for these tracks.
fn before_removing(library: &Library, ids: &[u32]) -> Removed {
    let going = |id: u32, parent: Option<u32>| {
        ids.contains(&id) || parent.is_some_and(|parent| ids.contains(&parent))
    };
    Removed {
        said: String::new(),
        until: Instant::now() + STANDS_FOR,
        tracks: library
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| going(track.id, track.parent))
            .map(|(at, track)| (at, track.clone()))
            .collect(),
        places: library
            .playlists
            .iter()
            .flat_map(|list| {
                list.tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, id)| ids.contains(id))
                    .map(|(at, id)| (list.name.clone(), at, *id))
            })
            .collect(),
        written: library
            .drives
            .iter()
            .flat_map(|drive| {
                drive
                    .written
                    .iter()
                    .filter(|w| ids.contains(&w.id))
                    .map(|w| (drive.path.clone(), w.clone()))
            })
            .collect(),
        playlist: None,
    }
}

/// Put it all back. Returns what the playlist is called now, if one went.
fn put_back(library: &mut Library, removed: Removed) -> Option<String> {
    for (at, track) in removed.tracks {
        // Added again in the meantime, by an import or by hand. The one that
        // was taken out is the one with the cues, so it is the one that stays.
        let again: Vec<u32> =
            library.tracks.iter().filter(|t| t.path == track.path).map(|t| t.id).collect();
        again.into_iter().for_each(|id| library.remove(id));
        library.tracks.insert(at.min(library.tracks.len()), track);
    }
    for (name, at, id) in removed.places {
        if let Some(list) = library.playlists.iter_mut().find(|list| list.name == name) {
            list.tracks.insert(at.min(list.tracks.len()), id);
        }
    }
    for (path, written) in removed.written {
        if let Some(drive) = library.drives.iter_mut().find(|drive| drive.path == path) {
            drive.written.push(written);
        }
    }
    let RemovedPlaylist { at, mut playlist, drives, .. } = removed.playlist?;
    {
        // Another may have been given the name since. Both are somebody's.
        let wanted = playlist.name.clone();
        let mut nth = 2;
        while library.playlists.iter().any(|list| list.name == playlist.name) {
            playlist.name = format!("{wanted} {nth}");
            nth += 1;
        }
        for (path, at) in drives {
            if let Some(drive) = library.drives.iter_mut().find(|drive| drive.path == path) {
                drive.playlists.insert(at.min(drive.playlists.len()), playlist.name.clone());
            }
        }
        let name = playlist.name.clone();
        library.playlists.insert(at.min(library.playlists.len()), playlist);
        Some(name)
    }
}

impl App {
    /// Take tracks out of the collection, keeping what it takes to undo it.
    pub(super) fn remove_tracks(&mut self, ids: &[u32]) {
        let mut removed = before_removing(&self.library, ids);
        removed.said = match ids {
            [id] => match self.library.get(*id) {
                Some(track) => {
                    format!(
                        "Removed \u{201c}{}\u{201d} from the collection.",
                        track.display_title()
                    )
                }
                None => return,
            },
            _ => format!("Removed {} from the collection.", plural(ids.len(), "track")),
        };
        for id in ids {
            self.library.remove(*id);
        }
        self.note(removed.said.clone(), theme::text());
        self.removed = Some(removed);
    }

    /// Delete a playlist, the same way.
    pub(super) fn delete_playlist(&mut self, name: &str) {
        let Some(at) = self.library.playlists.iter().position(|list| list.name == name) else {
            return;
        };
        let mut removed = before_removing(&self.library, &[]);
        removed.said = format!("Deleted the playlist \u{201c}{name}\u{201d}.");
        removed.playlist = Some(RemovedPlaylist {
            at,
            playlist: self.library.playlists[at].clone(),
            drives: self
                .library
                .drives
                .iter()
                .filter_map(|drive| {
                    let at = drive.playlists.iter().position(|carried| carried == name)?;
                    Some((drive.path.clone(), at))
                })
                .collect(),
            sort: self.config.playlist_sorts.remove(name),
        });
        self.library.remove_playlist(name);
        if removed.playlist.as_ref().is_some_and(|gone| gone.sort.is_some()) {
            let _ = self.config.save(&self.config_path);
        }
        if self.playlist == name {
            self.view = View::All;
            self.playlist.clear();
            self.pending_rebuild = true;
        }
        self.note(removed.said.clone(), theme::text());
        self.removed = Some(removed);
        self.pending_save = true;
    }

    /// Put back whatever went last.
    pub(super) fn undo_removal(&mut self) {
        let Some(removed) = self.removed.take() else { return };
        let sort = removed.playlist.as_ref().and_then(|gone| gone.sort);
        if let (Some(name), Some(sort)) = (put_back(&mut self.library, removed), sort) {
            self.config.playlist_sorts.insert(name, sort);
            let _ = self.config.save(&self.config_path);
        }
        self.note("put back what was removed", theme::text());
        self.replan();
        self.rebuild();
        self.save();
    }

    /// The offer, over the list, while it stands.
    pub(super) fn undo_line(&mut self, ui: &mut Ui) {
        let Some(removed) = &self.removed else { return };
        let left = removed.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.removed = None;
            return;
        }
        // Nothing else need be moving for the line to go when its time is up.
        ui.ctx().request_repaint_after(left);
        let mut undo = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(&removed.said).color(theme::text()));
            undo = ui
                .add(egui::Button::new(RichText::new("Undo").strong()))
                .on_hover_text("Puts it back as it was, cues, tags and playlists included.")
                .clicked();
        });
        ui.add_space(2.0);
        if undo {
            self.undo_removal();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Drive;
    use std::path::Path;

    /// Three tracks, the middle one in two playlists and on a drive.
    fn library() -> (Library, [u32; 3]) {
        let mut library = Library::new();
        let ids = ["a", "b", "c"].map(|n| library.add(Path::new(&format!("/music/{n}.flac"))));
        library.get_mut(ids[1]).unwrap().tags = vec!["peak".into()];
        for (name, tracks) in [("one", vec![ids[0], ids[1], ids[2]]), ("two", vec![ids[1]])] {
            library.add_playlist(name, "").unwrap();
            library.playlists.last_mut().unwrap().tracks = tracks;
        }
        library.drives.push(Drive {
            path: "/media/usb".into(),
            playlists: vec!["one".into(), "two".into()],
            written: vec![Written { id: ids[1], ..Default::default() }],
            ..Default::default()
        });
        (library, ids)
    }

    #[test]
    fn a_removed_track_comes_back_where_it_was_everywhere_it_was() {
        let (mut library, ids) = library();
        let before = serde_json::to_value(&library).unwrap();
        for going in [vec![ids[1]], vec![ids[0], ids[1]], ids.to_vec()] {
            let removed = before_removing(&library, &going);
            going.iter().for_each(|id| library.remove(*id));
            assert_ne!(serde_json::to_value(&library).unwrap(), before);
            put_back(&mut library, removed);
            assert_eq!(serde_json::to_value(&library).unwrap(), before);
        }
    }

    #[test]
    fn a_track_added_again_before_the_undo_does_not_end_up_in_here_twice() {
        let (mut library, ids) = library();
        let removed = before_removing(&library, &[ids[1]]);
        library.remove(ids[1]);
        library.add(Path::new("/music/b.flac"));
        put_back(&mut library, removed);
        let of_it: Vec<_> =
            library.tracks.iter().filter(|t| t.path == Path::new("/music/b.flac")).collect();
        assert_eq!(of_it.len(), 1);
        assert_eq!(of_it[0].tags, ["peak"], "the one with the work on it is the one to keep");
    }
}
