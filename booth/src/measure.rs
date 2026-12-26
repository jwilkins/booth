//! How good Find missing is, asked of a real library.
//!
//! The weights in [`crate::missing::weigh`] are reasoned, and the percentage
//! they come to is only worth a threshold if it is right about as often as it
//! says. A library whose files are all there knows the answers: take tracks
//! whose files are present, say they are missing in the ways files go missing,
//! search, and see whether what is offered is the file it should be.
//!
//! Nothing is moved, renamed or written to do it. What is changed is what the
//! search is told a track was, which comes to the same thing: a file renamed
//! since it was read, and a track remembered under another name than its file
//! has, are the same to a search.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::library::Library;
use crate::missing::{self, Evidence, Gap, Here, Missing, OnDisk, Opened, Reader};

/// The most tracks asked about, spread evenly through the library: enough for
/// a one in a thousand mistake to show, and a few minutes rather than an hour.
const TRACKS: usize = 2000;

/// The confidence auto-relinking starts at when it is first ticked.
const CUT: f32 = 0.95;

/// A way for a file to go missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Moved,
    Renamed,
    /// Renamed, with a few kilobytes of tags taken out since.
    RenamedRetagged,
    /// Renamed, and known only from rekordbox, which hashes no audio.
    RenamedUnhashed,
    Reencoded,
    /// Not there at all, nor any copy of it, so that whatever is offered is
    /// wrong.
    Deleted,
}

impl Way {
    pub const ALL: [Way; 6] = [
        Way::Moved,
        Way::Renamed,
        Way::RenamedRetagged,
        Way::RenamedUnhashed,
        Way::Reencoded,
        Way::Deleted,
    ];

    fn name(self) -> &'static str {
        match self {
            Way::Moved => "moved to another folder",
            Way::Renamed => "renamed",
            Way::RenamedRetagged => "renamed and retagged",
            Way::RenamedUnhashed => "renamed, from rekordbox",
            Way::Reencoded => "converted, same name",
            Way::Deleted => "deleted, not there",
        }
    }

    /// The track as it would be remembered if its file had gone this way.
    fn disguise(self, mut entry: Missing) -> Missing {
        let was = PathBuf::from(&entry.was);
        let part =
            |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
        let (stem, extension) = (part(was.file_stem()), part(was.extension()));
        entry.was = match self {
            Way::Moved | Way::Deleted => format!("/gone/{stem}.{extension}"),
            Way::Renamed | Way::RenamedRetagged | Way::RenamedUnhashed => {
                format!("/gone/{}.{extension}", id(&entry))
            }
            Way::Reencoded => {
                let other = if extension.eq_ignore_ascii_case("mp3") { "flac" } else { "mp3" };
                format!("/gone/{stem}.{other}")
            }
        };
        match self {
            Way::RenamedRetagged => entry.bytes += 3_000,
            Way::RenamedUnhashed => entry.audio_hash.clear(),
            Way::Reencoded => {
                entry.bytes = entry.bytes / 10 * 13;
                if !entry.audio_hash.is_empty() {
                    entry.audio_hash = "another encoding".into();
                }
            }
            _ => {}
        }
        entry
    }
}

fn id(entry: &Missing) -> String {
    match entry.gap {
        Gap::Track(id) => format!("zq{id}"),
        Gap::Wanted(at) => format!("zw{at}"),
    }
}

/// What became of one track in one search.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub way: Way,
    /// The confidence, whether it was the right file, whether it was in doubt,
    /// and the evidence; or nothing, where nothing was offered.
    pub find: Option<(f32, bool, bool, Evidence)>,
}

