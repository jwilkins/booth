//! Checking the collection against the files it describes.
//!
//! A collection is a set of claims about files somebody else's programs can
//! also move, retag and delete. Every claim in it was true when it was written
//! and none of them is guaranteed still to be, so this reads the files back and
//! says where the two have come apart.
//!
//! Only what a container answers without being decoded: whether the file is
//! there, how big it is, and what its tags say. Length, sample rate and channel
//! count are not here, even though the collection holds them, because getting
//! them means decoding — the difference between a sweep of a whole library over
//! lunch and one over a weekend. They are checked by analysing, which is what
//! measured them in the first place.

use std::path::{Path, PathBuf};

use crate::library::{Field, Track};

/// One way a track and its file disagree.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// The file is not where the collection says it is.
    ///
    /// Which is not the same as gone: an unplugged drive and a deleted file
    /// look identical from here, and telling somebody their music is deleted
    /// when the drive is merely asleep would be worse than saying neither.
    Missing,
    /// The file is there, and is not the file that was read: it is a different
    /// size now.
    Resized { was: u64, now: u64 },
    /// The same size, and different bytes. Only ever found by reading them, so
    /// only ever reported by a thorough check.
    Rewritten,
    /// The file's tags answer something the collection answers differently.
    Field { field: Field, stored: String, file: String },
    /// A stem kit lists a part that is not on disk.
    StemGone { part: &'static str },
    /// The file is there and is the right file, and reaching it is slower
    /// than it should be. Not a disagreement with the collection at all — the
    /// only trouble here about the disk rather than the record — but this is
    /// the sweep that already opens every file, and the cost of not saying so
    /// lands in a booth rather than here.
    Slow(crate::storage::Slow),
    /// The file's own name says this is something else.
    ///
    /// The only trouble here that is a question rather than a correction, and
    /// the only one with two answers that might both be right: a file whose
    /// names and whose name disagree is a fingerprint that landed on the wrong
    /// record, or a file somebody renamed, or an edit filed under the
    /// original's name. Which of those it is, only a person knows.
    ///
    /// Reported only when the path names both an artist and a title, because
    /// without that there is nothing to offer in place of what is there and
    /// the report would be a complaint about somebody's filing.
    Unlike { stored: String, from_path: crate::guess::Guess },
    /// The artist is the name of a folder that holds music rather than
    /// naming who made it: the library folder, one above it, or one like
    /// `Downloads`.
    ///
    /// What an older reading of paths did to untagged files, filing every one
    /// in `~/Music/Booth` under an artist called "Booth". A question rather
    /// than a correction, like [`Trouble::Unlike`], because the right artist
    /// is not on the disk to be taken: the path says only who it is not.
    FolderArtist { stored: String, folder: String, from_path: crate::guess::Guess },
}

impl Trouble {
    /// How bad it is, worst first, for sorting and for colour.
    pub fn rank(&self) -> u8 {
        match self {
            Trouble::Missing => 0,
            Trouble::Rewritten => 1,
            Trouble::Resized { .. } => 2,
            Trouble::StemGone { .. } => 3,
            Trouble::Field { .. } => 4,
            Trouble::Unlike { .. } | Trouble::FolderArtist { .. } => 5,
            Trouble::Slow(_) => 6,
        }
    }

    /// Whether this is a question for the user rather than something to put
    /// right.
    ///
    /// Kept apart from [`Trouble::is_fixable`] because the two mean different
    /// things to the sheet: a fixable trouble goes into "take the files' word",
    /// which acts on every one of them at once, and a question must never be
    /// swept up by a button somebody pressed to mean something else.
    pub fn is_a_choice(&self) -> bool {
        matches!(self, Trouble::Unlike { .. } | Trouble::FolderArtist { .. })
    }

    /// Whether this is something the collection can put right on its own.
    ///
    /// A file's own size and tags are facts about the file, so where they
    /// differ the collection is simply out of date and can be brought up to
    /// date. A missing file is not a disagreement to settle — there is nothing
    /// to read — and what to do about it is the user's call.
    pub fn is_fixable(&self) -> bool {
        match self {
            Trouble::Missing | Trouble::Unlike { .. } | Trouble::FolderArtist { .. } => false,
            // A quarantine flag comes off. Where the file lives does not:
            // moving somebody's music out of Dropbox is their decision and
            // not one to sweep up in a button marked "take the files' word".
            Trouble::Slow(slow) => slow.fixable(),
            _ => true,
        }
    }

