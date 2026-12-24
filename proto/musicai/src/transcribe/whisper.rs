//! Optional backend that drives a Whisper program.
//!
//! Nothing here installs or downloads anything: Booth.app carries whisper.cpp's
//! program, and [`crate::fetch`] fetches its weights on request — see
//! [`found_program`] and [`downloaded_model`] for where each is looked for.
//! Two programs are recognised, because both are common and they are invoked
//! quite differently:
//!
//! * `whisper-cli` from whisper.cpp — a C++ binary and a model file on disk.
//!   It needs no Python and no network, which makes it the one to reach for.
//! * `whisper` from OpenAI — the Python reference implementation. It downloads
//!   its weights the first time it is run, so it is only offline afterwards.
//!
//! Either way the audio is handed over as 16 kHz mono, which is what the models
//! are trained on and the only thing whisper.cpp will read. What is on disk is
//! 44.1 kHz stereo, so it is converted on the way — see
//! [`crate::audio::resample`], which is written for feeding a model and for
//! nothing else.
//!
//! What is handed over is, by preference, the record itself cut to where its
//! vocal stem is singing — [`transcribe_mix`], and [`super::cut`] for why —
//! and the stem on its own where there is no record to read.
//!
//! What comes back is timed lines. What to do with them is [`super`]'s problem.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{anyhow, bail, Context, Result};

use crate::audio::resample::resample;
use crate::audio::Audio;

use super::{Line, Transcript, Word};

/// What the models are trained on, and all whisper.cpp will accept.
pub const SPEECH_RATE: u32 = 16_000;

/// Which program is being driven, which decides how it is called and what its
/// output looks like.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Flavour {
    /// whisper.cpp's `whisper-cli`.
    Cpp,
    /// OpenAI's `whisper`.
    Python,
}

impl Flavour {
    /// Which of the two a program name is, guessed from the name itself.
    ///
    /// OpenAI's is called exactly `whisper`; everything else in the family —
    /// `whisper-cli`, `whisper-cpp`, `main` from an older build — is
    /// whisper.cpp. Guessing wrong costs a run with the wrong flags and a clear
    /// error, and [`Config::flavour`] is there for when the guess is wrong.
    pub fn of(program: &Path) -> Self {
        match program.file_stem().map(|stem| stem.to_string_lossy().to_lowercase()) {
            Some(stem) if stem == "whisper" => Flavour::Python,
            _ => Flavour::Cpp,
        }
    }
}

/// What whisper.cpp's program is called.
const PROGRAM: &str = if cfg!(windows) { "whisper-cli.exe" } else { "whisper-cli" };

/// A whisper.cpp that came with Booth, or that Booth's cache holds a build of:
/// `whisper-cli` beside this program — which inside Booth.app is where it is
/// put, see `scripts/package-macos.sh` — and then where the repository's
/// session hook builds it, `~/.cache/booth/whisper.cpp/build/bin/`.
///
/// `None` where neither is there, and then it is `whisper-cli` on `PATH` or
/// nothing: a Homebrew install, or whatever somebody named in a setting.
pub fn found_program() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(PROGRAM)));
    let built = crate::fetch::models_dir()
        .and_then(|models| Some(models.parent()?.join("whisper.cpp/build/bin").join(PROGRAM)));
    [beside, built].into_iter().flatten().find(|path| path.is_file())
}

/// The best recogniser weights fetched into the models cache — see
/// [`crate::fetch::WHISPER_MODELS`], best first — or `None` where none has
/// been.
pub fn downloaded_model() -> Option<PathBuf> {
    best_in(&crate::fetch::models_dir()?)
}

/// The rule behind [`downloaded_model`], for any folder: the first of the
/// models `fetch` knows that is in it, best first, and failing those, any
/// other ggml model somebody put there, by name.
fn best_in(dir: &Path) -> Option<PathBuf> {
    let known = crate::fetch::WHISPER_MODELS.iter().map(|model| dir.join(model.file));
    if let Some(found) = known.into_iter().find(|path| path.is_file()) {
        return Some(found);
    }
    let mut others: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
            name.is_some_and(|name| name.starts_with("ggml-") && name.ends_with(".bin"))
        })
        .collect();
    others.sort();
    others.into_iter().next()
}

/// Where to find Whisper and which weights to ask it for.
#[derive(Clone, Debug)]
pub struct Config {
    /// Command to run. Defaults to `whisper-cli` on `PATH`.
    pub program: OsString,
    /// The model. A path to a `.bin` for whisper.cpp, which has no default and
    /// cannot run without one; a name like `small` or `turbo` for the Python
    /// program, which will pick its own.
    pub model: Option<PathBuf>,
    /// The language to transcribe as, e.g. `en`. Left unset, Whisper decides
    /// for itself — which on a sung vocal with no words yet is a coin toss, so
    /// setting it is worth doing where the library is one language.
    pub language: Option<String>,
    /// Override the guess made from the program's name.
    pub flavour: Option<Flavour>,
    /// Directory the converted audio and the transcript are written into.
    /// Callers pass a temporary directory.
    pub work_dir: PathBuf,
}

impl Config {
    pub fn new(work_dir: PathBuf) -> Self {
        Self {
            program: OsString::from("whisper-cli"),
            model: None,
            language: None,
            flavour: None,
            work_dir,
        }
    }