/// Ask for `library`'s present tracks as if each had gone missing, among
/// `files`. `None` if stopped.
pub fn measure(library: &Library, files: &[OnDisk], reader: &Reader) -> Option<Vec<Outcome>> {
    let there: HashMap<&Path, &OnDisk> = files.iter().map(|f| (f.path.as_path(), f)).collect();
    // Every track with a file, as a hole the shape of itself.
    let all: Vec<(Missing, &OnDisk)> =
        missing::queue(library, Path::new(""), &Here::default(), |_| false)
            .into_iter()
            .filter(|m| matches!(m.gap, Gap::Track(_)))
            .filter_map(|m| {
                let file = *there.get(Path::new(&m.was))?;
                Some((Missing { bytes: file.bytes, ..m }, file))
            })
            .collect();
    let every = all.len().div_ceil(TRACKS).max(1);
    let asked: Vec<&(Missing, &OnDisk)> = all.iter().step_by(every).collect();

    // Read once, and answered from here for each way.
    let opened: HashMap<PathBuf, Opened> = {
        use rayon::prelude::*;
        let read = files
            .par_iter()
            .filter(|_| !(reader.stop)())
            .filter_map(|f| Some((f.path.clone(), (reader.open)(&f.path)?)));
        read.collect()
    };
    let known: HashMap<&Path, &str> = library
        .tracks
        .iter()
        .filter(|t| !t.audio_hash.is_empty())
        .map(|t| (t.path.as_path(), t.audio_hash.as_str()))
        .collect();
    let hash = |path: &Path| match known.get(path) {
        Some(hash) => Some(hash.to_string()),
        None => (reader.hash)(path),
    };
    let same_file = |a: &OnDisk, b: &OnDisk| {
        let audio = |f: &OnDisk| opened.get(&f.path).and_then(|o| o.audio_bytes);
        a.path == b.path
            || a.bytes == b.bytes
            || (audio(a).is_some() && audio(a) == audio(b))
            || matches!((known.get(&*a.path), known.get(&*b.path)), (Some(a), Some(b)) if a == b)
    };

    // The files asked about and every copy of them, by the same rule that calls
    // a find right: a deleted track with a backup is not a deleted track.
    let audio = |f: &OnDisk| opened.get(&f.path).and_then(|o| o.audio_bytes);
    let (mut paths, mut sizes) = (HashSet::new(), HashSet::new());
    let (mut audios, mut hashes) = (HashSet::new(), HashSet::<&str>::new());
    for (_, file) in &asked {
        paths.insert(file.path.as_path());
        sizes.insert(file.bytes);
        audios.extend(audio(file));
        hashes.extend(known.get(file.path.as_path()));
    }
    let asked_for = |f: &OnDisk| {
        paths.contains(f.path.as_path())
            || sizes.contains(&f.bytes)
            || audio(f).is_some_and(|n| audios.contains(&n))
            || known.get(f.path.as_path()).is_some_and(|hash| hashes.contains(hash))
    };

    let mut outcomes = Vec::new();
    for way in Way::ALL {
        let left: Vec<OnDisk> = match way {
            Way::Deleted => files.iter().filter(|f| !asked_for(f)).cloned().collect(),
            _ => files.to_vec(),
        };
        let queue: Vec<Missing> =
            asked.iter().map(|(entry, _)| way.disguise(entry.clone())).collect();
        let again = Reader {
            open: &|path| opened.get(path).cloned(),
            hash: &hash,
            stop: reader.stop,
            progress: &|_, _| {},
        };
        let found = missing::search(&queue, &left, &again)?;
        let found: HashMap<Gap, _> =
            found.into_iter().map(|(c, seen)| (c.gap, (c, seen))).collect();
        for (entry, file) in &asked {
            let find = found.get(&entry.gap).and_then(|(candidate, seen)| {
                let right = same_file(file, there[candidate.path.as_path()]);
                Some((candidate.confidence, right, candidate.doubt.is_some(), seen.evidence?))
            });
            outcomes.push(Outcome { way, find });
        }
        (reader.progress)(outcomes.len(), asked.len() * Way::ALL.len());
    }
    Some(outcomes)
}

