//! JournalKO on the web: a Cloudflare Worker that serves each connected player their own journal.
//!
//! Everything that decides something is plain code over `host::Host`, tested without Cloudflare. `cloud` is
//! what runs it there.

pub mod access;
mod awaited;
#[cfg(target_arch = "wasm32")]
mod cloud;
pub mod forget;
pub mod host;
pub mod index;
pub mod move_key;
#[cfg(test)]
mod move_key_tests;
mod keep;
mod lab;
#[cfg(test)]
mod lab_tests;
mod marks;
#[cfg(test)]
mod marks_tests;
pub mod pace;
mod past;
#[cfg(test)]
mod past_tests;
pub mod pc;
#[cfg(test)]
mod pc_tests;
pub mod player;
mod riot;
pub mod rso;
#[cfg(any(test, feature = "selfcheck"))]
mod sample;
mod sets;
#[cfg(test)]
mod sets_tests;
pub mod site;
#[cfg(test)]
mod sharing_tests;
pub mod startgg;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod testworld;
mod work;
