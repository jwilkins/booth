//! One stick, written by two computers that know nothing of each other.
//!
//! Each writes its own playlists and hands back only its own record, as the
//! window does. The checks read the stick with rekordcrate and SQLite, which
//! share no code with the writer.

mod common;

use std::path::{Path, PathBuf};

use booth_cli::cli::{ExportArgs, PlaylistSpec};
use booth_cli::commands;
use booth_cli::export::keep::Put;
use booth_cli::export::pdb::Track;
use booth_cli::report::Collected;
use common::drive::*;

const KEY: &str = "a-key-that-is-not-the-real-one";

/// A computer's record of the stick: the rows it wrote, and what it put where.
#[derive(Default)]
struct Computer {
    rows: Vec<(PathBuf, Track)>,
    put: Vec<Put>,
}

impl Computer {
    /// Write these playlists, preparing only what this computer has not
    /// already put on, as a sync does.
    fn sync(&mut self, drive: &Path, playlists: &[(&str, &str, &[&PathBuf])]) -> Vec<String> {
        let mut wanted: Vec<PathBuf> = Vec::new();
        for file in playlists.iter().flat_map(|(.., files)| files.iter()) {
            if !wanted.contains(file) {
                wanted.push(file.to_path_buf());
            }
        }
        let already: Vec<_> =
            self.rows.iter().filter(|(from, _)| wanted.contains(from)).cloned().collect();
        let files =
            wanted.into_iter().filter(|f| !already.iter().any(|(from, _)| from == f)).collect();
        let args = ExportArgs {
            drive: Some(drive.to_path_buf()),
            onelibrary_key: Some(KEY.to_string()),
            already,
            keep: Some(self.put.clone()),
            playlists: playlists
                .iter()
                .map(|(folder, name, files)| PlaylistSpec {
                    name: name.to_string(),
                    folder: folder.to_string(),
                    tracks: files.iter().map(|f| f.to_path_buf()).collect(),
                })
                .collect(),
            ..args_for(files)
        };
        let reporter = Collected::new();
        self.rows = commands::export(&args, &reporter)
            .unwrap_or_else(|e| panic!("{e:#}\n{}", reporter.lines().join("\n")));
        self.put = Put::from_write(&args.playlists, &self.rows);
        reporter.lines()
    }
}

/// `(playlist, file name)` for every entry, checked to be the same in both
/// databases, with every track's audio and analysis on the stick.
fn browse(drive: &Path) -> Vec<(String, String)> {
    let tracks = legacy_tracks(drive);
    assert_eq!(tracks, onelibrary_tracks(drive, KEY), "the two databases disagree");
    for track in &tracks {
        assert!(drive.join(track.file_path.trim_start_matches('/')).exists(), "{track:?}");
    }
    for (file, there) in analysis_files(drive) {
        assert!(there, "{file} is named by the database and not on the drive");
    }
    let mut legacy = legacy_playlist_entries(drive);
    let mut newer = onelibrary_playlist_entries(drive, KEY);
    let shown = legacy
        .iter()
        .map(|(list, id)| {
            let track = tracks.iter().find(|t| t.id == *id).expect("an entry for no track");
            (list.clone(), track.file_path.rsplit('/').next().unwrap().to_string())
        })
        .collect();
    legacy.sort();
    newer.sort();
    assert_eq!(legacy, newer, "the two databases disagree about the playlists");
    shown
}

fn has(shown: &[(String, String)], list: &str) -> Vec<String> {
    shown.iter().filter(|(name, _)| name == list).map(|(_, file)| file.clone()).collect()
}

