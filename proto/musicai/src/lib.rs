//! A local audio toolkit: EBU R128 loudness normalization and stem separation
//! for mp3, flac and wav files.
//!
//! Everything runs on the machine it is invoked on. Nothing is uploaded, and
//! nothing is downloaded at run time.

pub mod analysis;
pub mod audio;
pub mod audit;
pub mod awake;
pub mod cli;
pub mod clock;
pub mod commands;
pub mod compat;
pub mod discover;
pub mod dsp;
pub mod emulator;
pub mod export;
pub mod fetch;
pub mod hash;
pub mod loudness;
pub mod normalize;
pub mod quality;
pub mod recording;
pub mod rekordbox;
pub mod report;
pub mod stems;
pub mod tag;
pub mod transcribe;
pub mod volume;
