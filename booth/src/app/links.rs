//! Making the extra copies in the duplicates sheet share one file, and making
//! them files of their own again.
//!
//! What is done to a file is in [`crate::links`], and to the collection in
//! [`crate::swap`], whose list of what can be undone this shares. Here is what
//! goes between: the files are the background's work, and the tracks are only
//! joined for the files that were.

use std::path::{Path, PathBuf};

use super::{plural, App};
use crate::job::{self, Job};
use crate::library::Track;
use crate::links::{self, Extra};
use crate::swap::{self, Done, Why};
use crate::{sync, theme};

/// What was pressed, held while the files are seen to.
#[derive(Default)]
pub(super) struct Linking {
    /// What each kept track is to be tagged once its copies are folded in.
    tags: Vec<(u32, Vec<String>)>,
    /// What is still to be undone, the next of them last.
    undoing: Vec<Done>,
    /// The linked copies whose files are being put back now.
    restoring: Vec<Done>,
}

impl App {
    /// Whether a file is where its track says, as of the last look.
    pub(super) fn thought_there(&self, path: &Path) -> bool {
        self.gone.as_ref().is_none_or(|gone| !gone.contains(path))
    }

    /// The copies worth clearing up. See
    /// [`crate::library::Library::duplicate_groups`].
    pub(super) fn duplicate_groups(&self) -> Vec<crate::library::Copies> {
        self.library.duplicate_groups(&self.config.library_path, |path| self.thought_there(path))
    }

    pub(super) fn duplicate_count(&self) -> usize {
        self.library.duplicate_count(&self.config.library_path, |path| self.thought_there(path))
    }

    /// The tracks that could be extra copies and have not been scanned: none
    /// on a drive, where copies are expected.
    pub(super) fn unscanned(&self) -> Vec<(u32, PathBuf)> {
        let home = &self.config.library_path;
        let mut waiting = self.library.unhashed();
        waiting.retain(|(_, path)| {
            crate::missing::drive_of(path).is_none()
                || (!home.as_os_str().is_empty() && path.starts_with(home))
        });
        waiting
    }

    fn links_folder(&self) -> PathBuf {
        links::folder(self.saver.path())
    }

    /// Have these extra copies replaced with links to the ones kept.
    pub(super) fn link_copies(&mut self, extras: Vec<Extra>, tags: Vec<(u32, Vec<String>)>) {
        if extras.is_empty() || self.working_on(job::LINKING) {
            return;
        }
        crate::info!("replacing {} with links", plural(extras.len(), "copy"));
        // A copy kept beside the first has nothing folded into it, so what was
        // picked for it waits for nothing.
        let (into, beside): (Vec<_>, Vec<_>) =
            tags.into_iter().partition(|(id, _)| extras.iter().any(|extra| extra.kept.0 == *id));
        for (id, wanted) in beside {
            if let Some(track) = self.library.get_mut(id) {
                track.tags = wanted;
            }
        }
        self.save();
        self.linking.tags = into;
        self.start(Job::Link { extras, folder: self.links_folder() });
    }

    /// The files have been seen to: join the tracks of the ones that worked.
    pub(super) fn take_linked(&mut self, came: Vec<(Extra, Result<u64, String>)>) {
        let tags = std::mem::take(&mut self.linking.tags);
        let before = self.library.clone();
        let mut made: Vec<Done> = Vec::new();
        let mut freed = 0;
        let mut why_not: Vec<(String, usize)> = Vec::new();
        for (n, (extra, result)) in came.iter().enumerate() {
            let kept = extra.kept.0;
            // Once, with the last copy folded into it. Each folding adds the
            // copy's tags, so this has to have the last word; and any copy put
            // back on its own then leaves them as they are.
            let last = !came[n + 1..].iter().any(|(e, r)| e.kept.0 == kept && r.is_ok());
            let tags = tags.iter().find(|(id, _)| last && *id == kept).map(|(_, t)| t.as_slice());
            let joined = result.clone().and_then(|bytes| {
                freed += bytes;
                // The track goes by the better of the two names, which may be
                // the last copy's by now.
                let mut extra = extra.clone();
                if let Some(track) = self.library.get(kept) {
                    if links::same_file(&track.path, &extra.kept.1) {
                        extra.kept.1.clone_from(&track.path);
                    }
                }
                swap::link(&mut self.library, &self.config.library_path, &extra, tags)
                    .map_err(|e| format!("{e:#}"))
            });
            match joined {
                Ok(done) => made.push(done),
                Err(why) => {
                    crate::warn!("{} was not replaced: {why}", extra.copy.1.display());
                    match why_not.iter_mut().find(|(said, _)| *said == why) {
                        Some((_, times)) => *times += 1,
                        None => why_not.push((why, 1)),
                    }
                }
            }
        }
        for (why, times) in why_not {
            self.note(
                format!(
                    "{} left as {}: {why}",
                    plural(times, "copy"),
                    if times == 1 { "it was" } else { "they were" }
                ),
                theme::amber(),
            );
        }
        if made.is_empty() {
            return;
        }
        // Written before the collection is, as every swap is. Where it cannot
        // be, the tracks stay apart: the files are one by now, and are offered
        // again as that.
        if !self.keep_swaps(&made) {
            self.library = before;
            return;
        }
        for done in &made {
            crate::info!(
                "{} is another name for {}; #{} is part of #{}",
                done.from.path.display(),
                done.to.path.display(),
                done.from.id,
                done.kept
            );
            self.redraw_linked(done);
        }
        self.note(
            format!(
                "Replaced {} with links, {} freed. Undo is in Duplicates.",
                plural(made.len(), "copy"),
                sync::bytes(freed)
            ),
            theme::go(),
        );
        self.after_swaps();
    }