/// The outcomes as a person reads them: how each way of going missing fared,
/// and how often each confidence was right.
pub fn report(outcomes: &[Outcome]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<26}{:>8}{:>8}{:>8}{:>9}{:>16}{:>16}",
        "how it went missing",
        "tracks",
        "right",
        "wrong",
        "nothing",
        "relinked right",
        "relinked wrong"
    );
    for way in Way::ALL {
        let these: Vec<&Outcome> = outcomes.iter().filter(|o| o.way == way).collect();
        let finds = || these.iter().filter_map(|o| o.find.as_ref());
        let count = |right: bool| finds().filter(|f| f.1 == right).count();
        let relinked = |right: bool| finds().filter(|f| f.1 == right && !f.2 && f.0 >= CUT).count();
        let _ = writeln!(
            out,
            "{:<26}{:>8}{:>8}{:>8}{:>9}{:>16}{:>16}",
            way.name(),
            these.len(),
            count(true),
            count(false),
            these.len() - finds().count(),
            relinked(true),
            relinked(false)
        );
    }
    let _ = writeln!(
        out,
        "\nRelinked: what auto-relink at {:.0}% would do without asking.\n\n{:<14}{:>8}{:>10}",
        CUT * 100.0,
        "said",
        "finds",
        "right"
    );
    let bands = [(0.99, 1.01), (0.95, 0.99), (0.9, 0.95), (0.7, 0.9), (0.5, 0.7), (0.0, 0.5)];
    for (from, to) in bands {
        let these: Vec<bool> = outcomes
            .iter()
            .filter_map(|o| o.find.as_ref())
            .filter(|f| (from..to).contains(&f.0))
            .map(|f| f.1)
            .collect();
        let share = match these.len() {
            0 => "-".to_string(),
            n => format!("{:.1}%", 100.0 * these.iter().filter(|r| **r).count() as f64 / n as f64),
        };
        let said = format!("{:.0} to {:.0}%", from * 100.0, (to * 100.0_f32).min(100.0));
        let _ = writeln!(out, "{said:<14}{:>8}{share:>10}", these.len());
    }
    out
}

/// Every find as a row of what it was weighed on, for working out weights
/// from. No names and no paths: it is to be handed to somebody.
pub fn rows(outcomes: &[Outcome]) -> String {
    let mut out = String::from(
        "way,confidence,right,doubt,same_name,same_stem,words_in_name,size,length,any_name,same_audio,tags,\
         folders,same_extension\n",
    );
    for outcome in outcomes {
        let Some((confidence, right, doubt, e)) = &outcome.find else {
            let _ = writeln!(out, "{:?},,,,,,,,,,,,,", outcome.way);
            continue;
        };
        let _ = writeln!(
            out,
            "{:?},{confidence:.4},{right},{doubt},{},{},{},{:?},{:?},{},{},{:?},{},{}",
            outcome.way,
            e.same_name,
            e.same_stem,
            e.words_in_name,
            e.size,
            e.length,
            e.any_name,
            e.same_audio.map_or("unknown".to_string(), |s| s.to_string()),
            e.tags,
            e.folders,
            e.same_extension
        );
    }
    out
}

/// Measure the library at `path` against the files a search of this computer
/// looks among, and write the rows to `to`.
pub fn run(path: &Path, to: &Path) -> anyhow::Result<()> {
    let home = path.parent().unwrap_or(Path::new("."));
    run_among(path, &missing::search_roots(&Here::now(), home), to)
}

