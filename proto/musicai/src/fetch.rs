//! Fetching what Booth can use and does not ship: the genre model, and the
//! weights a speech recogniser reads.
//!
//! Neither comes in the download. The genre model is the Music Technology
//! Group's, under their licence, and a recogniser's weights are a hundred
//! megabytes to a gigabyte and a half, which no disk image should carry for a
//! feature somebody may never use. So they are fetched, on request, from where
//! their authors publish them, into the one cache directory everything else
//! already looks in — see [`models_dir`] — and checked against the digest they
//! are published with before anything treats them as the real thing.
//!
//! A download goes to `<file>.part` and is moved into place only once it
//! hashes right, so an interrupted one never looks like a model; and a `.part`
//! left behind is carried on from where it stopped rather than started again,
//! which on a gigabyte over a slow line is the difference between finishing and
//! not.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

/// One file that can be fetched.
#[derive(Debug, PartialEq, Eq)]
pub struct Download {
    /// What it is, in a few words, for saying what is being fetched.
    pub name: &'static str,
    /// Where it comes from.
    pub url: &'static str,
    /// What it is called in the cache.
    pub file: &'static str,
    /// How big it is, for saying how much before anybody waits on it.
    pub bytes: u64,
    /// Its SHA-256, as published, in lower-case hex.
    pub sha256: &'static str,
}

/// The genre model: Discogs-EffNet, from the Music Technology Group, as the
/// ONNX file Booth's own runtime reads. Size as essentia.upf.edu served it on
/// 4 December 2026; digest as published, and as the file served that day
/// hashed.
pub const GENRE_MODEL: Download = Download {
    name: "the genre model",
    url: "https://essentia.upf.edu/models/music-style-classification/discogs-effnet/discogs-effnet-bsdynamic-1.onnx",
    file: crate::analysis::style::MODEL_FILE,
    bytes: 18_027_718,
    sha256: crate::analysis::style::MODEL_SHA256,
};

/// Weights for whisper.cpp, best first, from the whisper.cpp project's own
/// repository on Hugging Face.
///
/// Sizes and digests as Hugging Face gave them on 4 December 2026: its
/// `x-linked-etag` is the file's SHA-256, which the `ggml-base.en.bin` the
/// session hook fetched that day hashed to.
///
/// Two, for the two reasons anybody fetches one. **large-v3-turbo** is the one
/// to cue from: on the published lyrics benchmarks the large Whisper models get
/// about one sung word in three wrong and the small ones far more. **base.en**
/// is the one to try the feature with, a tenth of the size.
pub const WHISPER_MODELS: [Download; 2] = [
    Download {
        name: "the recogniser's weights, large-v3-turbo",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin",
        file: "ggml-large-v3-turbo.bin",
        bytes: 1_624_555_275,
        sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69",
    },
    Download {
        name: "the recogniser's weights, base.en",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin",
        file: "ggml-base.en.bin",
        bytes: 147_964_211,
        sha256: "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002",
    },
];

/// Where fetched models go: `~/.cache/booth/models/`, honouring
/// `XDG_CACHE_HOME`.
///
/// The same place on every platform, and the place the genre model and the
/// recogniser's weights are looked for when no setting names them — see
/// [`crate::analysis::style::locate`] and
/// [`crate::transcribe::whisper::downloaded_model`] — so that what is fetched
/// here is found there without anybody typing a path.
pub fn models_dir() -> Option<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(cache.join("booth").join("models"))
}