#[test]
fn a_playlist_put_on_from_a_second_computer_leaves_the_first_ones_playlists() {
    let scratch = Scratch::new("two-computers");
    let [a, b, c, d] =
        ["a.flac", "b.flac", "c.flac", "d.flac"].map(|name| write_song(&scratch, name));
    let drive = scratch.path("USB");
    let (mut first, mut second) = (Computer::default(), Computer::default());

    first.sync(&drive, &[("", "Warm up", &[&a, &b]), ("Sat", "Peak", &[&b, &c])]);
    let before = legacy_tracks(&drive);
    let lines = second.sync(&drive, &[("", "New", &[&d, &a])]);

    let shown = browse(&drive);
    assert_eq!(has(&shown, "Warm up"), ["a.flac", "b.flac"], "{lines:#?}");
    assert_eq!(has(&shown, "Peak"), ["b.flac", "c.flac"]);
    assert_eq!(has(&shown, "New"), ["d.flac", "a.flac"]);
    let after = legacy_tracks(&drive);
    assert_eq!(after.len(), 4, "a track on both computers is one track: {after:#?}");
    for track in before.iter().filter(|t| !t.file_path.ends_with("a.flac")) {
        assert!(after.contains(track), "{track:?} changed");
    }

    // Back on the first computer, which takes a playlist of its own off.
    first.sync(&drive, &[("", "Warm up", &[&b])]);
    let shown = browse(&drive);
    assert_eq!(has(&shown, "Warm up"), ["b.flac"], "its own playlist did not change");
    assert!(has(&shown, "Peak").is_empty(), "its own playlist would not come off");
    assert_eq!(has(&shown, "New"), ["d.flac", "a.flac"], "the second computer's went");
    assert_eq!(legacy_tracks(&drive).len(), 3, "c is in no playlist and was the first's");

    // And the second changes its own, with what it carries renumbered since.
    second.sync(&drive, &[("", "New", &[&a, &c])]);
    let shown = browse(&drive);
    assert_eq!(has(&shown, "New"), ["a.flac", "c.flac"]);
    assert_eq!(has(&shown, "Warm up"), ["b.flac"]);
}

#[test]
fn a_stick_nothing_else_wrote_to_is_made_afresh_as_it_always_was() {
    let scratch = Scratch::new("one-computer");
    let [a, b] = ["a.flac", "b.flac"].map(|name| write_song(&scratch, name));
    let drive = scratch.path("USB");
    let mut only = Computer::default();
    only.sync(&drive, &[("", "Warm up", &[&a, &b])]);
    let lines = only.sync(&drive, &[("", "Peak", &[&b])]);
    assert!(!lines.iter().any(|l| l.starts_with("kept what was")), "{lines:#?}");
    assert_eq!(browse(&drive), [("Peak".to_string(), "b.flac".to_string())]);
}

#[test]
fn a_drive_whose_list_cannot_be_read_is_not_written_over() {
    let scratch = Scratch::new("two-unreadable");
    let song = write_song(&scratch, "a.flac");
    let drive = scratch.path("USB");
    std::fs::create_dir_all(drive.join("PIONEER/rekordbox")).unwrap();
    std::fs::write(drive.join(LEGACY), b"not a database").unwrap();
    let args =
        ExportArgs { drive: Some(drive.clone()), keep: Some(Vec::new()), ..args_for(vec![song]) };
    let error = commands::export(&args, &Collected::new()).unwrap_err();
    assert!(format!("{error:#}").contains("cannot be read"), "{error:#}");
    assert_eq!(std::fs::read(drive.join(LEGACY)).unwrap(), b"not a database");
    assert!(!drive.join("Contents").exists(), "something was written");
}

