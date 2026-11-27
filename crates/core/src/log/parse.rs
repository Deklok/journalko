//! One log line in, one typed event out. Hand-written matching, no regex.

use crate::ids::{GameId, Guid, LogTime, SeriesId};

use super::event::{GameResult, LogEvent, LogEventKind, Phase, RunbackChoice, Ruleset, SeriesKind, Slot};

/// Parses one log line. `None` for lines we have no use for (and for any line without a
/// valid timestamp); `Unrecognized` for lifecycle-looking lines that match no rule.
pub fn parse_line(line: &str) -> Option<LogEvent> {
    let (at, rest) = split_timestamp(line)?;
    if is_bot_controller(rest) {
        return Some(LogEvent { at, kind: LogEventKind::BotController });
    }
    if let Some(paused) = pause_change(rest) {
        return Some(LogEvent { at, kind: LogEventKind::PauseChanged { paused } });
    }
    let msg = message(rest);
    if msg.contains("PlayerHovered") {
        return None;
    }
    let kind = parse_message(msg).or_else(|| looks_like_lifecycle(msg).then(|| LogEventKind::Unrecognized { line: line.to_string() }))?;
    Some(LogEvent { at, kind })
}

/// The leading `[2026.11.08-15.30.13:321]` of a log line as UTC milliseconds.
pub fn line_time(line: &str) -> Option<LogTime> {
    split_timestamp(line).map(|(at, _)| at)
}

fn parse_message(msg: &str) -> Option<LogEventKind> {
    parse_series_start(msg)
        .or_else(|| parse_phase(msg))
        .or_else(|| parse_game_started(msg))
        .or_else(|| parse_game_ended(msg))
        .or_else(|| parse_champion(msg))
        .or_else(|| parse_modifier(msg))
        .or_else(|| parse_runback(msg))
        .or_else(|| parse_notice(msg))
}

fn looks_like_lifecycle(msg: &str) -> bool {
    (msg.contains("starting new ") && msg.contains("series"))
        || [
            "ProcessEndOfGame for",
            "game started [",
            "Update state [",
            "PlayerSelectedChampion",
            "PlayerSelectedModifier",
            "PlayerSelectedRunbackChoice",
        ]
        .iter()
        .any(|m| msg.contains(m))
}

/// The two bot-controller lines, category and message exact.
fn is_bot_controller(rest: &str) -> bool {
    match rest.strip_prefix("LogLionGameMode:") {
        Some(msg) => matches!(msg.trim(), "Destroy BotController" | "Destroy MLBotController"),
        None => false,
    }
}

/// `LogLionPauseManager: Pause state changed event: PAUSE [...]` (true) or `UNPAUSE` (false).
fn pause_change(rest: &str) -> Option<bool> {
    let msg = rest.strip_prefix("LogLionPauseManager:")?.trim_start();
    match msg.strip_prefix("Pause state changed event: ")?.split_whitespace().next()? {
        "PAUSE" => Some(true),
        "UNPAUSE" => Some(false),
        _ => None,
    }
}

// ---- timestamp -------------------------------------------------------------------------

/// Splits `[YYYY.MM.DD-HH.MM.SS:mmm][frame]rest` into the time and `rest`.
pub(super) fn split_timestamp(line: &str) -> Option<(LogTime, &str)> {
    let inner = line.strip_prefix('[')?;
    let (stamp, after) = inner.split_once(']')?;
    let at = parse_stamp(stamp)?;
    let after = after.strip_prefix('[')?;
    let (_frame, rest) = after.split_once(']')?;
    Some((at, rest))
}