/// Fetch a file into `into`, and say where it is.
///
/// Carries on a `.part` an earlier try left, checks the whole file against
/// [`Download::sha256`], and moves it into place only when it matches; a file
/// already in place that matches is not fetched again. `on_progress` is told
/// the bytes there are so far and the bytes there will be, after every read —
/// thousands of times for a large file, so a caller that reports it should
/// report a change in the percentage rather than every call. Once `stop`
/// says so, this stops at the next read and leaves the `.part` to be carried
/// on next time.
pub fn fetch(
    download: &Download,
    into: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
    stop: &dyn Fn() -> bool,
) -> Result<PathBuf> {
    std::fs::create_dir_all(into).with_context(|| format!("creating {}", into.display()))?;
    let done = into.join(download.file);
    if done.is_file() && hash_of(&done)? == download.sha256 {
        on_progress(download.bytes, download.bytes);
        return Ok(done);
    }
    let part = into.join(format!("{}.part", download.file));
    let mut have = part.metadata().map(|meta| meta.len()).unwrap_or(0);
    if have > download.bytes {
        // Longer than the file is: not a start of it, whatever it is.
        std::fs::remove_file(&part).ok();
        have = 0;
    }
    if have < download.bytes {
        have = carry_on(download, &part, have, on_progress, stop)?;
    }
    if have < download.bytes {
        // The server finished answering before the file did. What came down
        // is still the start of it, so it is kept to be carried on.
        bail!(
            "{} stopped coming down at {} of {}; it carries on from there next time",
            download.name,
            size(have),
            size(download.bytes)
        );
    }
    let hash = hash_of(&part)?;
    if hash != download.sha256 {
        std::fs::remove_file(&part).ok();
        bail!(
            "{} came down as {have} bytes that do not hash to what it is published with \
             ({hash} against {}), so it was thrown away; try again, and if it happens twice \
             the file at {} has changed",
            download.name,
            download.sha256,
            download.url
        );
    }
    std::fs::rename(&part, &done)
        .with_context(|| format!("moving {} into place", done.display()))?;
    Ok(done)
}

/// Ask for the rest of a file from byte `have` on, and append it to `part`.
/// Returns how many bytes `part` holds after.
fn carry_on(
    download: &Download,
    part: &Path,
    mut have: u64,
    on_progress: &mut dyn FnMut(u64, u64),
    stop: &dyn Fn() -> bool,
) -> Result<u64> {
    let mut request =
        agent().get(download.url).header("User-Agent", crate::tag::http::user_agent());
    if have > 0 {
        request = request.header("Range", format!("bytes={have}-"));
    }
    let mut response = request.call().map_err(|e| {
        anyhow::anyhow!("could not reach {} for {}: {e}", download.url, download.name)
    })?;
    let mut file = match response.status().as_u16() {
        // The rest of it, from where the part file stops.
        206 if have > 0 => OpenOptions::new()
            .append(true)
            .open(part)
            .with_context(|| format!("opening {}", part.display()))?,
        // All of it: a server that does not do ranges, or nothing to carry on.
        200 => {
            have = 0;
            File::create(part).with_context(|| format!("creating {}", part.display()))?
        }
        status => bail!("{} answered HTTP {status} for {}", download.url, download.name),
    };
    let mut reader = response.body_mut().as_reader();
    let mut chunk = vec![0u8; 1 << 16];
    loop {
        if stop() {
            bail!("stopped fetching {}; it carries on from {have} bytes next time", download.name);
        }
        let read = reader
            .read(&mut chunk)
            .with_context(|| format!("fetching {} from {}", download.name, download.url))?;
        if read == 0 {
            break;
        }
        file.write_all(&chunk[..read]).with_context(|| format!("writing {}", part.display()))?;
        have += read as u64;
        on_progress(have, download.bytes);
    }
    file.flush().with_context(|| format!("writing {}", part.display()))?;
    Ok(have)
}

