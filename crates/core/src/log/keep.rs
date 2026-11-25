const KEPT: [&str; 4] = [
    "LogLionSeriesManager",
    "LogLionSeries",
    "LogLionGameMode",
    "LogLionPauseManager",
];

/// True for the log lines that carry series/game lifecycle state.
///
/// The category is the text between the second `]` and the first `:` after it
/// (`[timestamp][frame]Category: message`); the message body is never searched.
pub fn is_kept(line: &str) -> bool {
    let Some(first) = line.find(']') else { return false };
    let rest = &line[first + 1..];
    let Some(second) = rest.find(']') else { return false };
    let rest = &rest[second + 1..];
    let Some(colon) = rest.find(':') else { return false };
    KEPT.contains(&&rest[..colon])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_four_lifecycle_categories() {
        for line in [
            "[2026.11.08-15.30.13:321][475]LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]",
            "[2026.11.08-15.30.13:313][475]LogLionSeries: cleaning up series",
            "[2026.11.08-06.06.09:373][785]LogLionGameMode: Completed ProcessEndOfGame for 11111111-2222-4333-8444-555555555555: Result:ELionMegaPacketOutcomeResult::complete",
            "[2026.11.08-04.10.00:000][ 47]LogLionPauseManager: Pause state changed event: PAUSE [current-frame:4655 target-frame:4655 player-index:0 menu-tag:None]",
        ] { assert!(is_kept(line), "{line}"); }
    }
    #[test]
    fn drops_everything_else() {
        for line in [
            "[2026.11.08-06.07.05:927][450]RGIOPHttp: LionPartyHeartbeat: Query End | POST https://example.invalid/party",
            "[2026.11.08-15.51.38:924][319]LogLionOnlineLobby: Sending game server disconnect message for series id d64f49f6-0000-0000-0000-000000000000",
            "[2026.11.08-06.02.58:230][398]LogLionLevelSpawner: Starting new spawner for game 66666666-7777-4888-9999-000000000000",
            "LogInit: Command Line: --client-id=lion-client",
            "RGIOPHttp: mentions LogLionSeriesManager: in its body but is not that category",
            "",
        ] { assert!(!is_kept(line), "{line}"); }
    }
}
