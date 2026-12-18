//! The journal and its views, over any SQLite (`db`); with the `files` feature (on by default), also what keeps it on a
//! PC's disk: the data folder, raw files, the run log and `state.db`.

mod accounts;
pub mod db;
pub mod feed;
pub mod journal;
pub mod marks;
#[cfg(test)]
mod marks_tests;
pub mod merges;
#[cfg(test)]
mod merges_tests;
#[cfg(feature = "files")]
pub mod past;
#[cfg(feature = "files")]
pub mod paths;
#[cfg(feature = "files")]
pub mod pipeline;
#[cfg(feature = "files")]
pub mod rawfiles;
#[cfg(feature = "files")]
pub mod rebuild;
#[cfg(feature = "files")]
pub mod runlog;
#[cfg(feature = "files")]
pub mod state;
mod record;
pub mod totals;
mod testdata;
/// Lets a unit test reuse `tests/common`, which names this crate from the outside.
#[cfg(test)]
extern crate self as journal_store;
pub mod views;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("database: {0}")]
    Db(String),
    #[error("database: the query found no row")]
    NoRow,
    #[error("{0}")]
    Other(String),
}

impl From<serde_json::Error> for StoreError {
    fn from(e: serde_json::Error) -> StoreError {
        StoreError::Other(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Page cache of every SQLite connection the store opens, in KiB (`PRAGMA cache_size = -N`). Kept below SQLite's default (2,000 KiB) so idle memory does not grow with the journal; pages come from the OS file cache instead.
#[cfg(feature = "files")]
pub const PAGE_CACHE_KIB: i64 = 256;
