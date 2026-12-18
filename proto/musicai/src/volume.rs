//! What a drive has room for, asked of the filesystem it is on.
//!
//! Shared by the window's preflight and the command line's export, so that the
//! two cannot come to disagree about whether a write fits.

use std::path::{Path, PathBuf};

/// Room for the analysis files written for each track, which are not part of
/// any audio file's size. Two megabytes is generous for anything under about
/// half an hour long, and it is what an image is sized with.
pub const ANALYSIS_ALLOWANCE: u64 = 2 * 1024 * 1024;

/// Free bytes on the filesystem holding `path`, if it can be found out.
///
/// There is no portable way to ask, so on the platforms that answer the answer
/// is used, and on the ones that do not the check says it does not know rather
/// than guessing. A preflight that invents a free-space number is worse than
/// one that admits it has none.
#[cfg(unix)]
pub fn free_space(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let existing = nearest_existing(path)?;
    let c_path = CString::new(existing.as_os_str().as_bytes()).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path is a valid NUL-terminated string that outlives the call,
    // and `statvfs` either fills the struct and returns zero or returns non-zero
    // and leaves it alone — which is why it is only read on success.
    let filled = unsafe { libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) };
    if filled != 0 {
        return None;
    }
    let stat = unsafe { stat.assume_init() };
    // The casts are redundant on 64-bit and not on 32-bit, where these fields
    // are `c_ulong`.
    #[allow(clippy::unnecessary_cast)]
    (stat.f_bavail as u64).checked_mul(stat.f_frsize as u64)
}

#[cfg(not(unix))]
pub fn free_space(_path: &Path) -> Option<u64> {
    None
}

/// The path itself if it exists, else the nearest parent that does — a drive
/// folder that has not been created yet still sits on a filesystem with a size.
pub fn nearest_existing(path: &Path) -> Option<PathBuf> {
    let mut at = path;
    loop {
        if at.exists() {
            return Some(at.to_path_buf());
        }
        at = at.parent()?;
    }
}

/// The mount points worth looking at for a drive.
///
/// Removable media only, as far as each platform makes that distinguishable:
/// every volume on macOS bar the boot disk, and the places a desktop Linux
/// mounts a stick. Walking `/` looking for `PIONEER` folders is not on the
/// table.
pub fn mounted() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut look = |at: &Path| {
        let Ok(entries) = std::fs::read_dir(at) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                roots.push(path);
            }
        }
    };

    if cfg!(target_os = "macos") {
        look(Path::new("/Volumes"));
    } else {
        for at in ["/media", "/run/media", "/mnt"] {
            let at = Path::new(at);
            look(at);
            // Those two hold a folder per user before the volumes themselves.
            let Ok(entries) = std::fs::read_dir(at) else { continue };
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    look(&entry.path());
                }
            }
        }
    }
    roots.sort();
    roots.dedup();
    roots
}

/// Where a drive keeps the database every player reads, from its root.
pub const LEGACY_DATABASE: &str = "PIONEER/rekordbox/export.pdb";

/// The mounted drives a player would read: the ones carrying a database.
///
/// The database rather than the `PIONEER` folder alone, because a drive that
/// has one is a drive somebody prepared, and one with only the folder has had
/// a player write its settings to it and nothing more. A volume that leads
/// back to `/` is never one, whatever it holds: macOS lists the boot disk
/// under `/Volumes` too.
pub fn player_drives() -> Vec<PathBuf> {
    player_drives_among(&mounted())
}

/// [`player_drives`], among the given roots.
pub fn player_drives_among(roots: &[PathBuf]) -> Vec<PathBuf> {
    roots
        .iter()
        .filter(|root| {
            root.canonicalize().map(|real| real.parent().is_some()).unwrap_or(false)
                && root.join(LEGACY_DATABASE).is_file()
        })
        .cloned()
        .collect()
}

/// A size, in the units a person reads.
pub fn bytes(count: u64) -> String {
    const UNITS: [(&str, u64); 4] =
        [("TB", 1 << 40), ("GB", 1 << 30), ("MB", 1 << 20), ("KB", 1 << 10)];
    for (unit, size) in UNITS {
        if count >= size {
            return format!("{:.1} {unit}", count as f64 / size as f64);
        }
    }
    format!("{count} B")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_space_is_reported_when_the_platform_will_say() {
        // On the platforms that answer, a real directory has a real size; on
        // the ones that do not, the check says so instead of guessing.
        let answer = free_space(Path::new("."));
        if cfg!(unix) {
            assert!(answer.is_some_and(|free| free > 0), "{answer:?}");
        }
    }

    #[test]
    fn a_folder_not_made_yet_is_asked_about_through_the_one_it_will_be_made_in() {
        let here = std::env::current_dir().unwrap();
        let later = here.join("not-made-yet").join("PIONEER");
        assert_eq!(nearest_existing(&later), Some(here));
    }

    #[test]
    fn only_a_volume_carrying_a_database_is_a_drive_to_add_to() {
        let scratch = std::env::temp_dir().join(format!("booth-volumes-{}", std::process::id()));
        let prepared = scratch.join("REKORDBOX");
        let settings_only = scratch.join("SETTINGS");
        let music = scratch.join("MUSIC");
        std::fs::create_dir_all(prepared.join("PIONEER/rekordbox")).unwrap();
        std::fs::write(prepared.join(LEGACY_DATABASE), b"").unwrap();
        std::fs::create_dir_all(settings_only.join("PIONEER")).unwrap();
        std::fs::create_dir_all(&music).unwrap();

        let found = player_drives_among(&[music, prepared.clone(), settings_only]);
        std::fs::remove_dir_all(&scratch).unwrap();
        assert_eq!(found, [prepared]);
    }

    #[test]
    fn sizes_read_the_way_a_person_says_them() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(2 * 1024 * 1024), "2.0 MB");
        assert_eq!(bytes(3 * 1024 * 1024 * 1024 + 512 * 1024 * 1024), "3.5 GB");
    }
}