    pub fn what(&self) -> String {
        match self {
            Trouble::Missing => "the file is not there".to_string(),
            Trouble::Resized { was, now } => format!(
                "{} on disk, {} in the collection",
                crate::sync::bytes(*now),
                crate::sync::bytes(*was)
            ),
            Trouble::Rewritten => "same size, different bytes".to_string(),
            Trouble::Field { field, .. } => format!("{} disagrees with the file", field.name()),
            Trouble::StemGone { part } => format!("the {part} stem is gone"),
            Trouble::Unlike { .. } => "the file's own name says otherwise".to_string(),
            Trouble::FolderArtist { folder, .. } => {
                format!("the artist is the folder \u{201c}{folder}\u{201d}, which holds music rather than naming who made it")
            }
            Trouble::Slow(slow) => slow.text(),
        }
    }
}

/// What one track's check found.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub id: u32,
    pub path: PathBuf,
    pub troubles: Vec<Trouble>,
    /// The file as it reads now, for the fixes to be applied from. Absent when
    /// there was nothing to read.
    pub fresh: Option<Box<Track>>,
}

/// Read a track's file back and say where it and the collection disagree.
///
/// `deep` reads every byte to compare the hashes, which catches a file edited
/// in place without changing its length — a retag by another program, most
/// often. Without it the check is a stat and a tag read per file.
pub fn check(track: &Track, deep: bool) -> Report {
    let mut troubles = Vec::new();

    if !track.path.exists() {
        return Report {
            id: track.id,
            path: track.path.clone(),
            troubles: vec![Trouble::Missing],
            fresh: None,
        };
    }

    let fresh = crate::job::read_record(track.id, &track.path, deep);

    if fresh.bytes != track.bytes {
        troubles.push(Trouble::Resized { was: track.bytes, now: fresh.bytes });
    } else if deep
        && !track.file_hash.is_empty()
        && !fresh.file_hash.is_empty()
        && fresh.file_hash != track.file_hash
    {
        troubles.push(Trouble::Rewritten);
    }

    // Only where the file itself says something. A blank tag is not the file
    // disagreeing: it is the file having no opinion, and a name that came from
    // a fingerprint rather than from the tags is the collection knowing more
    // than the file does, which is the arrangement working rather than failing.
    let mut said = |field: Field, stored: &str, from_file: &str| {
        let (stored, from_file) = (stored.trim(), from_file.trim());
        if !from_file.is_empty() && stored != from_file {
            troubles.push(Trouble::Field {
                field,
                stored: stored.to_string(),
                file: from_file.to_string(),
            });
        }
    };
    // Not an artist the file got from a folder: taking the file's word for
    // that would put the misreading back. It is asked about below instead.
    let file_misread = crate::guess::is_misread_artist(&track.path, &fresh.artist);
    if !file_misread {
        said(Field::Artist, &track.artist, &fresh.artist);
    }
    said(Field::Album, &track.album, &fresh.album);
    // The title only when the file was tagged with one. `read_record` falls
    // back to the file name for a track with no title tag, and reporting that
    // as the file's answer would turn every renamed file into a disagreement.
    if fresh.from_tags {
        said(Field::Title, &track.title, &fresh.title);
    }
    // The genre only where the collection has none. One it has that differs
    // from the file's is usually the model's hearing or an answer somebody
    // gave to the question about it, and reporting that here would ask the
    // same thing twice and undo the answer with the footer's one button. A
    // blank one is the file knowing something the list is not showing.
    if track.genre.trim().is_empty() {
        said(Field::Genre, &track.genre, &fresh.genre);
    }
    said(
        Field::Year,
        &track.year.map(|y| y.to_string()).unwrap_or_default(),
        &fresh.year.map(|y| y.to_string()).unwrap_or_default(),
    );

    for (part, at) in track.stems.each() {
        if at.is_some_and(|path| !path.exists()) {
            troubles.push(Trouble::StemGone { part });
        }
    }

    // How fast the file is going to answer when a deck asks for it. Cheap —
    // one attribute lookup and a walk up the path — and the only place in the
    // program that already has every file's path in hand at a moment when
    // somebody is asking what is wrong with their library.
    for slow in crate::storage::slow(&track.path) {
        troubles.push(Trouble::Slow(slow));
    }

    // And what the file is called, which is evidence of its own and the one
    // thing here nobody has been comparing. A track named one thing in the
    // collection and filed under another is worth a look either way round:
    // the tags may be wrong, or the file may have been renamed since.
    let named = format!("{} {}", track.artist.trim(), track.title.trim());
    let file_name = track.path.file_name().unwrap_or_default().to_string_lossy();
    let from_path = crate::guess::from_path(&track.path);
    // The collection's artist, or failing that the file's: a misreading
    // written into the tags is still there after the collection is put right.
    let misread = [&track.artist, &fresh.artist]
        .into_iter()
        .filter(|artist| crate::guess::is_misread_artist(&track.path, artist))
        .find_map(|artist| crate::guess::folder_named(&track.path, artist));
    if let Some(folder) = misread {
        troubles.push(Trouble::FolderArtist {
            stored: format!("{} — {}", track.artist.trim(), track.title.trim()),
            folder,
            from_path,
        });
    } else if !named.trim().is_empty()
        && from_path.is_strong()
        && !crate::guess::resembles(&file_name, &track.artist, &track.title)
    {
        troubles.push(Trouble::Unlike {
            stored: format!("{} — {}", track.artist.trim(), track.title.trim()),
            from_path,
        });
    }

    troubles.sort_by_key(|trouble| trouble.rank());
    match troubles.is_empty() {
        true => crate::debug!("#{} is as the collection describes it", track.id),
        false => crate::debug!(
            "#{} {}: {}",
            track.id,
            track.path.display(),
            troubles.iter().map(Trouble::what).collect::<Vec<_>>().join(", ")
        ),
    }
    Report { id: track.id, path: track.path.clone(), troubles, fresh: Some(Box::new(fresh)) }
}

