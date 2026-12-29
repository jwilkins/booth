//! Booth never renames a file without being asked to (Jonathan, 2026-12-15).
//!
//! Today exactly two things rename somebody's music, and both are a person
//! saying so: a **Rename** question in the review inbox answered yes, one at a
//! time and with no threshold that could answer it for them, and a row in the
//! collection check that was ticked and typed into. Both go through
//! `App::rename_files`. The inbox side of that is tested beside the inbox;
//! this is the other half — that nothing *else* has started renaming.
//!
//! A rule like this is broken by an addition, not an edit: somebody writes a
//! tidy-up that moves a file to where it "should" be, and every test of the
//! code that was already there still passes. So this reads the source and
//! counts every rename in it. A new one fails here, and the message says what
//! the rule is before anybody has to go and find out.

use std::path::{Path, PathBuf};

/// Every place a rename is allowed, how many it holds, and why it is not a
/// rename of anybody's music.
const ALLOWED: &[(&str, usize, &str)] = &[
    (
        "booth/src/app.rs",
        2,
        "App::rename_files: the file and the lyrics filed beside it, reached only from an \
         inbox Rename answered yes or a ticked row in the collection check",
    ),
    (
        "booth/src/level.rs",
        1,
        "a copy Normalize volume made, from its half-written name: onto a name nothing had, or \
         over the copy an earlier run of it made",
    ),
    ("booth/src/library.rs", 1, "library.json, written beside itself and renamed over"),
    ("booth/src/versions.rs", 1, "a track's earlier grids, cues and phrases: the same save"),
    ("booth/src/returned.rs", 1, "drive-changes.json, what drives brought back: the same save"),
    ("booth/src/swap.rs", 1, "swaps.json and what files were heard to be like: the same save"),
    (
        "booth/src/links.rs",
        3,
        "an extra copy, as a link or put back as a file, from its half-written name onto the name \
         it already had; and the record of what it was: the same save",
    ),
    ("booth/src/review.rs", 2, "review.json: the same save, and an unreadable one kept aside"),
    ("booth/src/log.rs", 1, "Booth's own log, rolled over"),
    ("booth/src/config.rs", 1, "a copy into the library, from its half-written name"),
    ("proto/musicai/src/fetch.rs", 1, "a downloaded model, from its half-written name"),
    ("proto/musicai/src/stems/roformer.rs", 1, "a model's second copy, from its half-written name"),
    ("proto/musicai/src/export/landing.rs", 1, "a file on a drive being written, not the library"),
];

fn sources(dir: &Path, into: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, into);
        } else if path.extension().is_some_and(|e| e == "rs") {
            into.push(path);
        }
    }
}

#[test]
fn nothing_renames_a_file_except_the_places_a_person_is_asked_or_the_files_are_booths_own() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for dir in ["booth/src", "proto/musicai/src"] {
        sources(&workspace.join(dir), &mut files);
    }
    assert!(files.len() > 20, "found too few sources to have looked in the right place");

    let mut wrong = Vec::new();
    for file in &files {
        let relative = file.strip_prefix(workspace).unwrap().to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(file).unwrap();
        let found = text.matches("fs::rename(").count();
        let allowed =
            ALLOWED.iter().find(|(path, ..)| *path == relative).map_or(0, |(_, count, _)| *count);
        if found != allowed {
            wrong.push(format!("{relative}: {found} renames, {allowed} allowed"));
        }
    }
    assert!(
        wrong.is_empty(),
        "Booth must never rename a file without the user's permission. A rename of somebody's \
         music goes through App::rename_files, from a question they answer; a rename of one of \
         Booth's own files is added to ALLOWED with the reason it is not theirs.\n{}",
        wrong.join("\n")
    );
}