/// An HTTP client for a download that can take an hour.
///
/// No overall timeout, which is what the metadata services' client has and
/// what would cut a large download off part way: only connecting and the
/// server starting to answer are timed.
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .proxy(ureq::Proxy::try_from_env())
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// A file's SHA-256, in lower-case hex.
pub fn hash_of(file: &Path) -> Result<String> {
    let mut reader =
        File::open(file).with_context(|| format!("opening {} to check it", file.display()))?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; 1 << 20];
    loop {
        let read =
            reader.read(&mut chunk).with_context(|| format!("reading {}", file.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A size in the units somebody deciding whether to wait thinks in.
pub fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1_000_000_000 => format!("{:.1} GB", b as f64 / 1e9),
        b => format!("{} MB", (b as f64 / 1e6).round() as u64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::Arc;

    /// A file served from this machine, honouring `Range`, counting what it is
    /// asked, and sending only `serve` bytes of each answer before hanging up
    /// when that is less than the whole.
    fn serving(body: &'static [u8], serve: usize, ranges: bool) -> (String, Arc<AtomicUsize>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model.bin", listener.local_addr().unwrap());
        let asked = Arc::new(AtomicUsize::new(0));
        let counter = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                    head.push(byte[0]);
                }
                counter.fetch_add(1, SeqCst);
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let from = head
                    .lines()
                    .find_map(|line| line.strip_prefix("range: bytes="))
                    .and_then(|range| range.trim().trim_end_matches('-').parse::<usize>().ok())
                    .filter(|_| ranges);
                let (status, rest) = match from {
                    Some(from) => ("206 Partial Content", &body[from..]),
                    None => ("200 OK", body),
                };
                // The whole of the rest promised, and only `serve` of it
                // sent: a connection dropped part way.
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    rest.len()
                );
                let _ = stream.write_all(&rest[..rest.len().min(serve)]);
            }
        });
        (url, asked)
    }

    fn download_of(url: String, body: &[u8]) -> Download {
        let mut hasher = Sha256::new();
        hasher.update(body);
        let sha256: String = hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        Download {
            name: "a model",
            url: Box::leak(url.into_boxed_str()),
            file: "model.bin",
            bytes: body.len() as u64,
            sha256: Box::leak(sha256.into_boxed_str()),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("booth-fetch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    const BODY: &[u8] = b"the weights of a model, which are only bytes to a download";

    #[test]
    fn a_file_comes_down_checked_and_is_moved_into_place() {
        let (url, _) = serving(BODY, usize::MAX, true);
        let (download, dir) = (download_of(url, BODY), scratch("whole"));
        let mut seen = Vec::new();
        let got = fetch(&download, &dir, &mut |have, of| seen.push((have, of)), &|| false).unwrap();
        assert_eq!(got, dir.join("model.bin"));
        assert_eq!(std::fs::read(&got).unwrap(), BODY);
        assert!(!dir.join("model.bin.part").exists());
        assert_eq!(seen.last(), Some(&(BODY.len() as u64, BODY.len() as u64)));
    }

    #[test]
    fn a_download_cut_off_part_way_carries_on_from_where_it_stopped() {
        // Twenty bytes and then the connection drops, each time.
        let (url, asked) = serving(BODY, 20, true);
        let (download, dir) = (download_of(url, BODY), scratch("resume"));
        let mut tries = 0;
        let got = loop {
            tries += 1;
            match fetch(&download, &dir, &mut |_, _| {}, &|| false) {
                Ok(got) => break got,
                Err(_) => assert!(tries < 10, "never finished"),
            }
        };
        assert_eq!(std::fs::read(&got).unwrap(), BODY);
        assert_eq!(asked.load(SeqCst), BODY.len().div_ceil(20), "each try asked for the rest");
    }

    #[test]
    fn a_server_that_ignores_the_range_is_taken_from_the_start_again() {
        let (url, _) = serving(BODY, usize::MAX, false);
        let (download, dir) = (download_of(url, BODY), scratch("norange"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("model.bin.part"), &BODY[..10]).unwrap();
        let got = fetch(&download, &dir, &mut |_, _| {}, &|| false).unwrap();
        assert_eq!(std::fs::read(&got).unwrap(), BODY, "not the first ten bytes twice");
    }

    #[test]
    fn a_file_that_does_not_hash_right_is_thrown_away_and_not_put_in_place() {
        let (url, _) = serving(BODY, usize::MAX, true);
        let download = Download { sha256: "00", ..download_of(url, BODY) };
        let dir = scratch("badhash");
        let said = fetch(&download, &dir, &mut |_, _| {}, &|| false).unwrap_err().to_string();
        assert!(said.contains("do not hash to what it is published with"), "{said}");
        assert!(!dir.join("model.bin").exists() && !dir.join("model.bin.part").exists());
    }

    #[test]
    fn a_file_already_in_place_is_not_fetched_again() {
        let (url, asked) = serving(BODY, usize::MAX, true);
        let (download, dir) = (download_of(url, BODY), scratch("there"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("model.bin"), BODY).unwrap();
        fetch(&download, &dir, &mut |_, _| {}, &|| false).unwrap();
        assert_eq!(asked.load(SeqCst), 0);
    }

    #[test]
    fn a_stopped_download_keeps_what_it_has_for_next_time() {
        let (url, _) = serving(BODY, usize::MAX, true);
        let (download, dir) = (download_of(url, BODY), scratch("stopped"));
        let said = fetch(&download, &dir, &mut |_, _| {}, &|| true).unwrap_err().to_string();
        assert!(said.starts_with("stopped fetching a model"), "{said}");
        assert!(!dir.join("model.bin").exists());
    }

    #[test]
    fn a_size_is_said_in_the_units_somebody_deciding_whether_to_wait_thinks_in() {
        assert_eq!(size(18_027_718), "18 MB");
        assert_eq!(size(147_964_211), "148 MB");
        assert_eq!(size(1_624_555_275), "1.6 GB");
    }
}