    fn kind(&self) -> Flavour {
        self.flavour.unwrap_or_else(|| Flavour::of(Path::new(&self.program)))
    }
}

/// Transcribe a vocal stem.
///
/// `on_progress` is called with a percentage, 0 to 99, as the work goes on.
/// Transcription is a minute or two a track on a laptop, which is long enough
/// that a caller with nothing to show has nothing to show for a long time.
pub fn transcribe(stem: &Path, config: &Config, on_progress: &dyn Fn(u8)) -> Result<Transcript> {
    let audio = crate::audio::decode::decode_file(stem)
        .with_context(|| format!("reading {}", stem.display()))?;
    transcribe_audio(&audio, config, on_progress)
}

/// The same, for audio already in memory.
pub fn transcribe_audio(
    audio: &Audio,
    config: &Config,
    on_progress: &dyn Fn(u8),
) -> Result<Transcript> {
    set_up(config)?;
    // Before anything expensive: a stem with no voice on it is an
    // instrumental, and a recogniser handed one does not hand back an empty
    // transcript — it hallucinates. See [`super::align::has_singing`].
    if !super::align::has_singing(audio) {
        return Ok(Transcript::default());
    }
    // Put the lines where the singing is before anybody sees them. Whisper's
    // own timing is wrong on a stem in a way that is measurable and fixable,
    // and the fixing needs the audio — which nothing downstream has, because
    // what is kept in a collection is the words. See [`super::align`].
    Ok(uncut(super::align::aligned(recognise(audio, config, on_progress)?, audio)))
}

/// What the recogniser made of a record, and what it was handed to make it.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub transcript: Transcript,
    pub handed: Handed,
}

/// What the recogniser was handed, which is not always the record.
#[derive(Clone, Debug, PartialEq)]
pub enum Handed {
    /// Nothing: the stem has no singing on it, so there was nothing to read.
    Nothing,
    /// The record, cut to these stretches of it — in ms, on its clock — which
    /// came to this share of its length.
    Stretches { stretches: Vec<(u32, u32)>, share: f32 },
    /// The stem, whole. It has singing on it that the detector could place
    /// nowhere — clicks loud enough to count and too short to be a phrase — so
    /// it was read the old way rather than not at all.
    WholeStem,
}

/// Read the words off a record where its vocal stem says they are sung.
///
/// The stem finds the singing and the record is what is read — see
/// [`super::cut`] for the measurement behind that. The two are the same record
/// on the same clock, the stem being the mix with the band taken out, so the
/// stretches found on one are cut from the other. A stem with nothing sung on
/// it is an instrumental and costs nothing, as in [`transcribe_audio`].
pub fn transcribe_mix(
    mix: &Audio,
    stem: &Audio,
    config: &Config,
    on_progress: &dyn Fn(u8),
) -> Result<Heard> {
    set_up(config)?;
    if !super::align::has_singing(stem) {
        return Ok(Heard { transcript: Transcript::default(), handed: Handed::Nothing });
    }
    let spans = super::align::voiced_spans(stem);
    let Some(cut) = super::cut::Cut::of(mix, &spans) else {
        let transcript = uncut(super::align::aligned(recognise(stem, config, on_progress)?, stem));
        return Ok(Heard { transcript, handed: Handed::WholeStem });
    };
    let mut transcript = cut.put_back(recognise(&cut.audio, config, on_progress)?);
    // Placed the way a stem's lines are, against the same measurement of the
    // stem: the margin either side of a stretch is there so a line keeps its
    // first consonant, not so a cue lands in it.
    super::align::to_the_voice(&mut transcript, &spans);
    let handed = Handed::Stretches { stretches: cut.stretches(), share: cut.share() };
    Ok(Heard { transcript, handed })
}

/// A transcript of audio handed over whole, without its word times.
///
/// Measured on whisper.cpp's own sample behind six seconds of silence: the
/// segment came back starting at zero, as the README describes, and so did
/// the words in it — the first at 0.00 where it is sung at 6.33, one at 6.34
/// where it is sung at 9.29 — righting themselves only towards the end of the
/// segment. Lines are put back on the voice by [`super::align`]; a word's
/// error is not a shift that could be undone, so the words are dropped, and
/// timing written lines by this transcript falls back on its segments. Cut to
/// its sung stretches the recogniser never sees a silence that long, and the
/// words are kept: see `word_times` in the tests.
fn uncut(mut transcript: Transcript) -> Transcript {
    transcript.words.clear();
    transcript
}

/// Say so if the recogniser is not set up, before any audio is looked at.
///
/// A recogniser that is not set up is not set up whatever it was handed, and a
/// misconfiguration that only showed itself on tracks that *do* have singing
/// would be one somebody finds out about in a booth.
fn set_up(config: &Config) -> Result<()> {
    if config.kind() == Flavour::Cpp && config.model.is_none() {
        bail!(
            "whisper.cpp needs a model file and none is set or downloaded. Download one \
             under Words in Settings, or with `booth-cli fetch turbo`, or use OpenAI's \
             `whisper` instead."
        );
    }
    Ok(())
}

