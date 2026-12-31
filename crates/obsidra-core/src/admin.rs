//! What the app and its helper that runs as root say to each other: one JSON value a line.
//!
//! The app opens with `Hello`, and the helper answers `Ready` or `Refused`. From then on the app sends `Say`s, each
//! with the number of the job it is about, and the helper answers with `Reply`s that carry the same number. Several
//! jobs may run at once. The answers to one job start with `Begun` and end with `Done` or `Refused`.
//!
//! Closing the helper's input stops everything and ends it. It also ends by itself after `IDLE` without a job.

use crate::ops::info::Change;
use crate::ops::{Choice, Conflict, Progress, Report, Request, Undo};
use crate::{Entry, wire};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::Duration;

/// Goes up with every change to what is said here, so that an app and a helper of different versions notice.
pub const PROTOCOL: u32 = 2;

/// How long the helper stays without a job. The time a computer sleeps counts.
pub const IDLE: Duration = Duration::from_secs(5 * 60);

/// The longest line the helper reads. A job names files; one with a hundred thousand of them still fits.
pub const LONGEST: usize = 64 << 20;

/// The first line of the app.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    pub obsidra: u32,
}

/// Everything the helper can be asked for. Adding to this list widens what root does for a user.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Job {
    /// The rows of a folder.
    List(#[serde(with = "wire")] PathBuf),
    /// Copies a file to a new path that the user can write to; the copy is the user's.
    Read { #[serde(with = "wire")] file: PathBuf, #[serde(with = "wire")] copy: PathBuf },
    /// Puts an edited copy in the place of the file, unless that changed since it was read.
    Write { #[serde(with = "wire")] copy: PathBuf, #[serde(with = "wire")] file: PathBuf, seen: Stamp },
    /// Copy, move, duplicate, rename, new folder, new file and delete. Everything else is refused.
    Do(Request),
    Change { #[serde(with = "wire::list")] paths: Vec<PathBuf>, what: Change },
    Undo(Undo),
}

/// Tells whether a file is still the one that was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub inode: u64,
    pub size: u64,
    pub modified: (i64, i64),
}

impl From<&std::fs::Metadata> for Stamp {
    fn from(st: &std::fs::Metadata) -> Self {
        Stamp { inode: st.ino(), size: st.len(), modified: (st.mtime(), st.mtime_nsec()) }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Say {
    /// Never the same twice.
    pub job: u64,
    pub what: What,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum What {
    Do(Box<Job>),
    Answer(Choice),
    Pause(bool),
    /// Stops this job. What is unfinished is removed first, then comes `Done`.
    Cancel,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Reply {
    /// 0 for what is not about a job.
    pub job: u64,
    pub event: Event,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Event {
    /// The password was right and the versions fit.
    Ready,
    /// The job was accepted. Without this it was never touched.
    Begun,
    Progress(Progress),
    Ask(Box<Conflict>),
    Rows(Vec<Entry>),
    /// The file as it was read or written.
    Stamp(Stamp),
    Done(Report),
    /// Nothing was done, and why.
    Refused(String),
}
