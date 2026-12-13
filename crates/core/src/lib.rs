#![deny(clippy::wildcard_enum_match_arm)]

pub mod accounts;
pub mod api;
pub mod derive;
pub mod ids;
pub mod log;
pub mod machine;
pub mod region;
pub mod roster;
pub mod sets;
pub mod summary;
pub mod tourney;

#[cfg(test)]
mod tests {
    #[test]
    fn workspace_builds_and_tests_run_on_windows() {
        if !cfg!(target_os = "windows") {
            panic!("the workspace builds and runs its tests on Windows only");
        }
    }
}