/// Run the recogniser over some audio and read back what it heard, timed
/// against that audio and not yet placed.
fn recognise(audio: &Audio, config: &Config, on_progress: &dyn Fn(u8)) -> Result<Transcript> {
    let flavour = config.kind();
    std::fs::create_dir_all(&config.work_dir)
        .with_context(|| format!("creating {}", config.work_dir.display()))?;

    let speech = config.work_dir.join("words.wav");
    write_speech(audio, &speech)?;

    let mut command = Command::new(&config.program);
    match flavour {
        Flavour::Cpp => {
            // Checked above, before the audio was looked at.
            let model = config.model.as_ref().expect("a cpp config without a model got this far");
            command
                .arg("-m")
                .arg(model)
                .arg("-f")
                .arg(&speech)
                // JSON out, written next to the audio under a name we chose,
                // rather than parsed off the console: the console format is for
                // people and changes between releases.
                // The full JSON rather than the short one: it is the same
                // transcript with a probability against every token, which is
                // the only thing either recogniser offers that says how much
                // of what it wrote it actually heard.
                .arg("-ojf")
                .arg("-of")
                .arg(config.work_dir.join("words"))
                .arg("--print-progress");
            if let Some(language) = &config.language {
                command.arg("-l").arg(language);
            }
        }
        Flavour::Python => {
            command
                .arg(&speech)
                .arg("--output_format")
                .arg("json")
                // A time for every word, which whisper.cpp's full JSON has
                // without asking: see `Transcript::words`.
                .arg("--word_timestamps")
                .arg("True")
                .arg("--output_dir")
                .arg(&config.work_dir);
            if let Some(model) = &config.model {
                command.arg("--model").arg(model);
            }
            if let Some(language) = &config.language {
                command.arg("--language").arg(language);
            }
        }
    }

    // Piped for the same reasons demucs' output is: a window should not have a
    // recogniser writing over its terminal, and a stream nothing reads is how a
    // child process deadlocks. Both programs put their progress on stderr.
    command.stdout(Stdio::null()).stderr(Stdio::piped());

    let mut child = command.spawn().map_err(|e| missing(&config.program, flavour, e))?;
    let stderr = match child.stderr.take() {
        Some(stream) => watch(stream, on_progress),
        None => String::new(),
    };
    let status = child.wait().map_err(|e| anyhow!("waiting for {:?}: {e}", config.program))?;

    if !status.success() {
        let last = stderr.trim().lines().last().unwrap_or("no output");
        match diagnose(&stderr) {
            Some(hint) => bail!("whisper exited with {status}: {last}\n\n{hint}"),
            None => bail!("whisper exited with {status}: {last}"),
        }
    }

    let written = config.work_dir.join("words.json");
    let json = std::fs::read_to_string(&written).with_context(|| {
        format!("whisper finished but wrote no transcript at {}", written.display())
    })?;
    read(&json, flavour)
}

/// Turn whichever program's JSON into timed lines.
fn read(json: &str, flavour: Flavour) -> Result<Transcript> {
    let value: serde_json::Value =
        serde_json::from_str(json).context("whisper's transcript is not JSON")?;
    let segments = match flavour {
        Flavour::Cpp => value.get("transcription"),
        Flavour::Python => value.get("segments"),
    };
    let segments = segments.and_then(|s| s.as_array()).ok_or_else(|| {
        anyhow!("whisper's transcript has no segments in it — was it run with a different flavour?")
    })?;

    let mut lines = Vec::with_capacity(segments.len());
    let mut words = Vec::new();
    for segment in segments {
        let text = segment.get("text").and_then(|t| t.as_str()).unwrap_or("").trim().to_string();
        if !is_speech(&text) {
            continue;
        }
        words.extend(words_of(segment, flavour));
        let (start_ms, end_ms) = match flavour {
            // whisper.cpp gives milliseconds outright.
            Flavour::Cpp => {
                let offsets = segment.get("offsets");
                let at = |name: &str| {
                    offsets.and_then(|o| o.get(name)).and_then(|v| v.as_u64()).unwrap_or(0) as u32
                };
                (at("from"), at("to"))
            }
            // The Python one gives seconds as floats.
            Flavour::Python => {
                let at = |name: &str| {
                    let seconds =
                        segment.get(name).and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0);
                    (seconds * 1000.0).round() as u32
                };
                (at("start"), at("end"))
            }
        };
        lines.push(Line { start_ms, end_ms: end_ms.max(start_ms), text });
    }
    Ok(Transcript {
        lines,
        confidence: how_sure(segments, flavour),
        language: value
            .get("result")
            .or(Some(&value))
            .and_then(|r| r.get("language"))
            .and_then(|l| l.as_str())
            .map(str::to_string),
        // A recogniser hears the words and not what the record is called.
        title: String::new(),
        written: false,
        words,
    })
}