#[test]
fn another_song_of_the_same_name_is_not_copied_over() {
    let scratch = Scratch::new("two-same-name");
    let song = write_song(&scratch, "a.flac");
    let elsewhere = scratch.path("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let other = elsewhere.join("a.flac");
    // The same length and the same title, and something else to listen to.
    let mut audio = booth_cli::audio::decode::decode_file(&song).unwrap();
    audio.planes.iter_mut().for_each(|plane| plane.reverse());
    let codec = booth_cli::audio::encode::Codec::Flac;
    booth_cli::audio::encode::write_file(&other, &audio, codec, &Default::default()).unwrap();
    let drive = scratch.path("USB");
    Computer::default().sync(&drive, &[("", "Mine", &[&song])]);
    let before =
        std::fs::read(drive.join(legacy_tracks(&drive)[0].file_path.trim_start_matches('/')));

    let args = ExportArgs {
        drive: Some(drive.clone()),
        keep: Some(Vec::new()),
        onelibrary_key: Some(KEY.to_string()),
        ..args_for(vec![other])
    };
    let reporter = Collected::new();
    assert!(commands::export(&args, &reporter).is_err(), "{:?}", reporter.lines());
    let after =
        std::fs::read(drive.join(legacy_tracks(&drive)[0].file_path.trim_start_matches('/')));
    assert_eq!(before.unwrap(), after.unwrap(), "the audio was replaced");
    assert_eq!(has(&browse(&drive), "Mine"), ["a.flac"]);
}

#[test]
fn a_song_another_computer_has_retagged_is_still_that_song() {
    let scratch = Scratch::new("two-retagged");
    let song = write_song(&scratch, "a.flac");
    let elsewhere = scratch.path("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let retagged = elsewhere.join("a.flac");
    std::fs::copy(&song, &retagged).unwrap();
    booth_cli::tag::write_tags(
        &retagged,
        &booth_cli::tag::Metadata { title: Some("Another".into()), ..Default::default() },
        booth_cli::tag::OnExisting::Overwrite,
        None,
    )
    .unwrap();
    let drive = scratch.path("USB");
    Computer::default().sync(&drive, &[("", "Mine", &[&song])]);
    Computer::default().sync(&drive, &[("", "Yours", &[&retagged])]);
    assert_eq!(legacy_tracks(&drive).len(), 1, "one recording is one track");
}

/// The same on databases rekordbox wrote: two real exports out of
/// `rekordcrate`'s test data, one of them a library of real size.
///
/// ```sh
/// BOOTH_REKORDCRATE_DATA=~/rekordcrate/data \
///     cargo test -p booth-cli --test two_computers -- --ignored
/// ```
#[test]
#[ignore = "reads rekordbox's own exports; set BOOTH_REKORDCRATE_DATA to run it"]
fn a_playlist_put_on_a_stick_rekordbox_wrote_leaves_every_row_it_had() {
    let data = PathBuf::from(std::env::var("BOOTH_REKORDCRATE_DATA").unwrap());
    let scratch = Scratch::new("two-rekordbox");
    let song = write_song(&scratch, "a.flac");
    for (name, export) in [
        ("demo", "complete_export/demo_tracks/PIONEER/rekordbox/export.pdb"),
        ("rows", "pdb/num_rows/export.pdb"),
    ] {
        let drive = scratch.path(name);
        std::fs::create_dir_all(drive.join("PIONEER/rekordbox")).unwrap();
        std::fs::copy(data.join(export), drive.join(LEGACY)).unwrap();
        let read = || booth_cli::rekordbox::pdb::read(&std::fs::read(drive.join(LEGACY)).unwrap());
        let (tracks, before) = (legacy_tracks(&drive), read().unwrap());

        let lines = Computer::default().sync(&drive, &[("", "Booth's own", &[&song])]);

        let after = legacy_tracks(&drive);
        println!(
            "{name}: {} tracks, {} playlists and folders, {} entries before; {} tracks after",
            tracks.len(),
            before.nodes.len(),
            before.entries.len(),
            after.len()
        );
        assert_eq!(after.len(), tracks.len() + 1, "{lines:#?}");
        assert!(tracks.iter().all(|t| after.contains(t)), "a track rekordbox wrote changed");
        let now = read().unwrap();
        assert!(before.nodes.iter().all(|n| now.nodes.contains(n)), "a playlist changed");
        assert!(before.entries.iter().all(|e| now.entries.contains(e)), "an entry changed");
        assert_eq!(now.nodes.len(), before.nodes.len() + 1);
        assert_eq!(now.entries.len(), before.entries.len() + 1);
        assert!(!drive.join(ONELIBRARY).exists(), "a newer player would show only this write");
    }
}
