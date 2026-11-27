//! On-disk stores for the journal: the data folder, raw files and the run log.

mod accounts;
pub mod journal;
pub mod paths;
pub mod pipeline;
pub mod rawfiles;
pub mod rebuild;
pub mod runlog;
pub mod state;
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
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Page cache of every SQLite connection the store opens, in KiB (`PRAGMA cache_size = -N`). SQLite's default
/// (2,000 KiB per connection) filled the watcher's cache and every window command's on a large journal, and the
/// freed pages stayed committed in the app's heap: idle memory after a window grew with the journal. Pages are
/// read from the OS file cache instead.
pub const PAGE_CACHE_KIB: i64 = 256;
