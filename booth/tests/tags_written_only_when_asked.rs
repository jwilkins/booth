//! Booth writes into somebody's music only where a person has said it may.
//!
//! The renaming guard beside this one counts renames. This counts the other
//! way Booth can change a file it did not make: writing into its tags. Every
//! road there today starts with a person — a button in the inspector, an
//! answer in the review inbox, a ticked row in the collection check, a job
//! somebody started, or the Settings line that says how much of what the
//! collection learns reaches the files. Each is listed below with which of
//! those it is.
//!
//! The faults this is here for arrive as additions. A tidy-up that "also
//! fixes the tag while it is there", a new kind of guess that writes its
//! answer back, a second caller of `App::write_tags` that nobody routed
//! through the question about folder-read artists: every test of the code
//! that was already there still passes. Two of the reports that led here
//! were exactly that shape — a library's own folder written into files as
//! their artist, and a typed name put back to the file name — so this reads
//! the source and counts every road in. A new one fails here, and says what
//! the rule is before anybody has to go and find out.
//!
//! Only code outside `mod tests` is counted: a test that builds a tagged file
//! to read back is not Booth writing into somebody's music.

use std::path::{Path, PathBuf};

/// Every road into a file's tags, how many of each a file holds, and why each
/// one has a person's go-ahead.
const ALLOWED: &[(&str, &str, usize, &str)] = &[
    // The writers themselves. Each runs inside a job, and every job that
    // reaches one is below with what started it.
    (
        "booth/src/job.rs",
        "tag::write_tags(",
        2,
        "Job::Retag writing what was queued (see to_retag.push below), and the names copied \
         onto the new file a conversion makes — the original is not written",
    ),
    (
        "booth/src/job.rs",
        "every::write(",
        1,
        "Job::WriteTags, started only by the inspector's \"Write these into the file\"",
    ),
    (
        "booth/src/level.rs",
        "replaygain::{write_tags",
        1,
        "ReplayGain from Normalize volume, on the track and its stems, a job somebody starts, with levelling off by default",
    ),
    (
        "booth/src/level.rs",
        "copy::copy_for_levelled(",
        1,
        "the tags carried onto a copy Normalize volume is writing, before it is put in place — \
         the original is not written",
    ),
    // Where each of those jobs is started.
    (
        "booth/src/app/tags.rs",
        "Job::WriteTags { id:",
        1,
        "the inspector's tag sheet, once \"Write these into the file\" is pressed",
    ),
    ("booth/src/app.rs", "Job::Normalize { tracks:", 1, "level_tracks, from Normalize volume"),
    (
        "booth/src/app.rs",
        "start(Job::Retag(",
        1,
        "flush_retags, which starts what to_retag holds and nothing else",
    ),
    // What fills to_retag, and what reaches those.
    (
        "booth/src/app.rs",
        "to_retag.push(",
        4,
        "write_tags for names that resemble the file's own (anything else is held in `unlike` \
         and asked about); write_genre; an `unlike` answered \"tag it anyway\"; and a row of the \
         collection check that was ticked and typed into",
    ),
    (
        "booth/src/app/update_tags.rs",
        "to_retag.push(",
        1,
        "a track picked as \"Write to the file\" on the Update tags sheet, which shows each value \
         it would write over what, once Apply is pressed",
    ),
    (
        "booth/src/app.rs",
        "self.write_tags(",
        3,
        "the inspector's Write tags button (overwrites, because it was asked to); a match \
         accepted from the inbox or by a threshold somebody set; and an edit somebody typed. The \
         last two only as Settings > Write tags says, which by default fills blanks and \
         overwrites nothing",
    ),
    (
        "booth/src/app.rs",
        "self.write_genre(",
        4,
        "a heard genre the analysis took, a guess that filled a blank or passed a threshold \
         somebody set — all three only as Settings > Write tags says, by default blanks only — \
         and a genre question answered \"take the heard one\", which overwrites because it was \
         answered, unless Write tags is never",
    ),
    (
        "booth/src/app/inbox.rs",
        "self.write_genre(",
        1,
        "a genre somebody typed over a question in the review inbox and saved, only as \
         Settings > Write tags says, the same as the inspector's Save does for the names",
    ),
];

/// What counts as a road in. A writer named in no file here is one Booth does
/// not call, and a call to it appearing is as much a new road as any.
const ROADS: &[&str] = &[
    "tag::write_tags(",
    "every::write(",
    "replaygain::{write_tags",
    "replaygain::write_tags(",
    "copy::copy_for_levelled(",
    "write_to_path(",
    "Job::WriteTags { id:",
    "Job::Normalize { tracks:",
    "start(Job::Retag(",
    "to_retag.push(",
    "self.write_tags(",
    "self.write_genre(",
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

/// The file up to its unit tests, which are always last and always
/// `#[cfg(test)] mod tests`. A `#[cfg(test)]` on anything else is a test-only
/// hook inside the program and is still counted.
fn outside_tests(text: &str) -> &str {
    text.find("\n#[cfg(test)]\nmod tests").map_or(text, |at| &text[..at])
}

#[test]
fn nothing_writes_into_a_files_tags_except_where_a_person_said_it_may() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    sources(&workspace.join("booth/src"), &mut files);
    assert!(files.len() > 20, "found too few sources to have looked in the right place");

    let mut wrong = Vec::new();
    for file in &files {
        let relative = file.strip_prefix(workspace).unwrap().to_string_lossy().replace('\\', "/");
        let whole = std::fs::read_to_string(file).unwrap();
        let text = outside_tests(&whole);
        for road in ROADS {
            let found = text.matches(road).count();
            let allowed = ALLOWED
                .iter()
                .find(|(path, pattern, ..)| *path == relative && pattern == road)
                .map_or(0, |(_, _, count, _)| *count);
            if found != allowed {
                wrong.push(format!("{relative}: {found} of `{road}`, {allowed} allowed"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "Booth must never change somebody's files without their approval. A write into a \
         file's tags starts from a button, an answer, a job somebody started or the Write tags \
         setting; a new road in is added to ALLOWED with which of those it is.\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_unit_tests_are_cut_off_where_they_start_and_not_before() {
    // If the marker stopped matching, every file would be counted whole and
    // the fixtures the tests write would fail the guard; if it matched too
    // early, the program itself would go uncounted. Both are worth knowing
    // before anybody trusts the count above.
    let app =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app.rs")).unwrap();
    let kept = outside_tests(&app);
    assert!(kept.len() < app.len(), "app.rs has unit tests, and none were cut off");
    assert!(kept.contains("fn write_tags("), "the program was cut off with the tests");
    assert!(!kept.contains("mod tests {"), "a test module was counted as the program");
}