/// Playable files in the library folder that no track points at.
///
/// The other half of the question: the checks above ask whether every track
/// still has its file, and this asks whether every file is still somebody's
/// track. A rip that failed halfway through the import, or an album copied in
/// by hand, is in the folder and in no playlist and would never be played.
pub fn orphans(library: &Path, known: &[PathBuf]) -> Vec<PathBuf> {
    if library.as_os_str().is_empty() || !library.is_dir() {
        return Vec::new();
    }
    let Ok(found) = booth_cli::discover::collect_library(&[library.to_path_buf()], true) else {
        return Vec::new();
    };
    // Compared as the collection stores them, which is how they were written
    // when the file was imported from this same folder.
    let known: std::collections::HashSet<&Path> = known.iter().map(|p| p.as_path()).collect();
    found.into_iter().filter(|path| !known.contains(path.as_path())).collect()
}

/// What a FAT or exFAT stick will not have in a file name.
const NOT_ON_A_STICK: &str = "/\\:*?\"<>|";

/// Why a file name typed into the check's sheet cannot be used, or `None` if
/// it can. The extension is not part of it; that stays as it is.
///
/// Stricter than the disk the library is on, because a file this program puts
/// on a drive keeps its name there, and a name the stick will not take is
/// found out on the night rather than here: anything FAT and exFAT refuse is
/// refused, and so is a name ending in a dot, which they drop.
pub fn file_name_problem(stem: &str) -> Option<String> {
    let stem = stem.trim();
    if stem.is_empty() {
        return Some("a file needs a name".to_string());
    }
    if let Some(c) = stem.chars().find(|c| c.is_control() || NOT_ON_A_STICK.contains(*c)) {
        return Some(match c.is_control() {
            true => "a file name cannot hold a control character".to_string(),
            false => format!("a drive will not take {c} in a file name"),
        });
    }
    if stem.ends_with('.') {
        return Some("a drive drops a dot at the end of a file name".to_string());
    }
    None
}

