//! Display text for totals: counts, durations, records, percentages and per-game averages.
//! The UI never adds, averages or formats a number; every number it shows is made here.

/// `1204` reads `1,204`.
pub fn thousands(v: u64) -> String {
    let digits = v.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `40m`, `6h 05m`, `112h`. Under a minute (but not nothing) reads `<1m`. Minutes are floored.
pub fn duration(seconds: u64) -> String {
    let minutes = seconds / 60;
    let hours = minutes / 60;
    if seconds == 0 {
        "0m".to_string()
    } else if seconds < 60 {
        "<1m".to_string()
    } else if hours == 0 {
        format!("{minutes}m")
    } else if hours < 100 {
        format!("{hours}h {:02}m", minutes % 60)
    } else {
        format!("{}h", thousands(hours))
    }
}

/// `96-81`.
pub fn record(won: u64, lost: u64) -> String {
    format!("{}-{}", thousands(won), thousands(lost))
}

/// The share of wins, 0 to 100, as `pct` reads it: what a win-rate ring fills. `None` when nothing was decided.
pub fn win_share(won: u64, lost: u64) -> Option<u8> {
    let total = won + lost;
    if total == 0 {
        return None;
    }
    u8::try_from((won * 200 + total) / (total * 2)).ok()
}

/// The share of wins as a whole percentage, rounded half up. `None` when nothing was decided.
pub fn pct(won: u64, lost: u64) -> Option<String> {
    win_share(won, lost).map(|s| format!("{s}%"))
}

/// A per-game value: `0.9` under 10, `80` under 1,000, `2.3k` from 1,000. Floored, like `duration`.
/// `0` when there are no games.
pub fn average(total: u64, games: u64) -> String {
    if games == 0 {
        return "0".to_string();
    }
    let tenths = total * 10 / games;
    if tenths < 100 {
        format!("{}.{}", tenths / 10, tenths % 10)
    } else if tenths < 10_000 {
        (tenths / 10).to_string()
    } else {
        let hundreds = tenths / 1_000;
        format!("{}.{}k", thousands(hundreds / 10), hundreds % 10)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_like_the_spec() {
        assert_eq!(duration(0), "0m");
        assert_eq!(duration(59), "<1m");
        assert_eq!(duration(40 * 60), "40m");
        assert_eq!(duration(6 * 3600 + 5 * 60), "6h 05m");
        assert_eq!(duration(99 * 3600 + 59 * 60), "99h 59m");
        assert_eq!(duration(112 * 3600 + 40 * 60), "112h");
    }
    #[test]
    fn durations_floor_their_minutes() {
        assert_eq!(duration(60), "1m");
        assert_eq!(duration(3599), "59m");
        assert_eq!(duration(3600), "1h 00m");
        assert_eq!(duration(100 * 3600 - 1), "99h 59m");
        assert_eq!(duration(100 * 3600), "100h");
    }
    #[test]
    fn counts_records_and_percentages() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(1_204), "1,204");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000), "1,000");
        assert_eq!(record(96, 81), "96-81");
        assert_eq!(record(1_204, 0), "1,204-0");
        assert_eq!(pct(96, 81).as_deref(), Some("54%"));
        assert_eq!(pct(0, 0), None);
        assert_eq!(pct(1, 2).as_deref(), Some("33%"));
        assert_eq!(pct(1, 1).as_deref(), Some("50%"));
        assert_eq!(pct(1, 7).as_deref(), Some("13%"), "12.5 rounds half up");
        assert_eq!(pct(5, 0).as_deref(), Some("100%"));
    }
    #[test]
    fn the_win_share_is_the_percentage_as_a_number() {
        assert_eq!(win_share(96, 81), Some(54));
        assert_eq!(win_share(0, 0), None);
        assert_eq!(win_share(1, 7), Some(13), "12.5 rounds half up, as pct");
        assert_eq!(win_share(1, 199), Some(1));
        assert_eq!(win_share(0, 5), Some(0));
        assert_eq!(win_share(1_204, 987), Some(55));
        for (w, l) in [(96, 81), (1, 2), (3, 1), (0, 9), (9, 0)] {
            assert_eq!(pct(w, l), win_share(w, l).map(|s| format!("{s}%")));
        }
    }
    #[test]
    fn per_game_averages() {
        assert_eq!(average(0, 0), "0");
        assert_eq!(average(9, 10), "0.9");
        assert_eq!(average(22, 10), "2.2");
        assert_eq!(average(805, 10), "80");
        assert_eq!(average(23_000, 10), "2.3k");
        assert_eq!(average(5, 0), "0");
    }
}