/// A segment's words, each with its own time.
///
/// whisper.cpp times tokens, and a token is a word or a piece of one: " fell"
/// and "ow", or "," after " Americans". A token with a space in front starts
/// a word and the ones without carry it on, and its markers — `[_BEG_]`,
/// `[_TT_550]` — are not words at all. OpenAI's gives words outright when
/// asked, in seconds.
fn words_of(segment: &serde_json::Value, flavour: Flavour) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    match flavour {
        Flavour::Cpp => {
            let tokens = segment.get("tokens").and_then(|t| t.as_array());
            for token in tokens.into_iter().flatten() {
                let text = token.get("text").and_then(|t| t.as_str()).unwrap_or("");
                if text.starts_with("[_") {
                    continue;
                }
                let offsets = token.get("offsets");
                let at = |name: &str| {
                    offsets.and_then(|o| o.get(name)).and_then(|v| v.as_u64()).unwrap_or(0) as u32
                };
                match (text.starts_with(' '), words.last_mut()) {
                    (false, Some(word)) => {
                        word.text.push_str(text);
                        // A comma's time is the pause after the word, which
                        // is not more of the word.
                        if text.chars().any(char::is_alphanumeric) {
                            word.end_ms = at("to").max(word.end_ms);
                        }
                    }
                    _ => words.push(Word {
                        start_ms: at("from"),
                        end_ms: at("to").max(at("from")),
                        text: text.trim().to_string(),
                    }),
                }
            }
        }
        Flavour::Python => {
            let said = segment.get("words").and_then(|w| w.as_array());
            for word in said.into_iter().flatten() {
                let at = |name: &str| {
                    let seconds = word.get(name).and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0);
                    (seconds * 1000.0).round() as u32
                };
                let text = word.get("word").and_then(|w| w.as_str()).unwrap_or("").trim();
                words.push(Word {
                    start_ms: at("start"),
                    end_ms: at("end").max(at("start")),
                    text: text.to_string(),
                });
            }
        }
    }
    // Punctuation on its own is not a word, and a pause the recogniser wrote
    // as one is not a place anything was sung.
    words.retain(|word| word.text.chars().any(char::is_alphanumeric));
    words
}

/// How sure the recogniser was, from 0 to 1, out of whatever it said about
/// itself.
///
/// The two of them report it differently. whisper.cpp gives a probability per
/// token, which is the finer measurement and the reason this asks for the full
/// JSON: the word it invents is the one with the low number against it, where
/// the segment as a whole still averages well. OpenAI's gives one average log
/// probability per segment, which comes back through `exp` as the same kind of
/// number.
///
/// `None` when neither said anything, which is what an older whisper.cpp
/// writing the short JSON does — the transcript is still worth having, it just
/// comes with nothing to say about itself.
fn how_sure(segments: &[serde_json::Value], flavour: Flavour) -> Option<f32> {
    let mut total = 0.0f64;
    let mut count = 0usize;
    match flavour {
        Flavour::Cpp => {
            for segment in segments {
                let tokens = segment.get("tokens").and_then(|t| t.as_array())?;
                for token in tokens {
                    // The markers whisper puts in its own stream — [_BEG_] and
                    // the timestamps — are not words it heard, and they score
                    // high enough to flatter a transcript that is all of them.
                    let text = token.get("text").and_then(|t| t.as_str()).unwrap_or("");
                    if text.starts_with("[_") {
                        continue;
                    }
                    if let Some(p) = token.get("p").and_then(|p| p.as_f64()) {
                        total += p;
                        count += 1;
                    }
                }
            }
        }
        Flavour::Python => {
            for segment in segments {
                if let Some(logprob) = segment.get("avg_logprob").and_then(|v| v.as_f64()) {
                    total += logprob.exp();
                    count += 1;
                }
            }
        }
    }
    (count > 0).then_some((total / count as f64) as f32)
}

/// Whether a line is somebody singing rather than the recogniser describing
/// what it heard.
///
/// Whisper annotates what is not speech — `[Music]`, `(upbeat music)`,
/// `♪♪♪` — and on a vocal stem, which is mostly silence between phrases, it
/// does it often. Those are not lyrics, and left in they would group together
/// into the most repeated "line" in half the library.
fn is_speech(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let bracketed = (trimmed.starts_with('[') && trimmed.ends_with(']'))
        || (trimmed.starts_with('(') && trimmed.ends_with(')'))
        || (trimmed.starts_with('*') && trimmed.ends_with('*'));
    if bracketed {
        return false;
    }
    // A line of music notes, which is how a sung passage with no words comes
    // back, and which contains no letters at all.
    trimmed.chars().any(char::is_alphanumeric)
}

/// Read the program's output as it arrives, reporting how far along it is, and
/// keep the whole of it for the error path.
///
/// whisper.cpp writes `whisper_print_progress_callback: progress =  45%` on its
/// own line; the Python one draws a tqdm bar with carriage returns. Reading
/// bytes rather than lines copes with both.
fn watch(mut stream: impl Read, on_progress: &dyn Fn(u8)) -> String {
    let mut whole = String::new();
    let mut line = String::new();
    let mut buffer = [0u8; 4096];
    let mut reported = 0u8;

    loop {
        let read = match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let chunk = String::from_utf8_lossy(&buffer[..read]);
        whole.push_str(&chunk);
        for c in chunk.chars() {
            if c != '\r' && c != '\n' {
                line.push(c);
                continue;
            }
            if let Some(percent) = percentage(&line) {
                // Never backwards, and never quite finished: the work is done
                // when the process exits, not when the last figure is printed.
                let percent = (percent.round() as u8).clamp(reported, 99);
                if percent > reported {
                    reported = percent;
                    on_progress(percent);
                }
            }
            line.clear();
        }
    }
    whole
}

/// The percentage a line carries, if it carries one: the run of digits
/// immediately before the first `%`.
fn percentage(line: &str) -> Option<f32> {
    let at = line.find('%')?;
    let start = line[..at].rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| i + 1);
    let percent: f32 = line[start..at].parse().ok()?;
    (percent <= 100.0).then_some(percent)
}