/// [`run`], among the files under `roots`. The library is read and never saved.
fn run_among(path: &Path, roots: &[PathBuf], to: &Path) -> anyhow::Result<()> {
    // Not started afresh where there is none, as the window would: a report on
    // an empty library looks like a report.
    anyhow::ensure!(path.is_file(), "there is no library at {}", path.display());
    let library = Library::load(path)?;
    println!("Looking for music on this computer. Nothing in the library or the files is changed.");
    // The library's own files first, under the paths it has for them, then
    // whatever else is there. Told apart by where they really are: a file
    // reached by two paths is one file.
    let mut there: HashSet<PathBuf> = HashSet::new();
    let mut files = Vec::new();
    let mut add = |file: OnDisk| {
        let real = file.path.canonicalize().unwrap_or_else(|_| file.path.clone());
        if there.insert(real) {
            files.push(file);
        }
    };
    for track in library.tracks.iter().filter(|t| t.parent.is_none()) {
        let Ok(meta) = std::fs::metadata(&track.path) else { continue };
        if meta.is_file() {
            add(OnDisk { path: track.path.clone(), bytes: meta.len() });
        }
    }
    missing::walk(roots, &|| false).into_iter().for_each(add);
    files.retain(|f| !missing::only_online(&f.path));
    println!("Reading {}.", crate::library::plural(files.len(), "audio file"));
    let started = std::time::Instant::now();
    let reader = Reader {
        open: &crate::job::open_found,
        hash: &|path| booth_cli::hash::audio_sha256(path).ok(),
        stop: &|| false,
        progress: &|done, of| println!("  {done} of {of} searches"),
    };
    let outcomes = measure(&library, &files, &reader).unwrap_or_default();
    anyhow::ensure!(!outcomes.is_empty(), "no track in the library has its file here to ask about");
    println!("\n{}\nTook {:.0?}.", report(&outcomes), started.elapsed());
    std::fs::write(to, rows(&outcomes))?;
    println!("Every search as a row, with no names or paths in it: {}", to.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_library(tracks: usize) -> (Library, Vec<OnDisk>) {
        let mut library = Library::new();
        let mut files = Vec::new();
        for n in 0..tracks {
            let (artist, title) = (format!("{} Band", word(n / 8 + 1)), word(n * 7 + 90_001));
            let path = PathBuf::from(format!("/m/{artist}/{artist} - {title}.mp3"));
            let bytes = 7_000_000 + (n as u64 * 7_919) % 6_000_000;
            let id = library.add(&path);
            let track = library.get_mut(id).unwrap();
            (track.artist, track.title) = (artist, title);
            (track.bytes, track.audio_hash) = (bytes, format!("hash{n}"));
            track.duration_secs = 180.0 + (n * 37 % 2400) as f64 / 10.0;
            files.push(OnDisk { path, bytes });
        }
        (library, files)
    }

    /// A made-up word, a different one for every number, with first letters
    /// and lengths as spread out as real words' are.
    fn word(n: usize) -> String {
        let mut x = n.wrapping_mul(2_654_435_761) % 1_000_000_007;
        let long = 5 + x % 5;
        let mut said = String::new();
        for at in 0..long {
            let letters: &[u8] = if at % 2 == 0 { b"bdfgklmnprstvz" } else { b"aeiou" };
            said.push(letters[x % letters.len()] as char);
            x = x / letters.len() + 7 * at;
        }
        said
    }

    fn ask(library: &Library, files: &[OnDisk]) -> Vec<Outcome> {
        let known: HashMap<PathBuf, Opened> = library
            .tracks
            .iter()
            .map(|t| {
                let tags = booth_cli::tag::Metadata {
                    artist: Some(t.artist.clone()),
                    title: Some(t.title.clone()),
                    ..Default::default()
                };
                let audio_bytes = Some(t.bytes - 2_000);
                (
                    t.path.clone(),
                    Opened { tags: Some(tags), secs: Some(t.duration_secs), audio_bytes },
                )
            })
            .collect();
        let reader = Reader {
            open: &|path| known.get(path).cloned(),
            hash: &|_| None,
            stop: &|| false,
            progress: &|_, _| {},
        };
        measure(library, files, &reader).unwrap()
    }

    #[test]
    fn a_library_that_is_all_there_is_found_every_way_but_deleted() {
        let (library, files) = a_library(300);
        let before = library.tracks.clone();
        let outcomes = ask(&library, &files);
        assert_eq!(outcomes.len(), 300 * Way::ALL.len());
        for way in Way::ALL {
            let right = outcomes
                .iter()
                .filter(|o| o.way == way && o.find.as_ref().is_some_and(|f| f.1))
                .count();
            match way {
                Way::Deleted => assert_eq!(right, 0, "there is no right file to find"),
                _ => assert!(right >= 295, "{way:?}: {right} of 300"),
            }
        }
        assert_eq!(library.tracks, before);
        let said = report(&outcomes);
        assert!(said.contains("renamed, from rekordbox"), "{said}");
    }

    #[test]
    fn a_deleted_track_has_no_copy_left_either() {
        let (library, mut files) = a_library(30);
        // A backup drive with all of it on, which every track would be found on.
        files.extend(files.clone().into_iter().map(|f| OnDisk {
            path: Path::new("/backup").join(f.path.strip_prefix("/").unwrap()),
            ..f
        }));
        let outcomes = ask(&library, &files);
        let right = |way| {
            let these = outcomes.iter().filter(|o| o.way == way);
            these.filter(|o| o.find.as_ref().is_some_and(|f| f.1)).count()
        };
        assert_eq!((right(Way::Moved), right(Way::Deleted)), (30, 0));
    }

    #[test]
    fn the_rows_handed_over_have_no_names_in_them() {
        let (library, files) = a_library(20);
        let rows = rows(&ask(&library, &files));
        assert_eq!(rows.lines().count(), 1 + 20 * Way::ALL.len());
        let columns = rows.lines().next().unwrap().split(',').count();
        assert!(rows.lines().all(|row| row.split(',').count() == columns), "{rows}");
        for track in &library.tracks {
            assert!(!rows.contains(&track.title) && !rows.contains(&track.artist));
        }
    }

    #[test]
    fn measuring_real_files_changes_neither_them_nor_the_library() {
        use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
        let dir = std::env::temp_dir().join(format!("booth-measure-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut library = Library::new();
        let mut files = Vec::new();
        for (n, title) in ["Marrow", "Sirens", "Erosion"].into_iter().enumerate() {
            let path = dir.join("music").join(format!("Batu - {title}.flac"));
            let tone: Vec<f32> = (0..44_100 * (n + 2))
                .map(|i| (i as f32 * 0.01 * (n + 1) as f32).sin() * 0.3)
                .collect();
            let audio = booth_cli::audio::Audio::new(44_100, vec![tone.clone(), tone]).unwrap();
            write_file(&path, &audio, Codec::Flac, &EncodeOptions::default()).unwrap();
            let id = library.add(&path);
            let track = library.get_mut(id).unwrap();
            (track.artist, track.title) = ("Batu".into(), title.into());
            files.push(path);
        }
        let (at, to) = (dir.join("library.json"), dir.join("rows.csv"));
        assert!(run_among(&at, &[], &to).is_err(), "no library is not an empty one");
        library.save(&at).unwrap();
        let bytes = |paths: &[PathBuf]| -> Vec<Vec<u8>> {
            paths.iter().map(|p| std::fs::read(p).unwrap()).collect()
        };
        files.push(at.clone());
        let before = bytes(&files);
        run_among(&at, &[dir.join("music")], &to).unwrap();
        assert_eq!(bytes(&files), before);
        let rows = std::fs::read_to_string(&to).unwrap();
        assert_eq!(rows.lines().count(), 1 + 3 * Way::ALL.len(), "{rows}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "a measure of speed, for an optimised build"]
    fn searching_fifty_thousand_files_for_two_thousand_tracks_is_quick() {
        // The tracks asked about, among many more that the library never had:
        // adding one to a library looks through it, which is not what is timed.
        let (library, mut files) = a_library(2_000);
        files.extend((2_000..50_000).map(|n| OnDisk {
            path: format!("/m/{} Band/{}.mp3", word(n / 8 + 1), word(n * 7 + 90_001)).into(),
            bytes: 7_000_000 + (n as u64 * 7_919) % 6_000_000,
        }));
        let started = std::time::Instant::now();
        let outcomes = ask(&library, &files);
        eprintln!(
            "{} searches in {:.1?}\n{}",
            Way::ALL.len(),
            started.elapsed(),
            report(&outcomes)
        );
    }
}