fn parse_stamp(s: &str) -> Option<LogTime> {
    let b = s.as_bytes();
    if b.len() != 23 {
        return None;
    }
    for (i, sep) in [(4, b'.'), (7, b'.'), (10, b'-'), (13, b'.'), (16, b'.'), (19, b':')] {
        if b[i] != sep {
            return None;
        }
    }
    let num = |from: usize, to: usize| -> Option<i64> {
        let part = s.get(from..to)?;
        if part.bytes().all(|c| c.is_ascii_digit()) {
            part.parse().ok()
        } else {
            None
        }
    };
    let (year, month, day) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (hour, min, sec, ms) = (num(11, 13)?, num(14, 16)?, num(17, 19)?, num(20, 23)?);
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) || hour > 23 || min > 59 || sec > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(LogTime(((days * 24 + hour) * 60 + min) * 60_000 + sec * 1000 + ms))
}

fn days_in_month(year: i64, month: i64) -> i64 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Hinnant's days-from-civil).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The text after `Category:`, without leading spaces.
fn message(rest: &str) -> &str {
    match rest.split_once(':') {
        Some((_category, msg)) => msg.trim_start(),
        None => "",
    }
}

// ---- small helpers ---------------------------------------------------------------------

/// The text right after `marker` up to (not including) the first char in `stops`.
fn after<'a>(msg: &'a str, marker: &str, stops: &[char]) -> Option<&'a str> {
    let (_, tail) = msg.split_once(marker)?;
    let end = tail.find(stops).unwrap_or(tail.len());
    Some(tail[..end].trim())
}