/// What to say when the program is not there at all.
fn missing(program: &OsString, flavour: Flavour, e: std::io::Error) -> anyhow::Error {
    if e.kind() != std::io::ErrorKind::NotFound {
        return anyhow!("could not run {program:?}: {e}");
    }
    let install = match flavour {
        Flavour::Cpp => {
            "Install whisper.cpp — `brew install whisper-cpp`, or build it from source — \
             and download a model file for it."
        }
        Flavour::Python => "Install it with `pipx install openai-whisper`.",
    };
    anyhow!(
        "could not run {program:?}: it is not installed or not on PATH. {install} \
         Cue points from the words are the only thing that needs it; everything else \
         works without it."
    )
}

/// Recognise failures whose cause is not obvious from what is printed.
fn diagnose(stderr: &str) -> Option<String> {
    if stderr.contains("failed to initialize whisper context")
        || stderr.contains("failed to load model")
    {
        return Some(
            "whisper.cpp could not load the model file. Check the path, and check it is a \
             ggml model — the `.pt` files the Python program uses are a different format \
             and it cannot read them."
                .to_string(),
        );
    }
    if stderr.contains("ffmpeg") && stderr.contains("not found") {
        return Some(
            "OpenAI's whisper shells out to ffmpeg to read audio and cannot find it. \
             Install ffmpeg, or use whisper.cpp instead, which reads wav itself."
                .to_string(),
        );
    }
    None
}

