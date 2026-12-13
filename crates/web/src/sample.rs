//! Made-up matches, for tests.

/// A real match with other names, places and times.
pub fn match_json(id: &str, start: i64, players: [&str; 4]) -> String {
    let real = include_str!("../../../fixtures/api/00000000-0000-6000-8000-000000000003.json");
    let mut json = real.replace("00000000-0000-6000-8000-000000000003", id).replace("2026-11-26T04:31:12Z", &utc(start));
    for (real, player) in ["205", "203", "206", "001"].into_iter().zip(players) {
        json = json.replace(&format!("00000000-0000-5000-8000-000000000{real}"), player);
    }
    json
}

fn utc(ms: i64) -> String {
    let (days, s) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000) / 1000);
    // Days since the epoch to a date, counting years from March.
    let z = days + 719_468;
    let (era, day) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}
