#![deny(clippy::wildcard_enum_match_arm)]

pub mod accounts;
pub mod derive;
pub mod ids;
pub mod log;
pub mod machine;
pub mod region;
pub mod roster;
pub mod summary;

#[cfg(test)]
mod tests {
    #[test]
    fn workspace_builds_and_tests_run_on_windows() {
        if !cfg!(target_os = "windows") {
            panic!("the workspace builds and runs its tests on Windows only");
        }
    }
}