/// Write audio out as the 16 kHz mono 16-bit wav the models want.
fn write_speech(audio: &Audio, to: &Path) -> Result<()> {
    let mono = audio.to_mono();
    let speech = resample(&mono, audio.sample_rate, SPEECH_RATE);

    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SPEECH_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer =
        hound::WavWriter::create(to, spec).with_context(|| format!("creating {}", to.display()))?;
    for sample in speech {
        let clamped = (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
        writer.write_sample(clamped)?;
    }
    writer.finalize().with_context(|| format!("finishing {}", to.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_the_models_downloaded_the_better_is_used_and_any_other_failing_those() {
        let dir = std::env::temp_dir().join(format!("booth-best-model-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(best_in(&dir), None);
        std::fs::write(dir.join("ggml-small.en.bin"), b"").unwrap();
        assert_eq!(best_in(&dir), Some(dir.join("ggml-small.en.bin")), "one put there by hand");
        std::fs::write(dir.join("ggml-base.en.bin"), b"").unwrap();
        assert_eq!(best_in(&dir), Some(dir.join("ggml-base.en.bin")), "one fetched");
        std::fs::write(dir.join("ggml-large-v3-turbo.bin"), b"").unwrap();
        assert_eq!(best_in(&dir), Some(dir.join("ggml-large-v3-turbo.bin")), "the better one");
        std::fs::write(dir.join("ggml-large-v3-turbo.bin.part"), b"").unwrap();
        std::fs::remove_file(dir.join("ggml-large-v3-turbo.bin")).unwrap();
        assert_eq!(best_in(&dir), Some(dir.join("ggml-base.en.bin")), "not one half fetched");
        std::fs::remove_dir_all(&dir).ok();
    }

    const CPP_JSON: &str = r#"{
        "systeminfo": "AVX = 1",
        "model": { "type": "base" },
        "transcription": [
            { "timestamps": { "from": "00:00:10,000", "to": "00:00:12,500" },
              "offsets": { "from": 10000, "to": 12500 },
              "text": " Hold me closer now" },
            { "timestamps": { "from": "00:00:14,000", "to": "00:00:15,000" },
              "offsets": { "from": 14000, "to": 15000 },
              "text": " [Music]" },
            { "timestamps": { "from": "00:00:40,000", "to": "00:00:42,500" },
              "offsets": { "from": 40000, "to": 42500 },
              "text": " Hold me closer now" }
        ]
    }"#;

    const PYTHON_JSON: &str = r#"{
        "text": " Hold me closer now",
        "segments": [
            { "id": 0, "seek": 0, "start": 10.0, "end": 12.5, "text": " Hold me closer now" },
            { "id": 1, "seek": 0, "start": 14.0, "end": 15.0, "text": " (upbeat music)" },
            { "id": 2, "seek": 0, "start": 40.0, "end": 42.5, "text": " Hold me closer now" }
        ],
        "language": "en"
    }"#;

    #[test]
    fn reads_whisper_cpp_json() {
        let transcript = read(CPP_JSON, Flavour::Cpp).unwrap();
        assert_eq!(transcript.lines.len(), 2, "the music annotation is not a lyric");
        assert_eq!(transcript.lines[0].start_ms, 10_000);
        assert_eq!(transcript.lines[0].end_ms, 12_500);
        assert_eq!(transcript.lines[0].text, "Hold me closer now");
        assert_eq!(transcript.lines[1].start_ms, 40_000);
    }

    #[test]
    fn whisper_cpp_tokens_come_back_as_words_each_at_its_own_time() {
        // Shaped like whisper.cpp's full JSON, which is what Booth asks for:
        // a word in two tokens, a comma on the end of one, and its markers.
        let json = r#"{"transcription": [{
            "offsets": {"from": 0, "to": 11000},
            "text": " And so my fellow Americans, ask",
            "tokens": [
                {"text": "[_BEG_]", "offsets": {"from": 0, "to": 0}},
                {"text": " And", "offsets": {"from": 320, "to": 370}},
                {"text": " so", "offsets": {"from": 370, "to": 530}},
                {"text": " fell", "offsets": {"from": 850, "to": 1200}},
                {"text": "ow", "offsets": {"from": 1200, "to": 1590}},
                {"text": " Americans", "offsets": {"from": 1590, "to": 2100}},
                {"text": ",", "offsets": {"from": 2850, "to": 3300}},
                {"text": " ask", "offsets": {"from": 3300, "to": 4140}},
                {"text": "[_TT_550]", "offsets": {"from": 11000, "to": 11000}}
            ]}]}"#;
        let words: Vec<(u32, u32, String)> = read(json, Flavour::Cpp)
            .unwrap()
            .words
            .into_iter()
            .map(|word| (word.start_ms, word.end_ms, word.text))
            .collect();
        assert_eq!(
            words,
            [
                (320, 370, "And".to_string()),
                (370, 530, "so".to_string()),
                (850, 1_590, "fellow".to_string()),
                // The comma's time is the pause after, not more of the word.
                (1_590, 2_100, "Americans,".to_string()),
                (3_300, 4_140, "ask".to_string()),
            ]
        );
    }

    #[test]
    fn openai_whisper_words_come_back_in_milliseconds() {
        let json = r#"{"segments": [{"start": 0.0, "end": 2.0, "text": " And so",
            "words": [{"word": " And", "start": 0.32, "end": 0.37},
                      {"word": " so", "start": 0.37, "end": 0.53}]}]}"#;
        let words: Vec<(u32, String)> = read(json, Flavour::Python)
            .unwrap()
            .words
            .into_iter()
            .map(|word| (word.start_ms, word.text))
            .collect();
        assert_eq!(words, [(320, "And".to_string()), (370, "so".to_string())]);
    }

    #[test]
    fn words_in_what_is_not_speech_are_not_words() {
        let json = r#"{"transcription": [{"offsets": {"from": 0, "to": 3000},
            "text": " [Music]",
            "tokens": [{"text": " [Music]", "offsets": {"from": 0, "to": 3000}}]}]}"#;
        assert!(read(json, Flavour::Cpp).unwrap().words.is_empty());
    }

    #[test]
    fn reads_openai_whisper_json() {
        let transcript = read(PYTHON_JSON, Flavour::Python).unwrap();
        assert_eq!(transcript.lines.len(), 2);
        // Seconds as floats, milliseconds on the way out.
        assert_eq!(transcript.lines[0].start_ms, 10_000);
        assert_eq!(transcript.lines[0].end_ms, 12_500);
        assert_eq!(transcript.lines[1].start_ms, 40_000);
    }

    #[test]
    fn both_flavours_find_the_same_hook() {
        let from_cpp = read(CPP_JSON, Flavour::Cpp).unwrap().hook().unwrap();
        let from_python = read(PYTHON_JSON, Flavour::Python).unwrap().hook().unwrap();
        assert_eq!(from_cpp, from_python);
        assert_eq!(from_cpp.at, vec![10_000, 40_000]);
    }

    #[test]
    fn the_wrong_flavour_is_an_error_rather_than_an_empty_transcript() {
        let err = read(CPP_JSON, Flavour::Python).unwrap_err();
        assert!(err.to_string().contains("different flavour"), "{err}");
    }

    /// Captured from whisper.cpp itself — `whisper-cli -m ggml-base.en.bin -oj`
    /// on five seconds of tone and noise, which is the shape of the problem:
    /// a stretch of a record with no words in it.
    ///
    /// Written down rather than described, because what a recogniser does with
    /// music is the thing every guard here is guarding against, and a fixture
    /// invented to match the guard proves only that it was written down twice.
    const NO_WORDS_IN_IT: &str = r#"{
        "systeminfo": "AVX = 1 | AVX2 = 1 | F16C = 1",
        "model": { "type": "base" },
        "params": { "model": "ggml-base.en.bin", "language": "en" },
        "result": { "language": "en" },
        "transcription": [
            { "timestamps": { "from": "00:00:00,000", "to": "00:00:02,240" },
              "offsets": { "from": 0, "to": 2240 },
              "text": " (gasping)" },
            { "timestamps": { "from": "00:00:02,240", "to": "00:00:04,580" },
              "offsets": { "from": 2240, "to": 4580 },
              "text": " (screaming)" }
        ]
    }"#;

    /// Captured from whisper.cpp —  on
    /// the spoken sentence "hold me closer now before the morning comes
    /// around", trimmed to its first few tokens.
    ///
    /// What it is here for: the recogniser got it **wrong**, and the numbers
    /// say so. It wrote "Though we'll meet closer now" — a line that reads
    /// like a lyric and would cue like one — and the words it invented carry
    /// 0.34 and 0.36 where the ones it heard carry over 0.95.
    const MISHEARD: &str = r#"{
  "params": {
    "model": "/root/.cache/booth/models/ggml-base.en.bin",
    "language": "en",
    "translate": false
  },
  "result": {
    "language": "en"
  },
  "transcription": [
    {
      "offsets": {
        "from": 0,
        "to": 2720
      },
      "text": " Though we'll meet closer now before the morning comes around.",
      "tokens": [
        {
          "text": " Though",
          "p": 0.338354,
          "offsets": {
            "from": 50,
            "to": 280
          }
        },
        {
          "text": " we",
          "p": 0.363759,
          "offsets": {
            "from": 340,
            "to": 400
          }
        },
        {
          "text": "'ll",
          "p": 0.796068,
          "offsets": {
            "from": 400,
            "to": 520
          }
        },
        {
          "text": " meet",
          "p": 0.60176,
          "offsets": {
            "from": 550,
            "to": 740
          }
        },
        {
          "text": " closer",
          "p": 0.971652,
          "offsets": {
            "from": 780,
            "to": 1050
          }
        },
        {
          "text": " now",
          "p": 0.971704,
          "offsets": {
            "from": 1050,
            "to": 1200
          }
        }
      ]
    }
  ]
}"#;

    #[test]
    fn how_sure_the_recogniser_was_comes_back_with_the_words() {
        let heard = read(MISHEARD, Flavour::Cpp).unwrap();
        let sure = heard.confidence.expect("whisper.cpp said and it was not read");
        assert!((sure - 0.674).abs() < 0.01, "{sure}");
        assert_eq!(heard.language.as_deref(), Some("en"));
    }

    #[test]
    fn the_markers_whisper_writes_into_its_own_stream_are_not_scored() {
        // `[_BEG_]` scores 0.99 and is not a word anybody sang. Counting it
        // flatters a transcript in proportion to how little of it is words.
        let with_marker = MISHEARD.replace(
            r#""tokens": ["#,
            r#""tokens": [{"text": "[_BEG_]", "p": 0.99, "offsets": {"from": 0, "to": 0}},"#,
        );
        let plain = read(MISHEARD, Flavour::Cpp).unwrap().confidence.unwrap();
        let marked = read(&with_marker, Flavour::Cpp).unwrap().confidence.unwrap();
        assert!((plain - marked).abs() < 0.001, "{plain} against {marked}");
    }

    #[test]
    fn a_recogniser_that_says_nothing_about_itself_still_gives_its_words() {
        // The short JSON an older whisper.cpp writes has no tokens in it. The
        // transcript is still worth having; there is just nothing to say about
        // how sure it was.
        let heard = read(CPP_JSON, Flavour::Cpp).unwrap();
        assert!(!heard.lines.is_empty());
        assert_eq!(heard.confidence, None);
    }

    #[test]
    fn what_a_recogniser_makes_of_music_is_not_words() {
        // Both of those are the recogniser describing a noise, and neither is
        // a lyric. Left in, they would group together into the most repeated
        // "line" on every instrumental in the library and cue the hook to a
        // cymbal.
        let transcript = read(NO_WORDS_IN_IT, Flavour::Cpp).unwrap();
        assert!(transcript.lines.is_empty(), "{:?}", transcript.lines);
        assert!(transcript.is_empty());
        assert!(transcript.hook().is_none());
        assert!(transcript.moments().is_empty());
    }

    #[test]
    fn annotations_are_not_lyrics() {
        assert!(!is_speech("[Music]"));
        assert!(!is_speech(" (upbeat music) "));
        assert!(!is_speech("*laughs*"));
        assert!(!is_speech("♪♪♪"));
        assert!(!is_speech("   "));
        assert!(is_speech("hold me closer now"));
        // A line that merely mentions a bracket is still a line.
        assert!(is_speech("[Chorus] hold me closer now"));
    }

    #[test]
    fn the_program_name_says_which_one_it_is() {
        assert_eq!(Flavour::of(Path::new("/usr/local/bin/whisper")), Flavour::Python);
        assert_eq!(Flavour::of(Path::new("whisper-cli")), Flavour::Cpp);
        assert_eq!(Flavour::of(Path::new("/opt/whisper.cpp/build/bin/whisper-cli")), Flavour::Cpp);
        assert_eq!(Flavour::of(Path::new("whisper.exe")), Flavour::Python);
    }

    #[test]
    fn progress_is_read_off_either_programs_output() {
        let seen = std::sync::Mutex::new(Vec::new());
        let text = "whisper_print_progress_callback: progress =  15%\n\
                    whisper_print_progress_callback: progress =  45%\n\
                    whisper_print_progress_callback: progress = 100%\n";
        watch(text.as_bytes(), &|p| seen.lock().unwrap().push(p));
        assert_eq!(seen.into_inner().unwrap(), vec![15, 45, 99], "100% is not finished");
    }

    #[test]
    fn a_line_with_no_percentage_is_not_progress() {
        let seen = std::sync::Mutex::new(Vec::new());
        let whole = watch(
            "whisper_init_from_file_with_params_no_state: loading model\n".as_bytes(),
            &|p| seen.lock().unwrap().push(p),
        );
        assert!(seen.into_inner().unwrap().is_empty());
        assert!(whole.contains("loading model"), "the text is kept for the error path");
    }

    #[test]
    fn a_model_in_the_wrong_format_is_explained() {
        let hint = diagnose("whisper_init: failed to load model\n").expect("no hint");
        assert!(hint.contains("ggml model"), "{hint}");
    }

    #[test]
    fn a_missing_ffmpeg_is_explained() {
        let stderr = "FileNotFoundError: [Errno 2] No such file or directory: 'ffmpeg' not found";
        assert!(diagnose(stderr).is_some());
        assert!(diagnose("RuntimeError: CUDA out of memory").is_none());
    }

    #[test]
    fn a_stem_with_nothing_sung_on_it_never_reaches_the_recogniser() {
        // The binary does not exist, so reaching it would be an error. An
        // instrumental is answered before that and costs nothing.
        let dir = std::env::temp_dir().join("musicai-whisper-instrumental");
        let mut config = Config::new(dir);
        config.program = OsString::from("definitely-not-a-real-whisper-binary");
        config.model = Some(PathBuf::from("model.bin"));

        let audio = Audio::new(16_000, vec![vec![0.0; 16_000 * 4]]).unwrap();
        let heard = transcribe_audio(&audio, &config, &|_| {})
            .expect("an instrumental should not need a recogniser at all");
        assert!(heard.lines.is_empty(), "{heard:?}");
    }

    #[test]
    fn a_record_whose_stem_has_nothing_sung_on_it_never_reaches_the_recogniser_either() {
        // The record is loud from end to end — it is a record — and the stem
        // is what says whether anybody is singing on it. The binary does not
        // exist, so reaching it would be an error.
        let dir = std::env::temp_dir().join("musicai-whisper-instrumental-mix");
        let mut config = Config::new(dir);
        config.program = OsString::from("definitely-not-a-real-whisper-binary");
        config.model = Some(PathBuf::from("model.bin"));

        let mix = Audio::new(16_000, vec![tone(110.0, 16_000, 4.0)]).unwrap();
        let stem = Audio::new(16_000, vec![vec![0.0; 16_000 * 4]]).unwrap();
        let heard = transcribe_mix(&mix, &stem, &config, &|_| {})
            .expect("an instrumental should not need a recogniser at all");
        assert!(heard.transcript.lines.is_empty(), "{heard:?}");
        assert_eq!(heard.handed, Handed::Nothing);
    }

    #[test]
    fn a_record_whose_stem_is_singing_reaches_the_recogniser_with_the_record() {
        // Which it cannot here, since there is no binary — but the error is
        // the recogniser's, so the stretches were cut and handed over, rather
        // than the stem being answered for as silent.
        let dir = std::env::temp_dir().join("musicai-whisper-missing-mix");
        let mut config = Config::new(dir);
        config.program = OsString::from("definitely-not-a-real-whisper-binary");
        config.model = Some(PathBuf::from("model.bin"));

        let mix = Audio::new(16_000, vec![tone(110.0, 16_000, 4.0)]).unwrap();
        let mut voice = vec![0.0f32; 16_000 * 4];
        voice[16_000..32_000].copy_from_slice(&tone(220.0, 16_000, 1.0));
        let stem = Audio::new(16_000, vec![voice]).unwrap();
        let err = transcribe_mix(&mix, &stem, &config, &|_| {}).unwrap_err();
        assert!(err.to_string().contains("not on PATH"), "{err}");
    }

    #[test]
    fn a_missing_binary_says_what_to_install() {
        let dir = std::env::temp_dir().join("musicai-whisper-missing");
        let mut config = Config::new(dir);
        config.program = OsString::from("definitely-not-a-real-whisper-binary");
        config.model = Some(PathBuf::from("model.bin"));

        // Audio with a voice on it: the binary is only reached for a stem
        // worth transcribing, and silence is now answered before that.
        let audio = Audio::new(16_000, vec![tone(220.0, 16_000, 1.0)]).unwrap();
        let err = transcribe_audio(&audio, &config, &|_| {}).unwrap_err();
        assert!(err.to_string().contains("not on PATH"), "{err}");
        assert!(err.to_string().contains("works without it"), "{err}");
    }

    #[test]
    fn whisper_cpp_without_a_model_says_so_before_running_anything() {
        // Including before deciding there is nothing to transcribe: silence
        // here, and it still says the recogniser is not set up.
        let config = Config::new(std::env::temp_dir().join("musicai-whisper-nomodel"));
        let audio = Audio::new(16_000, vec![vec![0.0; 16_000]]).unwrap();
        let err = transcribe_audio(&audio, &config, &|_| {}).unwrap_err();
        assert!(err.to_string().contains("needs a model file"), "{err}");
    }

    fn tone(hz: f32, rate: u32, secs: f32) -> Vec<f32> {
        let frames = (rate as f32 * secs) as usize;
        (0..frames)
            .map(|i| {
                let t = i as f32 / rate as f32;
                (2.0 * std::f32::consts::PI * hz * t).sin()
            })
            .collect()
    }

    #[test]
    fn the_speech_file_is_mono_sixteen_bit_and_sixteen_kilohertz() {
        let dir = std::env::temp_dir().join("musicai-whisper-wav");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("words.wav");

        let left = tone(440.0, 44_100, 0.5);
        let right = left.iter().map(|s| -s).collect();
        let audio = Audio::new(44_100, vec![left, right]).unwrap();
        write_speech(&audio, &path).unwrap();

        let reader = hound::WavReader::open(&path).unwrap();
        let spec = reader.spec();
        assert_eq!(spec.channels, 1);
        assert_eq!(spec.sample_rate, SPEECH_RATE);
        assert_eq!(spec.bits_per_sample, 16);
        assert!(reader.duration().abs_diff(SPEECH_RATE / 2) < 8, "{} frames", reader.duration());

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