    /// Follow a track to the name it goes by now, and forget the one that went.
    pub(super) fn redraw_linked(&mut self, done: &Done) {
        use crate::library::{cache_waveform, cached_waveform};
        let was = &done.to.path;
        let path = self.library.get(done.kept).map(|track| track.path.clone());
        if let Some(is) = path.filter(|is| is != was) {
            if let Some(bands) = cached_waveform(done.kept, std::slice::from_ref(was)) {
                let _ = cache_waveform(done.kept, &[is], &bands);
            }
        }
        self.marked.remove(&done.from.id);
        if self.selected == Some(done.from.id) {
            self.selected = Some(done.kept);
            self.waveform = None;
            self.envelopes = None;
        }
    }

    /// Undo these, in this order: the last made has to be first, since a file
    /// swapped and then linked goes back the way it came.
    pub(super) fn put_back(&mut self, which: Vec<Done>) {
        for done in which {
            if !self.linking.undoing.contains(&done) && !self.linking.restoring.contains(&done) {
                self.linking.undoing.insert(0, done);
            }
        }
        // Or were, by a job that was taken off the queue.
        if !self.working_on(job::UNLINKING) {
            self.linking.restoring.clear();
            self.undo_next();
        }
    }

    /// Undo what can be at once, up to the next copies whose files have to be
    /// written again, and set those going.
    fn undo_next(&mut self) {
        let folder = self.links_folder();
        let mut touched = false;
        while let Some(done) = self.linking.undoing.pop() {
            let wants_file =
                done.why == Why::Linked && links::can_restore(&folder, &done.from.path);
            if !wants_file {
                self.undo_swaps(std::slice::from_ref(&done));
                touched = true;
                continue;
            }
            match swap::can_undo(&self.library, &done) {
                Ok(()) => self.linking.restoring.push(done),
                Err(e) => self.was_not_put_back(&done.from, &format!("{e:#}")),
            }
            // More of the same go with it.
            if self.linking.undoing.last().is_none_or(|next| next.why != Why::Linked) {
                break;
            }
        }
        if touched {
            self.after_swaps();
        }
        if !self.linking.restoring.is_empty() {
            let pairs = self
                .linking
                .restoring
                .iter()
                .map(|done| {
                    // Not by the copy's own name, where the track goes by it.
                    let now = self.library.get(done.kept).map(|track| track.path.clone());
                    let kept = now.filter(|now| *now != done.from.path);
                    (done.from.path.clone(), kept.unwrap_or_else(|| done.to.path.clone()))
                })
                .collect();
            self.start(Job::Unlink { pairs, folder });
        } else if !self.linking.undoing.is_empty() {
            self.undo_next();
        }
    }

    /// The files are their own again: so are the tracks.
    pub(super) fn take_unlinked(&mut self, came: Vec<((PathBuf, PathBuf), Result<(), String>)>) {
        let waiting = std::mem::take(&mut self.linking.restoring);
        // Stopped part-way, which goes for what was to come after it too.
        if came.len() < waiting.len() {
            self.linking.undoing.clear();
        }
        let mut back = Vec::new();
        for ((copy, _), result) in came {
            let Some(done) = waiting.iter().find(|done| done.from.path == copy) else { continue };
            match result {
                Ok(()) => back.push(done.clone()),
                Err(why) => self.was_not_put_back(&done.from, &why),
            }
        }
        self.undo_swaps(&back);
        self.after_swaps();
        self.undo_next();
    }

    pub(super) fn was_not_put_back(&mut self, track: &Track, why: &str) {
        self.note(format!("{} was not put back: {why}", track.display_title()), theme::alert());
    }

