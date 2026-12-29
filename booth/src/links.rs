//! One file on the disk where there were several copies of it.
//!
//! A copy of a recording is a second lot of the same bytes. A hard link is a
//! second name for the first lot: every program that knew the copy by its path
//! still finds a file there, and the room it took is given back. So an extra
//! copy is not removed, only made to share.
//!
//! # What is lost, and how it is kept
//!
//! Two copies hold the same audio and not always the same tags, and once they
//! are one file they have one set. What was in the copy and not in its audio is
//! written down first ([`replace`]), so that [`restore`] can put back the file
//! that was there, byte for byte, out of that and the audio they share. It is
//! checked that it can before anything is changed.
//!
//! # What it needs
//!
//! Both on one disk, since a link cannot cross to another, and a disk that has
//! them: APFS, HFS+ and what Linux uses do, FAT and exFAT do not.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use booth_cli::hash::{audio_sha256, file_sha256, spans};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::library::{Field, Side};

/// An extra copy, and the one it is to become another name for.
#[derive(Clone, Debug)]
pub struct Extra {
    pub copy: (u32, PathBuf),
    pub kept: (u32, PathBuf),
    /// How each disagreement between the two records was settled.
    pub picks: Vec<(Field, Side)>,
}

/// Which file a path leads to, whatever it is called: the disk, and the file's
/// number on it. `None` where there is nothing, or the platform does not say.
pub fn identity(path: &Path) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).ok().map(|meta| (meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// How many names the file at `path` has.
pub fn names(path: &Path) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).map_or(0, |meta| meta.nlink())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        1
    }
}

/// Whether two paths are names for one file.
pub fn same_file(a: &Path, b: &Path) -> bool {
    identity(a).is_some_and(|one| identity(b) == Some(one))
}

/// What has to be known to put a copy back, beside the audio it shares.
///
/// Kept as one line of this, then the bytes that were around the audio.
#[derive(Debug, Serialize, Deserialize)]
struct Before {
    copy: PathBuf,
    file: String,
    audio: String,
    /// Seconds and nanoseconds since the epoch.
    modified: Option<(u64, u32)>,
    /// The file it became a name for, as [`identity`] has it.
    linked_to: (u64, u64),
    mode: Option<u32>,
    /// How many bytes were before the audio, between each part of it and the
    /// next, and after it.
    around: Vec<u64>,
}

/// Where the links made are written down, for the collection at `library`.
pub fn folder(library: &Path) -> PathBuf {
    library.with_file_name("links")
}

/// By the path, so that a link made and not yet written into the collection
/// when Booth was stopped can still be undone.
fn record(folder: &Path, copy: &Path) -> PathBuf {
    let name = Sha256::digest(copy.as_os_str().as_encoded_bytes());
    let name: String = name.iter().take(16).map(|byte| format!("{byte:02x}")).collect();
    folder.join(format!("{name}.before"))
}

/// Whether what was at `copy` can be put back there.
pub fn can_restore(folder: &Path, copy: &Path) -> bool {
    record(folder, copy).is_file()
}

/// The bytes of a file that are not its audio, piece by piece.
fn around(path: &Path, spans: &[(u64, u64)]) -> Result<Vec<Vec<u8>>> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut at = 0;
    let mut pieces = Vec::new();
    for (start, length) in spans.iter().copied().chain([(size, 0)]) {
        let gap = start.checked_sub(at).context("its layout makes no sense")?;
        file.seek(SeekFrom::Start(at))?;
        let mut piece = Vec::new();
        (&mut file).take(gap).read_to_end(&mut piece)?;
        if piece.len() as u64 != gap {
            bail!("it is shorter than it says it is");
        }
        pieces.push(piece);
        at = start + length;
    }
    Ok(pieces)
}

