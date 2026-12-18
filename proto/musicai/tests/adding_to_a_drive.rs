//! `add`: putting files on a drive somebody already prepared, without taking
//! anything off it.
//!
//! The drives here are made by `export`, which is what can be made in a test;
//! the rows they carry are carried as bytes, so a drive rekordbox wrote goes
//! through the same path. Every check reads the drive back with rekordcrate,
//! a parser that shares no code with this one.

mod common;

use booth_cli::cli::{AddArgs, ExportArgs, InputArgs, PlaylistSpec};
use booth_cli::commands;
use booth_cli::report::Collected;
use common::drive::*;

const KEY: &str = "a-key-that-is-not-the-real-one";

fn add_args(drive: &std::path::Path, files: Vec<std::path::PathBuf>) -> AddArgs {
    AddArgs {
        input: InputArgs { inputs: files, recursive: false },
        drive: vec![drive.to_path_buf()],
        playlist: "Saturday".to_string(),
        player: booth_cli::compat::Player::default(),
        bpm: None,
        dry_run: false,
        no_space_check: true,
        onelibrary_key: Some(KEY.to_string()),
        analysed_bits: None,
    }
}

/// A drive with one track on it, in a playlist called Saturday, carrying both
/// databases.
fn a_drive_with(scratch: &Scratch, first: &std::path::Path) -> std::path::PathBuf {
    let drive = scratch.path("USB");
    let mut args = ExportArgs { drive: Some(drive.clone()), ..args_for(vec![first.to_path_buf()]) };
    args.onelibrary_key = Some(KEY.to_string());
    args.playlists = vec![PlaylistSpec {
        name: "Saturday".to_string(),
        folder: String::new(),
        tracks: vec![first.to_path_buf()],
    }];
    commands::export(&args, &Collected::new()).expect("making the drive failed");
    drive
}

#[test]
fn an_added_track_goes_after_what_was_there_and_both_databases_say_so() {
    let scratch = Scratch::new("add-after");
    let first = write_song(&scratch, "first.flac");
    let second = write_song(&scratch, "second.flac");
    let drive = a_drive_with(&scratch, &first);
    let before = legacy_tracks(&drive);

    let reporter = Collected::new();
    commands::add(&add_args(&drive, vec![second]), &reporter).expect("adding failed");

    let after = legacy_tracks(&drive);
    assert_eq!(after.len(), 2, "{:?}", reporter.lines());
    assert!(after.contains(&before[0]), "the track that was there changed: {after:?}");
    assert_eq!(after, onelibrary_tracks(&drive, KEY), "the two databases disagree");
    let entries = legacy_playlist_entries(&drive);
    assert_eq!(entries, onelibrary_playlist_entries(&drive, KEY));
    assert_eq!(
        entries.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(),
        ["Saturday", "Saturday"],
        "the new track joined the playlist that was there rather than a second one"
    );
    assert_eq!(entries[0].1, before[0].id, "the track that was first is still first");
    for (file, there) in analysis_files(&drive) {
        assert!(there, "{file} is named by the database and not on the drive");
    }
}

#[test]
fn a_file_already_on_the_drive_is_left_as_it_is() {
    let scratch = Scratch::new("add-again");
    let first = write_song(&scratch, "first.flac");
    let drive = a_drive_with(&scratch, &first);
    let before = std::fs::read(drive.join(LEGACY)).unwrap();

    let reporter = Collected::new();
    commands::add(&add_args(&drive, vec![first]), &reporter).expect("adding failed");

    let lines = reporter.lines().join("\n");
    assert!(lines.contains("is already on"), "{lines}");
    assert_eq!(std::fs::read(drive.join(LEGACY)).unwrap(), before, "the database was rewritten");
}

#[test]
fn a_dry_run_says_what_would_go_on_and_writes_nothing() {
    let scratch = Scratch::new("add-dry");
    let first = write_song(&scratch, "first.flac");
    let second = write_song(&scratch, "second.flac");
    let drive = a_drive_with(&scratch, &first);
    let before = std::fs::read(drive.join(LEGACY)).unwrap();

    let reporter = Collected::new();
    let mut args = add_args(&drive, vec![second]);
    args.dry_run = true;
    commands::add(&args, &reporter).expect("the dry run failed");

    let lines = reporter.lines().join("\n");
    assert!(lines.contains("would add /Contents/"), "{lines}");
    assert_eq!(std::fs::read(drive.join(LEGACY)).unwrap(), before);
    assert_eq!(legacy_tracks(&drive).len(), 1);
}

#[test]
fn a_folder_with_no_database_is_refused_rather_than_made_into_a_drive() {
    let scratch = Scratch::new("add-nothing");
    let song = write_song(&scratch, "first.flac");
    let empty = scratch.path("EMPTY");
    std::fs::create_dir_all(&empty).unwrap();

    let error = commands::add(&add_args(&empty, vec![song]), &Collected::new()).unwrap_err();
    assert!(format!("{error:#}").contains("use `export`"), "{error:#}");
    assert!(!empty.join("Contents").exists(), "something was written");
}