/// Lowercase dashed uuid (36 chars), or `None`.
fn dashed_uuid(token: &str) -> Option<String> {
    if token.len() == 36 && Guid::parse(token).is_some() {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

fn series_id(token: &str) -> Option<SeriesId> {
    if token.len() == 8 && token.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Some(SeriesId(token.to_ascii_lowercase()));
    }
    dashed_uuid(token).map(SeriesId)
}

fn slot(msg: &str) -> Option<Slot> {
    match after(msg, "slot: ELionPregameSlot::", &[',', ']'])? {
        "LeftPoint" => Some(Slot::LeftPoint),
        "LeftAssist" => Some(Slot::LeftAssist),
        "RightPoint" => Some(Slot::RightPoint),
        "RightAssist" => Some(Slot::RightAssist),
        _ => None,
    }
}

// ---- line shapes -----------------------------------------------------------------------

/// The rulesets of the game's bot matches, lower-cased.
const BOT_RULESETS: [&str; 1] = ["995111ad-4ce3-75c2-d553-80a15603a6c1"];

fn parse_series_start(msg: &str) -> Option<LogEventKind> {
    let tail = msg.strip_prefix("starting new ")?;
    if let Some(t) = tail.strip_prefix("online series from ruleset ") {
        // A bot match. The real series id comes in a later line we do not read, so the
        // ruleset id stands in for it; a bot series never becomes a set.
        let id = series_id(t.split_whitespace().next()?)?;
        if !BOT_RULESETS.contains(&id.0.as_str()) {
            // Another queue with this line shape must not be taken for a bot match: it gets the
            // treatment of any unrecognized lifecycle line.
            return None;
        }
        return Some(LogEventKind::SeriesStarted { kind: SeriesKind::Bots, series: id });
    }
    if let Some(t) = tail.strip_prefix("online series ") {
        let id = series_id(t.split_whitespace().next()?)?;
        return Some(LogEventKind::SeriesStarted { kind: SeriesKind::Online, series: id });
    }
    if let Some(t) = tail.strip_prefix("spectated series ") {
        let id = series_id(t.split_whitespace().next()?)?;
        return Some(LogEventKind::SeriesStarted { kind: SeriesKind::Spectated, series: id });
    }
    let t = tail.strip_prefix("offline series from ruleset ")?;
    let (ruleset, id) = t.split_once(" (series id = ")?;
    let id = series_id(id.split(')').next()?.trim())?;
    let ruleset = match ruleset.trim() {
        "" => return None,
        "DA_LionTrainingRuleset" => Ruleset::Training,
        "DA_LionReplayRuleset" => Ruleset::Replay,
        other => Ruleset::Other(other.to_string()),
    };
    Some(LogEventKind::SeriesStarted { kind: SeriesKind::Offline(ruleset), series: id })
}

fn parse_phase(msg: &str) -> Option<LogEventKind> {
    if !msg.starts_with("Update state [") {
        return None;
    }
    let phase = match after(msg, "State:ELionSeriesState::", &[']'])? {
        "Idle" => Phase::Idle,
        "Pregame" => Phase::Pregame,
        "InGame" => Phase::InGame,
        "PostMatch" => Phase::PostMatch,
        _ => return None,
    };
    Some(LogEventKind::PhaseChanged(phase))
}

fn parse_game_started(msg: &str) -> Option<LogEventKind> {
    if !msg.starts_with("game started [") {
        return None;
    }
    let id = dashed_uuid(after(msg, "game-id:", &[']'])?)?;
    Some(LogEventKind::GameStarted { game: GameId(id) })
}

fn parse_game_ended(msg: &str) -> Option<LogEventKind> {
    let id = dashed_uuid(after(msg, "ProcessEndOfGame for ", &[':'])?)?;
    let name = after(msg, "Result:ELionMegaPacketOutcomeResult::", &[' ', ',', ']'])?;
    let result = match name {
        "" => return None,
        "complete" => GameResult::Complete,
        "disconnect" => GameResult::Disconnect,
        "end_requested" => GameResult::EndRequested,
        "spectate_cleanup" => GameResult::SpectateCleanup,
        "unhandled_tick_manager_shutdown" => GameResult::UnhandledTickManagerShutdown,
        "gvs_failure" => GameResult::GvsFailure,
        other => GameResult::Other(other.to_string()),
    };
    Some(LogEventKind::GameEnded { game: GameId(id), result })
}

fn parse_champion(msg: &str) -> Option<LogEventKind> {
    if !msg.contains("PlayerSelectedChampion") {
        return None;
    }
    let champion = Guid::parse(after(msg, "champion:", &[',', ']'])?)?;
    Some(LogEventKind::ChampionSelected { slot: slot(msg)?, champion })
}

fn parse_modifier(msg: &str) -> Option<LogEventKind> {
    if !msg.contains("PlayerSelectedModifier") {
        return None;
    }
    let modifier = Guid::parse(after(msg, "modifier:", &[',', ']'])?)?;
    Some(LogEventKind::ModifierSelected { slot: slot(msg)?, modifier })
}

fn parse_runback(msg: &str) -> Option<LogEventKind> {
    if !msg.contains("PlayerSelectedRunbackChoice") {
        return None;
    }
    let choice = match after(msg, "choice ELionPostsetRunbackChoice::", &[']', ','])? {
        "Accepted" => RunbackChoice::Accepted,
        "AcceptedChangeOptions" => RunbackChoice::AcceptedChangeOptions,
        "Rejected" => RunbackChoice::Rejected,
        _ => return None,
    };
    Some(LogEventKind::RunbackSelected { slot: slot(msg)?, choice })
}

fn parse_notice(msg: &str) -> Option<LogEventKind> {
    if msg.starts_with("Series ended") {
        Some(LogEventKind::SeriesEndedNotice)
    } else if msg.trim_end() == "Warning: Connection closed. Terminating unfinished Series." {
        Some(LogEventKind::ConnectionClosed)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{GameId, Guid, LogTime, SeriesId};
    use crate::log::event::{GameResult, LogEventKind, Phase, RunbackChoice, Ruleset, SeriesKind, Slot};

    fn kind(line: &str) -> LogEventKind { parse_line(line).expect(line).kind }
    const T: &str = "[2026.11.08-06.02.58:231][398]";

    #[test]
    fn the_region_line_is_not_a_tracker_event() {
        assert_eq!(parse_line(&format!(r#"{T}LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity "am" in client config"#)), None);
    }

    #[test]
    fn timestamp_is_utc_milliseconds() {
        let e = parse_line(&format!("{T}LogLionSeriesManager: Update state [State:ELionSeriesState::InGame]")).unwrap();
        assert_eq!(e.at, LogTime(1_794_117_778_231));   // 2026-11-08T06:02:58.231Z
        assert_eq!(e.kind, LogEventKind::PhaseChanged(Phase::InGame));
    }
    #[test]
    fn series_starts() {
        // the real online line carries the game server address and data center after the id
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: starting new online series ED8451E9-6889-4f14-8469-26190665bbe1 from 203.0.113.1:7777 [pod scope: lionriot.aws-dfw2-prod.prod]")),
            LogEventKind::SeriesStarted { kind: SeriesKind::Online, series: SeriesId("ed8451e9-6889-4f14-8469-26190665bbe1".into()) });
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: starting new online series ed8451e9-6889-4f14-8469-26190665bbe1")),
            LogEventKind::SeriesStarted { kind: SeriesKind::Online, series: SeriesId("ed8451e9-6889-4f14-8469-26190665bbe1".into()) });
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: starting new spectated series 765cf566-e459-4ab6-807f-fa09057b7a0f")),
            LogEventKind::SeriesStarted { kind: SeriesKind::Spectated, series: SeriesId("765cf566-e459-4ab6-807f-fa09057b7a0f".into()) });
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: starting new offline series from ruleset DA_LionTrainingRuleset (series id = 72887437)")),
            LogEventKind::SeriesStarted { kind: SeriesKind::Offline(Ruleset::Training), series: SeriesId("72887437".into()) });
    }
    #[test]
    fn a_bot_series_start_is_recognized() {
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: starting new online series from ruleset 995111AD-4CE3-75C2-D553-80A15603A6C1")),
            LogEventKind::SeriesStarted { kind: SeriesKind::Bots, series: SeriesId("995111ad-4ce3-75c2-d553-80a15603a6c1".into()) });
    }
    #[test]
    fn an_unknown_ruleset_is_not_a_bot_series() {
        let got = kind(&format!("{T}LogLionSeriesManager: starting new online series from ruleset 00000000-0000-4000-8000-000000000000"));
        assert!(!matches!(got, LogEventKind::SeriesStarted { kind: SeriesKind::Bots, .. }));
        assert!(matches!(got, LogEventKind::Unrecognized { .. }));
    }
    #[test]
    fn an_online_series_start_still_needs_its_address() {
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: starting new online series ed8451e9-6889-4f14-8469-26190665bbe1 from 203.0.113.1:7777 [pod scope: lionriot.aws-dfw2-prod.prod]")),
            LogEventKind::SeriesStarted { kind: SeriesKind::Online, series: SeriesId("ed8451e9-6889-4f14-8469-26190665bbe1".into()) });
    }
    #[test]
    fn game_start_and_end_share_one_id_format() {
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: game started [game-id: F6CD1376-4F1D-F8B8-027E-E9823E2C1680]")),
            LogEventKind::GameStarted { game: GameId("f6cd1376-4f1d-f8b8-027e-e9823e2c1680".into()) });
        assert_eq!(kind(&format!("{T}LogLionGameMode: Completed ProcessEndOfGame for 3b53f8af-e747-4d31-a3dd-19e0e2b6ac16: Result:ELionMegaPacketOutcomeResult::complete")),
            LogEventKind::GameEnded { game: GameId("3b53f8af-e747-4d31-a3dd-19e0e2b6ac16".into()), result: GameResult::Complete });
    }
    #[test]
    fn picks_and_runback_read_the_slot_as_data() {
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: Processing PlayerSelectedChampion [slot: ELionPregameSlot::LeftPoint, champion: 311B672550B8468BB40E9A33F25323AF]")),
            LogEventKind::ChampionSelected { slot: Slot::LeftPoint, champion: Guid::parse("311b672550b8468bb40e9a33f25323af").unwrap() });
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: Processing PlayerSelectedModifier [slot: ELionPregameSlot::RightPoint, modifier: 1D04483F432F0B99F01CC6B5ABBFD4FD]")),
            LogEventKind::ModifierSelected { slot: Slot::RightPoint, modifier: Guid::parse("1d04483f432f0b99f01cc6b5abbfd4fd").unwrap() });
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: Processing PlayerSelectedRunbackChoice [slot: ELionPregameSlot::RightPoint, choice ELionPostsetRunbackChoice::Accepted]")),
            LogEventKind::RunbackSelected { slot: Slot::RightPoint, choice: RunbackChoice::Accepted });
    }
    #[test]
    fn notices() {
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: Series ended, trimming allocator caches.")), LogEventKind::SeriesEndedNotice);
        assert_eq!(kind(&format!("{T}LogLionSeries: Warning: Connection closed. Terminating unfinished Series.")), LogEventKind::ConnectionClosed);
    }
    #[test]
    fn lines_we_do_not_use_are_none() {
        for l in [
            format!("{T}LogLionSeriesManager: Processing PlayerHoveredChampion [slot: ELionPregameSlot::LeftPoint, champion: 50ABE6294943AEB040ED4B8629E14580]"),
            format!("{T}LogLionSeriesManager: Processing PlayerHoveredRunbackChoice [slot: ELionPregameSlot::LeftPoint, choice ELionPostsetRunbackChoice::Rejected]"),
            format!("{T}LogLionGameMode: Round ended, trimming allocator caches and forcing a full garbage collection."),
            format!("{T}LogLionPauseManager: Pause manager ticking [frame:4655]"),
            "LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]".to_string(),   // no timestamp
            String::new(),
        ] { assert_eq!(parse_line(&l), None, "{l}"); }
    }
    #[test]
    fn the_bot_controller_lines_parse() {
        assert_eq!(kind(&format!("{T}LogLionGameMode: Destroy BotController")), LogEventKind::BotController);
        assert_eq!(kind(&format!("{T}LogLionGameMode: Destroy MLBotController")), LogEventKind::BotController);
        assert_eq!(kind(&format!("{T}LogLionGameMode: Destroy MLBotController\r")), LogEventKind::BotController);
    }
    #[test]
    fn the_same_words_elsewhere_are_not_a_bot_controller() {
        for l in [
            format!("{T}LogLionSeriesManager: Destroy BotController"),
            format!("{T}LogLionPauseManager: Destroy MLBotController"),
            format!("{T}LogLionGameMode: Destroy BotControllerX"),
            format!("{T}LogLionGameMode: ALionGameManager::DestroyAllControllers. ManagedLocalPlayers: 0, LocalPlayers: 1"),
            format!("{T}LogLionGameMode: Round ended, trimming allocator caches and forcing a full garbage collection."),
            format!("{T}LogLionGameMode: No Script Component List Overlay"),
        ] { assert_eq!(parse_line(&l), None, "{l}"); }
    }
    #[test]
    fn the_pause_lines_parse() {
        assert_eq!(kind(&format!("{T}LogLionPauseManager: Pause state changed event: PAUSE [current-frame:4655 target-frame:4655 player-index:0 menu-tag:None]")),
            LogEventKind::PauseChanged { paused: true });
        assert_eq!(kind(&format!("{T}LogLionPauseManager: Pause state changed event: UNPAUSE [current-frame:4700 target-frame:4700 player-index:0 menu-tag:None]")),
            LogEventKind::PauseChanged { paused: false });
        assert_eq!(kind(&format!("{T}LogLionPauseManager: Pause state changed event: UNPAUSE\r")), LogEventKind::PauseChanged { paused: false });
    }
    #[test]
    fn other_pause_manager_lines_are_none() {
        for l in [
            format!("{T}LogLionPauseManager: Pause manager ticking [frame:4655]"),
            format!("{T}LogLionPauseManager: Pause state changed event: SOMETHING"),
            format!("{T}LogLionSeriesManager: Pause state changed event: PAUSE"),
        ] { assert_eq!(parse_line(&l), None, "{l}"); }
    }
    #[test]
    fn unknown_names_are_not_dropped() {
        assert!(matches!(kind(&format!("{T}LogLionSeriesManager: Update state [State:ELionSeriesState::Rematch]")), LogEventKind::Unrecognized { .. }));
        assert!(matches!(kind(&format!("{T}LogLionSeriesManager: starting new ranked series 765cf566-e459-4ab6-807f-fa09057b7a0f")), LogEventKind::Unrecognized { .. }));
        assert!(matches!(kind(&format!("{T}LogLionSeriesManager: Processing PlayerSelectedChampion [slot: ELionPregameSlot::Middle, champion: 311B672550B8468BB40E9A33F25323AF]")), LogEventKind::Unrecognized { .. }));
        assert_eq!(kind(&format!("{T}LogLionGameMode: Completed ProcessEndOfGame for 3b53f8af-e747-4d31-a3dd-19e0e2b6ac16: Result:ELionMegaPacketOutcomeResult::forfeit")),
            LogEventKind::GameEnded { game: GameId("3b53f8af-e747-4d31-a3dd-19e0e2b6ac16".into()), result: GameResult::Other("forfeit".into()) });
    }
    #[test]
    fn guid_accepts_both_spellings() {
        assert_eq!(Guid::parse("311B6725-50B8-468B-B40E-9A33F25323AF"), Guid::parse("311b672550b8468bb40e9a33f25323af"));
        assert_eq!(Guid::parse("not-a-guid"), None);
    }

    // extra tests (not from the brief)
    fn end_result(name: &str) -> GameResult {
        let k = kind(&format!("{T}LogLionGameMode: Completed ProcessEndOfGame for 3b53f8af-e747-4d31-a3dd-19e0e2b6ac16: Result:ELionMegaPacketOutcomeResult::{name}"));
        let LogEventKind::GameEnded { result, .. } = k else { panic!("not a game end: {k:?}") };
        result
    }
    #[test]
    fn every_named_result_parses_to_its_variant() {
        assert_eq!(end_result("gvs_failure"), GameResult::GvsFailure);
        assert_eq!(end_result("end_requested"), GameResult::EndRequested);
        assert_eq!(end_result("disconnect"), GameResult::Disconnect);
        assert_eq!(end_result("spectate_cleanup"), GameResult::SpectateCleanup);
        assert_eq!(end_result("unhandled_tick_manager_shutdown"), GameResult::UnhandledTickManagerShutdown);
    }
    #[test]
    fn impossible_timestamps_and_padded_frames() {
        assert_eq!(parse_line("[2026.13.08-06.02.58:231][398]LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]"), None);
        assert_eq!(parse_line("[2026.11.08-24.02.58:231][398]LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]"), None);
        assert_eq!(kind("[2026.11.08-06.02.58:231][ 47]LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]"), LogEventKind::PhaseChanged(Phase::Idle));
        assert!(matches!(kind(&format!("{T}LogLionSeriesManager: starting new online series nonsense")), LogEventKind::Unrecognized { .. }));
        assert_eq!(kind(&format!("{T}LogLionSeriesManager: starting new offline series from ruleset DA_LionReplayRuleset (series id = ABCDEF01)")),
            LogEventKind::SeriesStarted { kind: SeriesKind::Offline(Ruleset::Replay), series: SeriesId("abcdef01".into()) });
    }

    #[test]
    fn timestamps_across_a_year_boundary_and_on_a_leap_day() {
        let idle = "LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]";
        let old = parse_line(&format!("[2026.12.31-23.59.59:999][1]{idle}")).unwrap().at;
        let new = parse_line(&format!("[2027.01.01-00.00.00:000][1]{idle}")).unwrap().at;
        assert_eq!(new.0 - old.0, 1);
        assert!(parse_line(&format!("[2028.02.29-12.00.00:000][1]{idle}")).is_some());
        assert_eq!(parse_line(&format!("[2027.02.29-12.00.00:000][1]{idle}")), None);
    }
    #[test]
    fn line_time_reads_the_leading_timestamp() {
        assert_eq!(line_time("[2026.11.08-15.30.13:321][475]LogLionSeries: x"), Some(LogTime(1_794_151_813_321)));
        assert_eq!(line_time("LogInit: no timestamp"), None);
    }
}