/// Write out the file those pieces were around, taking the audio from
/// `source`, and say what its hash is.
fn rebuild(source: &Path, pieces: &[Vec<u8>], to: &mut impl Write) -> Result<String> {
    let spans = spans(source)?;
    if spans.len() + 1 != pieces.len() {
        bail!("{} is not laid out as the copy was", source.display());
    }
    let mut file = File::open(source)?;
    let mut hasher = Sha256::new();
    let mut block = vec![0u8; 256 * 1024];
    for (n, piece) in pieces.iter().enumerate() {
        hasher.update(piece);
        to.write_all(piece)?;
        let Some((start, mut left)) = spans.get(n).copied() else { continue };
        file.seek(SeekFrom::Start(start))?;
        while left > 0 {
            let want = left.min(block.len() as u64) as usize;
            let read = file.read(&mut block[..want])?;
            if read == 0 {
                bail!("{} is shorter than it says it is", source.display());
            }
            hasher.update(&block[..read]);
            to.write_all(&block[..read])?;
            left -= read as u64;
        }
    }
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A name beside `path` for a file on its way there, gone again if it does not
/// arrive. In the same folder, because only a rename within one disk is all or
/// nothing.
struct Beside(PathBuf);

impl Beside {
    fn new(path: &Path) -> Result<Self> {
        let folder = path.parent().context("it is not in a folder")?;
        for n in 0..1_000 {
            let at = folder.join(format!(".booth-{}-{n}.part", std::process::id()));
            // Claimed by making it, since two may be being made at once.
            match File::options().write(true).create_new(true).open(&at) {
                Ok(_) => return Ok(Self(at)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).with_context(|| format!("writing {}", folder.display())),
            }
        }
        bail!("{} is full of unfinished files", folder.display())
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Make `copy` another name for `kept`, and say how much room that gave back.
///
/// Nothing is taken from the collection's word: both are read again here, and
/// have to have the same audio as they are now. There is a file at `copy` the
/// whole time, the old one until it is the new one.
pub fn replace(folder: &Path, copy: &Path, kept: &Path) -> Result<u64> {
    let (Some(was), Some(is)) = (identity(copy), identity(kept)) else {
        let gone = if copy.exists() { kept } else { copy };
        bail!("{} is not there", gone.display());
    };
    if was == is {
        return Ok(0);
    }
    if was.0 != is.0 {
        bail!("it is on another disk from the copy being kept");
    }
    if std::fs::symlink_metadata(copy)?.file_type().is_symlink() {
        bail!("it is an alias of a file somewhere else");
    }
    for path in [copy, kept] {
        if crate::missing::only_online(path) {
            bail!("{} has not been downloaded", path.display());
        }
    }
    let meta = std::fs::metadata(copy)?;
    let modified = meta.modified().ok();
    let audio = audio_sha256(copy)?;
    let parts = spans(copy)?;
    if parts.iter().all(|(_, length)| *length == 0) {
        bail!("there is no audio in it");
    }
    if audio != audio_sha256(kept)? {
        bail!("its audio is no longer the same as the copy being kept");
    }

    let pieces = around(copy, &parts)?;
    let file = file_sha256(copy)?;
    if rebuild(kept, &pieces, &mut std::io::sink())? != file {
        bail!("it could not be put back afterwards");
    }
    let before = Before {
        copy: copy.to_path_buf(),
        file,
        audio,
        modified: modified
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .map(|since| (since.as_secs(), since.subsec_nanos())),
        linked_to: is,
        mode: mode(&meta),
        around: pieces.iter().map(|piece| piece.len() as u64).collect(),
    };
    write_down(folder, &before, &pieces)?;

    let on_its_way = Beside::new(copy)?;
    std::fs::remove_file(&on_its_way.0)?;
    // A link to an alias would be another alias, so to what it leads to.
    std::fs::hard_link(kept.canonicalize()?, &on_its_way.0)
        .context("this disk would not make a hard link")?;
    // Written to while it was being read: what was written down is not it.
    let now = std::fs::metadata(copy)?;
    if identity(copy) != Some(was) || now.len() != meta.len() || now.modified().ok() != modified {
        bail!("it is being changed by something else");
    }
    let names = names(copy);
    std::fs::rename(&on_its_way.0, copy)?;
    // One with another name besides, such as in a backup, is still on the disk.
    Ok(if names > 1 { 0 } else { meta.len() })
}

fn mode(meta: &std::fs::Metadata) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(meta.permissions().mode())
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

fn write_down(folder: &Path, before: &Before, pieces: &[Vec<u8>]) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let at = record(folder, &before.copy);
    let on_its_way = Beside::new(&at)?;
    let mut file = File::create(&on_its_way.0)?;
    file.write_all(&serde_json::to_vec(before)?)?;
    file.write_all(b"\n")?;
    for piece in pieces {
        file.write_all(piece)?;
    }
    // On the disk before the only other place these bytes are is let go of.
    file.sync_all()?;
    std::fs::rename(&on_its_way.0, &at).with_context(|| format!("writing {}", at.display()))
}

fn read_back(at: &Path) -> Result<(Before, Vec<Vec<u8>>)> {
    let bytes = std::fs::read(at).context("what it was is not written down")?;
    let end = bytes.iter().position(|byte| *byte == b'\n').context("a record cut short")?;
    let before: Before = serde_json::from_slice(&bytes[..end])?;
    let mut rest = &bytes[end + 1..];
    let mut pieces = Vec::new();
    for length in &before.around {
        let length = usize::try_from(*length)?;
        if rest.len() < length {
            bail!("a record cut short");
        }
        let (piece, after) = rest.split_at(length);
        pieces.push(piece.to_vec());
        rest = after;
    }
    Ok((before, pieces))
}

/// Put the file back that was at `copy`, as a file of its own again.
///
/// Where some other program has written a file of its own there since, that is
/// a separate file already, and is left as it is if it still has the audio.
pub fn restore(folder: &Path, copy: &Path, kept: &Path) -> Result<()> {
    let at = record(folder, copy);
    let (before, pieces) = read_back(&at)?;
    // Asked of the file as well as of the other name, which may be one that
    // has just been given a file of its own again.
    let linked = same_file(copy, kept) || identity(copy) == Some(before.linked_to);
    if copy.exists() && !linked {
        if audio_sha256(copy)? != before.audio {
            bail!("there is a different file there now");
        }
        let _ = std::fs::remove_file(at);
        return Ok(());
    }
    let source = if kept.exists() { kept } else { copy };
    let on_its_way = Beside::new(copy)?;
    let mut file = File::create(&on_its_way.0)?;
    if rebuild(source, &pieces, &mut file)? != before.file {
        bail!("{} no longer has the audio they shared", source.display());
    }
    if let Some((secs, nanos)) = before.modified {
        let _ = file.set_modified(UNIX_EPOCH + Duration::new(secs, nanos));
    }
    #[cfg(unix)]
    if let Some(mode) = before.mode {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(mode));
    }
    file.sync_all()?;
    std::fs::rename(&on_its_way.0, copy)?;
    let _ = std::fs::remove_file(at);
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let at =
                std::env::temp_dir().join(format!("booth-links-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&at);
            std::fs::create_dir_all(&at).unwrap();
            Self(at)
        }

        /// A file laid out as a FLAC is, with these tags and this audio.
        fn flac(&self, name: &str, tags: &[u8], audio: &[u8]) -> PathBuf {
            let at = self.0.join(name);
            std::fs::write(&at, flac(tags, audio)).unwrap();
            at
        }

        fn records(&self) -> PathBuf {
            self.0.join("links")
        }

        /// What is in the folder that nobody asked for.
        fn left_over(&self) -> usize {
            let names = std::fs::read_dir(&self.0).unwrap();
            names
                .filter(|e| e.as_ref().unwrap().path().extension().unwrap_or_default() == "part")
                .count()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn flac(tags: &[u8], audio: &[u8]) -> Vec<u8> {
        let length = (tags.len() as u32).to_be_bytes();
        [b"fLaC\x81", &length[1..], tags, audio].concat()
    }

    #[test]
    fn an_extra_copy_becomes_a_link_and_comes_back_byte_for_byte() {
        let dir = Folder::new("round");
        let kept = dir.flac("kept.flac", b"short", b"the audio");
        let copy = dir.flac("copy.flac", b"other tags and a picture", b"the audio");
        let was = std::fs::read(&copy).unwrap();
        let then = UNIX_EPOCH + Duration::new(1_500_000_000, 0);
        File::options().write(true).open(&copy).unwrap().set_modified(then).unwrap();

        assert_eq!(replace(&dir.records(), &copy, &kept).unwrap(), was.len() as u64);
        assert!(same_file(&copy, &kept));
        assert_eq!(std::fs::read(&copy).unwrap(), flac(b"short", b"the audio"));
        assert!(can_restore(&dir.records(), &copy));

        // The one file is tagged since, which is no part of what the copy was.
        std::fs::write(&kept, flac(b"tagged again since, at length", b"the audio")).unwrap();
        assert!(same_file(&copy, &kept));
        restore(&dir.records(), &copy, &kept).unwrap();
        assert!(!same_file(&copy, &kept));
        assert_eq!(std::fs::read(&copy).unwrap(), was);
        assert_eq!(std::fs::metadata(&copy).unwrap().modified().unwrap(), then);
        assert_eq!(
            std::fs::read(&kept).unwrap(),
            flac(b"tagged again since, at length", b"the audio")
        );
        assert!(!can_restore(&dir.records(), &copy));
        assert_eq!(dir.left_over(), 0);
    }

    #[test]
    fn a_copy_whose_audio_is_not_the_same_now_is_left_as_it_is() {
        let dir = Folder::new("changed");
        let kept = dir.flac("kept.flac", b"tags", b"the audio");
        let copy = dir.flac("copy.flac", b"tags", b"other audio");
        assert!(replace(&dir.records(), &copy, &kept).is_err());
        assert_eq!(std::fs::read(&copy).unwrap(), flac(b"tags", b"other audio"));
        assert!(!can_restore(&dir.records(), &copy));
    }

    #[test]
    fn the_last_copy_is_never_linked_to_one_that_is_not_there() {
        // The old button trashed it: the copy being kept was only looked up in
        // the collection.
        let dir = Folder::new("last");
        let copy = dir.flac("copy.flac", b"tags", b"the audio");
        assert!(replace(&dir.records(), &copy, &dir.0.join("kept.flac")).is_err());
        assert_eq!(std::fs::read(&copy).unwrap(), flac(b"tags", b"the audio"));
    }

    #[test]
    fn a_file_with_another_name_besides_gives_no_room_back() {
        let dir = Folder::new("names");
        let kept = dir.flac("kept.flac", b"tags", b"the audio");
        let copy = dir.flac("copy.flac", b"tags", b"the audio");
        std::fs::hard_link(&copy, dir.0.join("backup.flac")).unwrap();
        assert_eq!(replace(&dir.records(), &copy, &kept).unwrap(), 0);
        assert!(same_file(&copy, &kept));
        // And one already linked is nothing to do, with nothing to write down.
        assert_eq!(replace(&dir.records(), &copy, &kept).unwrap(), 0);
    }

    #[test]
    fn a_copy_comes_back_after_the_other_name_was_given_a_file_of_its_own() {
        // As when two copies of one file are put back side by side, or a
        // program saves by writing a new file over the old name.
        let dir = Folder::new("split");
        let kept = dir.flac("kept.flac", b"tags", b"the audio");
        let copy = dir.flac("copy.flac", b"its own", b"the audio");
        replace(&dir.records(), &copy, &kept).unwrap();
        std::fs::remove_file(&kept).unwrap();
        dir.flac("kept.flac", b"new", b"the audio");
        restore(&dir.records(), &copy, &kept).unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), flac(b"its own", b"the audio"));
    }

    #[test]
    fn a_file_somebody_has_put_there_since_is_not_written_over() {
        let dir = Folder::new("theirs");
        let kept = dir.flac("kept.flac", b"tags", b"the audio");
        let copy = dir.flac("copy.flac", b"its own", b"the audio");
        replace(&dir.records(), &copy, &kept).unwrap();
        std::fs::remove_file(&copy).unwrap();
        dir.flac("copy.flac", b"tags", b"something else");
        assert!(restore(&dir.records(), &copy, &kept).is_err());
        assert_eq!(std::fs::read(&copy).unwrap(), flac(b"tags", b"something else"));
        assert!(can_restore(&dir.records(), &copy), "what it was is still written down");
    }

    #[test]
    fn real_files_of_every_format_come_back_after_both_were_tagged() {
        use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
        use booth_cli::tag::{write_tags, Metadata, OnExisting};
        let dir = Folder::new("formats");
        let tone: Vec<f32> = (0..44_100).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let audio = booth_cli::audio::Audio::new(44_100, vec![tone.clone(), tone]).unwrap();
        let named = |title: &str| Metadata { title: Some(title.into()), ..Metadata::default() };
        for name in ["flac", "mp3", "wav", "aiff"] {
            let kept = dir.0.join(format!("kept.{name}"));
            let copy = dir.0.join(format!("copy.{name}"));
            let codec = Codec::from_path(&kept);
            let Some(codec) = codec else { continue };
            write_file(&kept, &audio, codec, &EncodeOptions::default()).unwrap();
            std::fs::copy(&kept, &copy).unwrap();
            // Only the formats this program writes tags into can differ.
            let tagged = write_tags(&copy, &named("The copy's"), OnExisting::Overwrite, None);
            let was = std::fs::read(&copy).unwrap();
            replace(&dir.records(), &copy, &kept).unwrap();
            if tagged.is_ok() {
                let long = "Tagged since, at enough length to move the audio ".repeat(400);
                write_tags(&kept, &named(&long), OnExisting::Overwrite, None).unwrap();
            }
            restore(&dir.records(), &copy, &kept).unwrap();
            assert!(std::fs::read(&copy).unwrap() == was, "{name} came back different");
        }
    }
}
