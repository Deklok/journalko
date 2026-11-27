//! Which account each run of the game belongs to. An account is one own player id.
//!
//! A run is one sign-in, so it has one account. Nobody types it in: it is worked out from what the
//! runs themselves show. `assign_accounts` is pure and is given every run at once, oldest first.

/// What one run shows about who played it. Ids are lower case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunClues {
    /// The player a fetched summary of one of the run's games was read as.
    pub summary: Option<String>,
    /// The player id of the run's first player line.
    pub line: Option<String>,
}

impl RunClues {
    /// The run's own answer: a summary outranks the line, because the summary's player is one the
    /// Riot Client's sign-in reported and the line is a pattern in the log.
    fn own(&self) -> Option<&str> {
        self.summary.as_deref().or(self.line.as_deref())
    }
}

/// One account per run, in the order given (oldest first).
///
/// A run with a clue of its own takes it. A run with none takes the account of the nearest earlier
/// run that has one, and with none earlier, of the nearest later one. The empty account `""` is
/// given only when no run has any clue.
pub fn assign_accounts(runs: &[RunClues]) -> Vec<String> {
    let first = runs.iter().find_map(RunClues::own).unwrap_or("");
    let mut current = first;
    runs.iter()
        .map(|run| {
            if let Some(own) = run.own() {
                current = own;
            }
            current.to_string()
        })
        .collect()
}

/// The run's player line and its summaries name different players.
pub fn disagrees(clues: &RunClues) -> bool {
    matches!((&clues.summary, &clues.line), (Some(summary), Some(line)) if summary != line)
}

/// The tag shown beside an account for a region key: what players call the region.
pub fn region_tag(key: &str) -> String {
    match key {
        "am" => "NA".to_string(),
        other => other.to_ascii_uppercase(),
    }
}

/// How an account is named: its latest name; with no name, its region tag; with neither, a plain word.
pub fn account_label(name: Option<&str>, tag: Option<&str>) -> String {
    match (name.filter(|n| !n.is_empty()), tag) {
        (Some(name), _) => name.to_string(),
        (None, Some(tag)) => format!("{tag} account"),
        (None, None) => "Account".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn s(id: &str) -> RunClues {
        RunClues { summary: Some(id.to_string()), line: None }
    }
    fn l(id: &str) -> RunClues {
        RunClues { summary: None, line: Some(id.to_string()) }
    }
    fn n() -> RunClues {
        RunClues::default()
    }
    fn b(summary: &str, line: &str) -> RunClues {
        RunClues { summary: Some(summary.to_string()), line: Some(line.to_string()) }
    }

    #[test]
    fn no_runs_no_accounts() {
        assert_eq!(assign_accounts(&[]), Vec::<String>::new());
    }
    #[test]
    fn runs_with_no_clue_at_all_share_the_empty_account() {
        assert_eq!(assign_accounts(&[n(), n()]), ["", ""]);
    }
    #[test]
    fn a_run_takes_its_own_clue_and_the_summary_outranks_the_line() {
        assert_eq!(assign_accounts(&[s("a")]), ["a"]);
        assert_eq!(assign_accounts(&[l("x")]), ["x"]);
        assert_eq!(assign_accounts(&[b("a", "x")]), ["a"]);
    }
    #[test]
    fn a_run_with_no_clue_takes_the_nearest_earlier_runs_account() {
        assert_eq!(assign_accounts(&[s("a"), n(), n(), s("b"), n()]), ["a", "a", "a", "b", "b"]);
        assert_eq!(assign_accounts(&[n(), l("x"), n(), s("a")]), ["x", "x", "x", "a"]);
    }
    #[test]
    fn with_none_earlier_it_takes_the_nearest_later_one() {
        assert_eq!(assign_accounts(&[n(), n(), s("b"), n()]), ["b", "b", "b", "b"]);
    }
    #[test]
    fn a_line_and_a_summary_that_differ_disagree() {
        assert!(disagrees(&b("a", "x")));
        assert!(!disagrees(&b("a", "a")));
        assert!(!disagrees(&s("a")));
        assert!(!disagrees(&l("x")));
        assert!(!disagrees(&n()));
    }
    #[test]
    fn the_tag_of_a_region() {
        assert_eq!(region_tag("am"), "NA");
        assert_eq!(region_tag("eu"), "EU");
        assert_eq!(region_tag("apac"), "APAC");
        assert_eq!(region_tag("kr"), "KR");
    }
    #[test]
    fn the_label_of_an_account() {
        assert_eq!(account_label(Some("Nyx"), Some("EU")), "Nyx");
        assert_eq!(account_label(Some("Nyx"), None), "Nyx");
        assert_eq!(account_label(None, Some("EU")), "EU account");
        assert_eq!(account_label(None, None), "Account");
        assert_eq!(account_label(Some(""), Some("NA")), "NA account");
    }

    fn clue() -> impl Strategy<Value = Option<String>> {
        prop_oneof![3 => Just(None), 1 => "[a-d]".prop_map(Some)]
    }

    proptest! {
        #[test]
        fn every_run_gets_the_account_the_rules_give(clues in proptest::collection::vec((clue(), clue()), 0..40)) {
            let runs: Vec<RunClues> = clues.into_iter().map(|(summary, line)| RunClues { summary, line }).collect();
            let own = |c: &RunClues| c.summary.clone().or_else(|| c.line.clone());
            let got = assign_accounts(&runs);
            prop_assert_eq!(got.len(), runs.len());
            for (i, run) in runs.iter().enumerate() {
                let want = own(run)
                    .or_else(|| runs[..i].iter().rev().find_map(own))
                    .or_else(|| runs[i + 1..].iter().find_map(own))
                    .unwrap_or_default();
                prop_assert_eq!(&got[i], &want, "run {}", i);
            }
        }
    }
}