    /// The collection's tracks by the file each plays, for a whole import.
    pub(super) fn by_file(&self) -> std::collections::HashMap<(u64, u64), u32> {
        let tracks = self.library.tracks.iter().filter(|track| track.parent.is_none());
        tracks.filter_map(|track| Some((links::identity(&track.path)?, track.id))).collect()
    }

    /// The track that already plays the file at `path` by another of its
    /// names, so that a linked copy met in a folder is not taken for a new
    /// track.
    pub(super) fn known_by_another_name(&self, path: &Path, audio_hash: &str) -> Option<u32> {
        // Nearly every file has the one name, and that is asked of it alone.
        if audio_hash.is_empty() || links::names(path) < 2 {
            return None;
        }
        self.library
            .tracks
            .iter()
            .filter(|t| t.parent.is_none() && t.audio_hash == audio_hash && t.path != path)
            .find(|t| links::same_file(&t.path, path))
            .map(|t| t.id)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::app::Dupes;
    use crate::config::Config;
    use crate::library::Library;
    use eframe::egui;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn flac(tags: &[u8], audio: &[u8]) -> Vec<u8> {
        let length = (tags.len() as u32).to_be_bytes();
        [b"fLaC\x81", &length[1..], tags, audio].concat()
    }

    /// The best-known copy in the downloads, one in the library folder, and
    /// one on a drive. The one on the drive is only in the collection.
    fn window(name: &str) -> (App, Folder, [u32; 3]) {
        let dir = std::env::temp_dir().join(format!("booth-linked-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for folder in ["library", "downloads"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let home = dir.join("library");
        let config = Config { library_path: home.clone(), ..Config::default() };
        let (library, settings) = (dir.join("library.json"), dir.join("config.json"));
        let mut app = App::assemble(Library::new(), library, config, settings, String::new());
        let files = [
            (dir.join("downloads/Sirens.flac"), &b"known"[..]),
            (home.join("Sirens.flac"), &b"a different tag"[..]),
            (PathBuf::from("/Volumes/USB/Contents/Sirens.flac"), &b""[..]),
        ];
        let ids = files.map(|(path, tags)| {
            if !path.starts_with("/Volumes") {
                std::fs::write(&path, flac(tags, b"the audio")).unwrap();
            }
            let id = app.library.add(&path);
            let track = app.library.get_mut(id).unwrap();
            track.audio_hash = match path.exists() {
                true => booth_cli::hash::audio_sha256(&path).unwrap(),
                false => String::new(),
            };
            (track.artist, track.title) = ("Peverelist".into(), "Sirens".into());
            track.bytes = 500_000;
            id
        });
        let hash = app.library.get(ids[0]).unwrap().audio_hash.clone();
        app.library.get_mut(ids[2]).unwrap().audio_hash = hash;
        let best = app.library.get_mut(ids[0]).unwrap();
        (best.album, best.year) = ("Livity Sound".into(), Some(2019));
        let copy = app.library.get_mut(ids[1]).unwrap();
        copy.remixer = "Kowton".into();
        app.library.add_playlist("Saturday", "").unwrap();
        app.library.playlists[0].tracks.push(ids[1]);
        (app, Folder(dir), ids)
    }

    fn settle(app: &mut App) {
        for _ in 0..1_000 {
            app.collect();
            app.pump();
            if app.working.is_empty() && app.queued.is_empty() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("still working");
    }

    fn sheet(mut app: App) -> Harness<'static, App> {
        app.duplicates = Some(Dupes::default());
        app.look_for_swaps();
        let mut harness = Harness::builder().with_size(egui::vec2(1000.0, 800.0)).build_ui_state(
            |ui, app: &mut App| {
                let ctx = ui.ctx().clone();
                app.duplicates_sheet(&ctx);
                app.apply_pending(&ctx);
            },
            app,
        );
        harness.run();
        harness
    }

    #[test]
    fn the_button_makes_one_file_and_one_track_and_undo_makes_them_two_again() {
        let (app, dir, [best, copy, drive]) = window("press");
        let (kept_at, copy_at) =
            (dir.0.join("downloads/Sirens.flac"), dir.0.join("library/Sirens.flac"));
        let was = std::fs::read(&copy_at).unwrap();
        let before = serde_json::to_value(&app.library.tracks).unwrap();
        let mut harness = sheet(app);
        assert!(harness.query_by_label_contains("/Volumes/USB").is_none(), "the drive's is listed");
        harness.get_by_label_contains("Replace 1 copy with a link").click();
        harness.run();
        settle(harness.state_mut());

        let app = harness.state();
        assert!(links::same_file(&kept_at, &copy_at));
        assert!(app.library.get(copy).is_none());
        assert!(app.library.get(drive).is_some(), "the drive's copy was touched");
        let track = app.library.get(best).unwrap();
        assert_eq!(track.path, copy_at, "the name in the library folder is the one to go by");
        assert_eq!((track.album.as_str(), track.remixer.as_str()), ("Livity Sound", "Kowton"));
        assert_eq!(app.library.playlists[0].tracks, [best]);
        assert!(app.duplicate_groups().is_empty());

        // Met again in its folder, it is not a new track.
        let hash = track.audio_hash.clone();
        assert_eq!(app.known_by_another_name(&kept_at, &hash), Some(best));
        harness.state_mut().import(vec![dir.0.join("downloads")]);
        settle(harness.state_mut());
        assert_eq!(harness.state().library.tracks.len(), 2);

        let app = harness.state_mut();
        assert!(app.left_by_a_swap(&kept_at) && app.left_by_a_swap(&copy_at));
        app.duplicates = Some(Dupes::default());
        harness.run();
        harness.get_by_label("Replaced 1 copy with links");
        harness.run();
        harness.get_by_label("Undo all").click();
        harness.run();
        settle(harness.state_mut());
        let app = harness.state_mut();
        assert!(!links::same_file(&kept_at, &copy_at));
        assert_eq!(std::fs::read(&copy_at).unwrap(), was);
        assert_eq!(serde_json::to_value(&app.library.tracks).unwrap(), before);
        assert_eq!(app.library.playlists[0].tracks, [copy]);
        assert!(!app.any_swaps());
    }

    #[test]
    fn several_copies_of_one_track_are_all_put_back() {
        let (mut app, dir, [best, copy, _]) = window("several");
        let third_at = dir.0.join("downloads/Sirens (1).flac");
        std::fs::write(&third_at, flac(b"a third set of tags", b"the audio")).unwrap();
        let third = app.library.add(&third_at);
        let hash = app.library.get(best).unwrap().audio_hash.clone();
        let track = app.library.get_mut(third).unwrap();
        (track.audio_hash, track.tags) = (hash, vec!["peak".into()]);
        let paths: Vec<PathBuf> =
            [best, copy, third].map(|id| app.library.get(id).unwrap().path.clone()).to_vec();
        let was: Vec<_> = paths.iter().map(|path| std::fs::read(path).unwrap()).collect();
        let before = serde_json::to_value(&app.library.tracks).unwrap();
        let kept = (best, paths[0].clone());
        let extras = [(copy, 1), (third, 2)].map(|(id, n)| Extra {
            copy: (id, paths[n].clone()),
            kept: kept.clone(),
            picks: vec![],
        });
        app.link_copies(extras.to_vec(), vec![(best, vec!["warmup".into()])]);
        settle(&mut app);
        assert!(links::same_file(&paths[0], &paths[1]) && links::same_file(&paths[0], &paths[2]));
        assert_eq!(app.library.get(best).unwrap().tags, ["warmup"]);

        app.act_on_swaps(super::super::quality::Act::UndoAll);
        settle(&mut app);
        for (path, was) in paths.iter().zip(&was) {
            assert!(std::fs::read(path).unwrap() == *was, "{} came back different", path.display());
        }
        assert_eq!(serde_json::to_value(&app.library.tracks).unwrap(), before);
    }

    #[test]
    fn a_link_that_could_not_be_written_down_leaves_both_tracks() {
        let (mut app, dir, [best, copy, _]) = window("unwritable");
        std::fs::create_dir(dir.0.join("swaps.json")).unwrap();
        let path = |id: u32| (id, app.library.get(id).unwrap().path.clone());
        let extra = Extra { copy: path(copy), kept: path(best), picks: vec![] };
        app.link_copies(vec![extra], vec![]);
        settle(&mut app);
        assert!(app.library.get(copy).is_some() && app.library.get(best).is_some());
        // Still offered, as one file under two names.
        assert_eq!(app.duplicate_groups().len(), 1);
    }

    #[test]
    fn a_copy_that_cannot_be_linked_keeps_its_file_and_its_track() {
        let (mut app, dir, [best, copy, _]) = window("refused");
        let copy_at = dir.0.join("library/Sirens.flac");
        std::fs::write(&copy_at, flac(b"tags", b"not what it was")).unwrap();
        let path = |id: u32| (id, app.library.get(id).unwrap().path.clone());
        let extra = Extra { copy: path(copy), kept: path(best), picks: vec![] };
        app.link_copies(vec![extra], vec![]);
        settle(&mut app);
        assert!(app.library.get(copy).is_some());
        assert_eq!(std::fs::read(&copy_at).unwrap(), flac(b"tags", b"not what it was"));
    }
}