/// A file name for a track called `artist — title`: `Artist - Title`, with
/// whatever [`file_name_problem`] would refuse put as `_`.
pub fn file_name_for(artist: &str, title: &str) -> String {
    let name = format!("{} - {}", artist.trim(), title.trim());
    let cleaned: String = name
        .chars()
        .map(|c| match c.is_control() || NOT_ON_A_STICK.contains(c) {
            true => '_',
            false => c,
        })
        .collect();
    cleaned.trim().trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;

    #[test]
    fn a_file_name_a_stick_would_refuse_is_refused_here_first() {
        assert_eq!(file_name_problem("Peverelist - Roll With The Punches"), None);
        assert_eq!(file_name_problem("Ø - Ünlaut (Edit)"), None, "any letter will do");
        assert!(file_name_problem("").is_some());
        assert!(file_name_problem("   ").is_some());
        assert!(file_name_problem("AC/DC - Thunderstruck").unwrap().contains('/'));
        assert!(file_name_problem("What?").unwrap().contains('?'));
        assert!(file_name_problem("Mix: Part 1").is_some());
        assert!(file_name_problem("left\\right").unwrap().contains('\\'));
        assert!(file_name_problem("a\tb").is_some(), "a control character");
        assert!(file_name_problem("Unfinished.").is_some());
    }

    #[test]
    fn a_file_named_after_a_track_is_one_a_stick_will_take() {
        assert_eq!(
            file_name_for("Peverelist", "Roll With The Punches"),
            "Peverelist - Roll With The Punches"
        );
        assert_eq!(file_name_for("AC/DC", "What?"), "AC_DC - What_");
        assert_eq!(file_name_for(" Batu ", " Marius... "), "Batu - Marius");
        assert_eq!(file_name_problem(&file_name_for("A:B", "C*D")), None);
    }

    /// A directory with one real file in it, and the track that describes it.
    fn a_file(name: &str, bytes: &[u8]) -> (PathBuf, Library, u32) {
        let dir = std::env::temp_dir().join(format!("booth-verify-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("track.flac");
        std::fs::write(&path, bytes).unwrap();

        let mut library = Library::new();
        let id = library.add(&path);
        let track = library.get_mut(id).unwrap();
        track.bytes = bytes.len() as u64;
        (dir, library, id)
    }

    #[test]
    fn a_collection_that_matches_its_files_has_nothing_to_report() {
        let (dir, library, id) = a_file("clean", b"some audio");
        let report = check(library.get(id).unwrap(), false);
        assert!(report.troubles.is_empty(), "{:?}", report.troubles);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A real file at a chosen path, and the track that describes it.
    fn a_file_named(name: &str, at: &str) -> (PathBuf, Library, u32) {
        let dir = std::env::temp_dir().join(format!("booth-verify-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(at);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"some audio").unwrap();

        let mut library = Library::new();
        let id = library.add(&path);
        let track = library.get_mut(id).unwrap();
        track.bytes = 10;
        (dir, library, id)
    }

    #[test]
    fn a_file_filed_under_another_name_is_a_question_with_two_answers() {
        let (dir, mut library, id) = a_file_named("unlike", "Batu/Marius/01 - Marius.flac");
        {
            let track = library.get_mut(id).unwrap();
            track.artist = "Peverelist".into();
            track.title = "Roll With The Punches".into();
        }
        let report = check(library.get(id).unwrap(), false);

        let found = report
            .troubles
            .iter()
            .find_map(|trouble| match trouble {
                Trouble::Unlike { stored, from_path } => Some((stored.clone(), from_path.clone())),
                _ => None,
            })
            .unwrap_or_else(|| {
                panic!("nothing said the file name disagrees: {:?}", report.troubles)
            });

        assert_eq!(found.0, "Peverelist — Roll With The Punches");
        assert_eq!(found.1.artist, "Batu");
        assert_eq!(found.1.title, "Marius");

        // A question, not a fault: it must never be swept up by the button
        // that takes the files' word for everything at once.
        let trouble = report.troubles.iter().find(|t| t.is_a_choice()).unwrap();
        assert!(!trouble.is_fixable());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_artist_named_after_the_library_folder_is_a_question_to_repair() {
        let (dir, mut library, id) = a_file_named("library-artist", "Crates/Marius.flac");
        crate::guess::keep_out(&dir.join("Crates"));
        {
            let track = library.get_mut(id).unwrap();
            track.artist = "Crates".into();
            track.title = "Marius".into();
        }
        let report = check(library.get(id).unwrap(), false);
        let found = report.troubles.iter().find_map(|trouble| match trouble {
            Trouble::FolderArtist { folder, from_path, .. } => {
                Some((folder.clone(), from_path.clone()))
            }
            _ => None,
        });
        let (folder, from_path) =
            found.unwrap_or_else(|| panic!("not noticed: {:?}", report.troubles));
        assert_eq!(folder, "Crates");
        assert!(
            from_path.artist.is_empty(),
            "the repair offered the same misreading: {from_path:?}"
        );
        let trouble =
            report.troubles.iter().find(|t| matches!(t, Trouble::FolderArtist { .. })).unwrap();
        // Asked, never swept up by "take the files' word".
        assert!(trouble.is_a_choice());
        assert!(!trouble.is_fixable());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_default_library_folder_as_an_artist_is_noticed_without_being_told_where_it_is() {
        let (dir, mut library, id) = a_file_named("booth-artist", "Booth/Marius.flac");
        {
            let track = library.get_mut(id).unwrap();
            track.artist = "Booth".into();
            track.title = "Marius".into();
        }
        let report = check(library.get(id).unwrap(), false);
        assert!(
            report.troubles.iter().any(|t| matches!(t, Trouble::FolderArtist { .. })),
            "{:?}",
            report.troubles
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_named_after_what_it_holds_is_not_a_question() {
        let (dir, mut library, id) =
            a_file_named("alike", "Peverelist/Tessellations/02 - Roll With The Punches.flac");
        {
            let track = library.get_mut(id).unwrap();
            track.artist = "Peverelist".into();
            track.title = "Roll With The Punches".into();
        }
        let report = check(library.get(id).unwrap(), false);
        assert!(!report.troubles.iter().any(|t| t.is_a_choice()), "{:?}", report.troubles);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_whose_name_offers_nothing_is_not_a_question_either() {
        // `track04.mp3` disagrees with everything, and has nothing to put in
        // its place. Reporting it would be a complaint about somebody's filing
        // rather than a difference they can settle.
        let (dir, mut library, id) = a_file_named("bare", "Downloads/track04.flac");
        {
            let track = library.get_mut(id).unwrap();
            track.artist = "Peverelist".into();
            track.title = "Roll With The Punches".into();
        }
        let report = check(library.get(id).unwrap(), false);
        assert!(!report.troubles.iter().any(|t| t.is_a_choice()), "{:?}", report.troubles);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_track_with_no_names_of_its_own_has_nothing_to_disagree_with() {
        let (dir, library, id) = a_file_named("unnamed", "Batu/Marius/01 - Marius.flac");
        let report = check(library.get(id).unwrap(), false);
        assert!(!report.troubles.iter().any(|t| t.is_a_choice()), "{:?}", report.troubles);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_is_not_there_is_the_only_thing_reported_about_it() {
        // Nothing else can be true of a file that cannot be read, and a list
        // saying the tags disagree with a file that is not there would be
        // noise on top of the one thing worth knowing.
        let mut library = Library::new();
        let id = library.add(Path::new("/nowhere/at/all/missing.flac"));
        let report = check(library.get(id).unwrap(), false);
        assert_eq!(report.troubles, vec![Trouble::Missing]);
        assert!(report.fresh.is_none(), "there was nothing to read");
        assert!(!report.troubles[0].is_fixable(), "nothing here can be put right by reading");
    }

    #[test]
    fn a_file_that_changed_size_is_not_the_file_that_was_read() {
        let (dir, mut library, id) = a_file("resized", b"some audio");
        library.get_mut(id).unwrap().bytes = 999_999;

        let report = check(library.get(id).unwrap(), false);
        assert_eq!(report.troubles, vec![Trouble::Resized { was: 999_999, now: 10 }]);
        assert!(report.troubles[0].is_fixable());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_rewritten_at_the_same_length_is_only_found_by_reading_it() {
        let (dir, mut library, id) = a_file("rewritten", b"some audio");
        {
            let track = library.get_mut(id).unwrap();
            track.file_hash = "NOT-THE-HASH-OF-THAT".into();
        }

        let shallow = check(library.get(id).unwrap(), false);
        assert!(shallow.troubles.is_empty(), "a stat cannot see this: {:?}", shallow.troubles);

        let deep = check(library.get(id).unwrap(), true);
        assert_eq!(deep.troubles, vec![Trouble::Rewritten]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_blank_tag_is_the_file_having_no_opinion_rather_than_a_disagreement() {
        // The file has no tags at all. The collection knowing the artist — from
        // a fingerprint, or because somebody typed it — is the arrangement
        // working, not a fault to report.
        let (dir, mut library, id) = a_file("quiet", b"not really a flac");
        {
            let track = library.get_mut(id).unwrap();
            track.artist = "Peverelist".into();
            track.album = "Livity Sound".into();
            track.year = Some(2019);
        }

        let report = check(library.get(id).unwrap(), false);
        assert!(report.troubles.is_empty(), "{:?}", report.troubles);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A real FLAC whose genre tag says `genre`, and the track for it.
    fn a_file_tagged_with_genre(name: &str, genre: &str) -> (PathBuf, Library, u32) {
        use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
        let dir = std::env::temp_dir().join(format!("booth-verify-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("track.flac");
        let audio = booth_cli::audio::Audio::new(44_100, vec![vec![0.0; 4_410]; 2]).unwrap();
        write_file(&path, &audio, Codec::Flac, &EncodeOptions::default()).unwrap();
        booth_cli::tag::write_tags(
            &path,
            &booth_cli::tag::Metadata { genre: Some(genre.into()), ..Default::default() },
            booth_cli::tag::OnExisting::Overwrite,
            None,
        )
        .unwrap();
        let mut library = Library::new();
        let id = library.add(&path);
        let track = library.get_mut(id).unwrap();
        track.bytes = std::fs::metadata(&path).unwrap().len();
        (dir, library, id)
    }

    #[test]
    fn a_blank_genre_where_the_file_has_one_is_offered_from_the_file() {
        let (dir, library, id) = a_file_tagged_with_genre("genre-blank", "Tech House");
        let report = check(library.get(id).unwrap(), false);
        let genre = report.troubles.iter().find_map(|trouble| match trouble {
            Trouble::Field { field: Field::Genre, stored, file } => Some((stored, file)),
            _ => None,
        });
        assert_eq!(genre, Some((&String::new(), &"Tech House".to_string())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_genre_the_collection_has_is_not_reported_against_the_files() {
        // Most likely the model's, or an answer to the question about it,
        // which the footer's one button would otherwise undo.
        let (dir, mut library, id) = a_file_tagged_with_genre("genre-kept", "Tech House");
        library.get_mut(id).unwrap().genre = "Minimal".into();
        let report = check(library.get(id).unwrap(), false);
        assert!(
            !report
                .troubles
                .iter()
                .any(|t| matches!(t, Trouble::Field { field: Field::Genre, .. })),
            "{:?}",
            report.troubles
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stem_the_kit_lists_and_the_disk_does_not_have_is_reported() {
        let (dir, mut library, id) = a_file("stems", b"some audio");
        {
            let track = library.get_mut(id).unwrap();
            track.stems.vocals = Some(dir.join("gone-vocals.flac"));
            track.stems.drums = Some(dir.join("track.flac"));
        }

        let report = check(library.get(id).unwrap(), false);
        assert_eq!(report.troubles, vec![Trouble::StemGone { part: "vocals" }]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_track_kept_inside_a_sync_folder_is_reported_as_slow_rather_than_wrong() {
        // Nothing disagrees: the file is there and is the file. What the check
        // has to say is that opening it may mean downloading it, which is the
        // sort of thing a deck finds out two bars before the drop.
        let dir = std::env::temp_dir()
            .join(format!("booth-verify-synced-{}", std::process::id()))
            .join("Dropbox")
            .join("Music");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("track.flac");
        std::fs::write(&path, b"some audio").unwrap();

        let mut library = Library::new();
        let id = library.add(&path);
        library.get_mut(id).unwrap().bytes = 10;

        let report = check(library.get(id).unwrap(), false);
        assert_eq!(report.troubles, vec![Trouble::Slow(crate::storage::Slow::Synced("Dropbox"))]);
        assert!(
            !report.troubles[0].is_fixable(),
            "moving somebody's music out of Dropbox is their decision, not a button's"
        );

        let _ = std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn a_file_in_the_library_folder_that_nobody_knows_about_is_found() {
        let dir = std::env::temp_dir().join(format!("booth-verify-orphans-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Peverelist")).unwrap();
        let known = dir.join("Peverelist").join("known.flac");
        let stray = dir.join("Peverelist").join("stray.flac");
        std::fs::write(&known, b"a").unwrap();
        std::fs::write(&stray, b"b").unwrap();

        let found = orphans(&dir, std::slice::from_ref(&known));
        assert_eq!(found, vec![stray.clone()], "the file nobody points at was not found");

        assert!(orphans(&dir, &[known, stray]).is_empty(), "everything is known");
        assert!(orphans(Path::new(""), &[]).is_empty(), "no library folder, nothing to walk");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
