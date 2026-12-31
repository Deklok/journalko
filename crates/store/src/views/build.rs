//! Pure builders: one set's facts in, the history row and the set detail out.
use super::board::{board, game_label, Scope};
use super::words::{view_word, Lang, ViewWord};
use super::{Board, Face, GameFacts, HistoryRow, LobbyKind, MatchUp, Names, Outcome, SetDetail, SetFacts, Tile, TileState};
use crate::journal::SummaryState;
use journal_core::api::DELETED;
use journal_core::log::Slot;
use journal_core::machine::series::Picks;
use journal_core::roster::{Named, Roster};
use journal_core::summary::{champ_key, GameRecord, Lobby, TeamRecord, JUGGERNAUT};

/// From this many games on a set has match-ups. The one being played counts.
const LONG_SET: usize = 12;

pub(super) fn face(n: &Named, lang: Lang) -> Face {
    match n {
        Named::Known { slug, name } => Face { slug: slug.clone(), name: name.clone() },
        Named::Unknown(_) => Face { slug: "unknown".into(), name: view_word(ViewWord::UnknownFighter, lang).into() },
    }
}

pub(super) fn fuse_text(n: &Named, lang: Lang) -> String {
    match n {
        Named::Known { name, .. } => name.clone(),
        Named::Unknown(_) => view_word(ViewWord::UnknownFuse, lang).into(),
    }
}

/// `marked`: the set was a bracket set too.
pub(super) fn lobby_kind(r: &GameRecord, marked: bool) -> Option<LobbyKind> {
    match r.lobby {
        _ if marked => Some(LobbyKind::Tournament),
        Lobby::Casual => Some(LobbyKind::Casual),
        Lobby::Private => Some(LobbyKind::Private),
        Lobby::Other(_) => None,
    }
}

pub(super) fn lobby_text(kind: Option<LobbyKind>, lang: Lang) -> Option<String> {
    kind.map(|kind| {
        view_word(
            match kind {
                LobbyKind::Casual => ViewWord::Casual,
                LobbyKind::Private => ViewWord::Private,
                LobbyKind::Tournament => ViewWord::Tournament,
            },
            lang,
        )
        .into()
    })
}

pub(super) fn name_of(names: &Names, puuid: &str, lang: Lang) -> String {
    if let Some(name) = names.get(puuid).or_else(|| names.get(&puuid.to_lowercase())) {
        return name.clone();
    }
    let nameless = if puuid.starts_with(DELETED) { ViewWord::DeletedPlayer } else { ViewWord::Unknown };
    view_word(nameless, lang).into()
}

pub(super) fn team_faces(team: &TeamRecord, player: Option<usize>, lang: Lang) -> Vec<Face> {
    team.played()
        .filter(|c| player.is_none_or(|p| c.player == p))
        .map(|c| face(&c.champ, lang))
        .collect()
}

/// The faces while there is no result: the same ones it will show (`TeamRecord::played`), except that the log does not
/// tell a duo from one player, so a Juggernaut duo shows its point until then.
fn pick_faces(picks: &Picks, roster: &Roster, lang: Lang) -> Vec<Face> {
    let juggernaut = |point| picks.modifiers.get(&point).is_some_and(|fuse| champ_key(&roster.fuse(fuse)) == JUGGERNAUT);
    let played = |slot: &Slot| match slot {
        Slot::LeftAssist => !juggernaut(Slot::LeftPoint),
        Slot::RightAssist => !juggernaut(Slot::RightPoint),
        Slot::LeftPoint | Slot::RightPoint => true,
    };
    picks.champions.iter().filter(|(slot, _)| played(slot)).map(|(_, id)| face(&roster.champion(id), lang)).collect()
}

fn with_record(g: &GameFacts) -> Option<(&GameFacts, &GameRecord)> {
    g.record.as_ref().filter(|_| g.state == SummaryState::Recorded).map(|r| (g, r))
}

pub(super) fn scored(games: &[GameFacts]) -> Vec<(&GameFacts, &GameRecord)> {
    games.iter().filter_map(with_record).collect()
}

fn wins_losses(scope: &Scope) -> (u32, u32) {
    let wins = scope.iter().filter(|(_, r)| r.won).count() as u32;
    (wins, scope.len() as u32 - wins)
}

pub fn history_row(set: &SetFacts, names: &Names, roster: &Roster, lang: Lang) -> HistoryRow {
    let scope = scored(&set.games);
    let score = (!scope.is_empty()).then(|| wins_losses(&scope));
    let (wins, losses) = score.unwrap_or_default();
    let outcome = Outcome::of(set.closed, wins, losses);
    let mut row = HistoryRow {
        series_id: set.series_id.clone(),
        started_at_ms: set.started_at_ms,
        score,
        outcome,
        live: !set.closed,
        games: set.games.len() as u32,
        unscored: (set.games.len() - scope.len()) as u32,
        lobby: None,
        lobby_kind: None,
        their_faces: Vec::new(),
        their_names: Vec::new(),
        their_ids: Vec::new(),
        my_faces: Vec::new(),
        duo_partner: None,
        swap: set.games.iter().any(|g| g.swap),
        line: set.games.iter().map(line_letter).collect(),
        tourneys: set.tourneys.clone(),
    };
    match scope.last() {
        Some((_, r)) => {
            row.lobby_kind = lobby_kind(r, !set.tourneys.is_empty());
            row.lobby = lobby_text(row.lobby_kind, lang);
            row.their_faces = team_faces(&r.them, None, lang);
            row.their_names = r.them.players.iter().map(|p| name_of(names, &p.puuid, lang)).collect();
            row.their_ids = r.them.players.iter().map(|p| p.puuid.to_lowercase()).collect();
            // Without a marked player, show the whole team rather than nothing.
            let me = r.me.players.iter().position(|p| p.is_self);
            row.my_faces = team_faces(&r.me, me, lang);
            row.duo_partner = r
                .me
                .players
                .iter()
                .find(|p| p.is_duo_partner)
                .map(|p| name_of(names, &p.puuid, lang));
        }
        None => {
            if let Some(g) = set.games.last() {
                row.my_faces = pick_faces(&g.picks, roster, lang);
            }
        }
    }
    row
}

/// `w` or `l` for a game with a readable record, `n` for any other.
fn line_letter(g: &GameFacts) -> char {
    match (&g.state, &g.record) {
        (SummaryState::Recorded, Some(r)) if r.won => 'w',
        (SummaryState::Recorded, Some(_)) => 'l',
        _ => 'n',
    }
}

fn tile_state(g: &GameFacts) -> TileState {
    match g.state {
        SummaryState::Recorded if g.record.is_some() => TileState::Recorded,
        // A recorded game whose record is missing cannot be shown.
        SummaryState::Recorded | SummaryState::Unreadable => TileState::Unreadable,
        SummaryState::LogOnly => TileState::LogOnly,
        SummaryState::Pending => TileState::Pending,
        SummaryState::None if g.ended => TileState::Pending,
        SummaryState::None => TileState::Running,
    }
}

fn tile(g: &GameFacts, roster: &Roster, lang: Lang) -> Tile {
    let state = tile_state(g);
    let mut t = Tile {
        label: game_label(&[g.idx], lang),
        state,
        won: None,
        rounds: None,
        swap: g.swap,
        my_faces: Vec::new(),
        their_faces: Vec::new(),
    };
    match (&g.record, state) {
        (Some(r), TileState::Recorded) => {
            t.won = Some(r.won);
            t.rounds = Some(format!("{}-{}", r.me.rounds_won, r.them.rounds_won));
            t.my_faces = team_faces(&r.me, r.me.players.iter().position(|p| p.is_self), lang);
            t.their_faces = team_faces(&r.them, None, lang);
        }
        _ => t.my_faces = pick_faces(&g.picks, roster, lang),
    }
    t
}

fn note_for(state: TileState, lang: Lang) -> Option<String> {
    let word = match state {
        TileState::Recorded => return None,
        TileState::Pending => ViewWord::TilePending,
        TileState::LogOnly => ViewWord::TileLogOnly,
        TileState::Unreadable => ViewWord::TileUnreadable,
        TileState::Running => ViewWord::TileRunning,
    };
    Some(view_word(word, lang).into())
}

/// The position of each match-up's first game. A game without stats never starts one, as a board needs a game that
/// counts, but one whose record no longer reads keeps its `swap`: the next game with stats starts it then.
fn match_up_starts(games: &[GameFacts]) -> Vec<usize> {
    let mut starts = vec![0];
    let (mut any_before, mut changed) = (false, false);
    for (i, game) in games.iter().enumerate() {
        changed |= game.swap;
        if with_record(game).is_some() {
            if any_before && changed {
                starts.push(i);
            }
            (any_before, changed) = (true, false);
        }
    }
    starts
}

fn match_ups(games: &[GameFacts], marked: bool, names: &Names, lang: Lang) -> Vec<MatchUp> {
    if games.len() < LONG_SET {
        return Vec::new();
    }
    let starts = match_up_starts(games);
    let ends = starts[1..].iter().copied().chain([games.len()]);
    let of = |(&start, end): (&usize, usize)| MatchUp {
        from: start as u32 + 1,
        to: end as u32,
        board: (starts.len() > 1).then(|| board(&scored(&games[start..end]), true, games.len(), marked, names, lang)),
    };
    starts.iter().zip(ends).map(of).collect()
}

pub fn set_detail(set: &SetFacts, names: &Names, roster: &Roster, lang: Lang) -> SetDetail {
    let tiles: Vec<Tile> = set.games.iter().map(|g| tile(g, roster, lang)).collect();
    let (scope, marked) = (scored(&set.games), !set.tourneys.is_empty());
    let mut boards: Vec<Option<Board>> = Vec::with_capacity(set.games.len() + 1);
    let mut notes: Vec<Option<String>> = Vec::with_capacity(set.games.len() + 1);
    if scope.is_empty() {
        boards.push(None);
        notes.push(Some(view_word(ViewWord::NoStatsYet, lang).into()));
    } else {
        boards.push(Some(board(&scope, true, set.games.len(), marked, names, lang)));
        notes.push(None);
    }
    for (g, t) in set.games.iter().zip(&tiles) {
        match (&g.record, t.state) {
            (Some(r), TileState::Recorded) => {
                boards.push(Some(board(&[(g, r)], false, set.games.len(), marked, names, lang)));
                notes.push(None);
            }
            _ => {
                boards.push(None);
                notes.push(note_for(t.state, lang));
            }
        }
    }
    SetDetail {
        account: String::new(),
        series_id: set.series_id.clone(),
        started_at_ms: set.started_at_ms,
        live: !set.closed,
        tiles,
        boards,
        notes,
        match_ups: match_ups(&set.games, marked, names, lang),
        tourneys: set.tourneys.clone(),
        merge_before: None,
        merge_after: None,
        played_as: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{Card, Lead};
    use journal_core::derive::swaps;
    use journal_core::ids::{GameId, Guid, SeriesId};
    use journal_core::summary::{normalize_summary, ChampRecord, PlayerRecord, Stats};
    use std::collections::BTreeMap;

    const FIXTURE_SELF: &str = "00000000-0000-5000-8000-000000000001";

    fn load_sets() -> BTreeMap<String, Vec<GameRecord>> {
        let dir = format!("{}/../../fixtures/summaries", env!("CARGO_MANIFEST_DIR"));
        let roster = Roster::bundled();
        let mut sets: BTreeMap<String, Vec<GameRecord>> = BTreeMap::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let g = normalize_summary(&text, FIXTURE_SELF, &roster).unwrap();
            sets.entry(g.series.0.clone()).or_default().push(g);
        }
        for games in sets.values_mut() {
            games.sort_by(|a, b| a.started_at.cmp(&b.started_at));
        }
        sets
    }

    fn fixture_set(prefix: &str) -> SetFacts {
        let sets = load_sets();
        let mut found = sets.iter().filter(|(id, _)| id.starts_with(prefix));
        let (id, games) = found.next().unwrap_or_else(|| panic!("no series {prefix}"));
        assert!(found.next().is_none(), "prefix {prefix} is ambiguous");
        let swap = swaps(games);
        SetFacts {
            series_id: id.clone(),
            started_at_ms: 1_000,
            closed: true,
            games: games
                .iter()
                .enumerate()
                .map(|(i, r)| recorded(i as u32 + 1, swap[i], r.clone()))
                .collect(),
            tourneys: vec![],
        }
    }

    fn recorded(idx: u32, swap: bool, record: GameRecord) -> GameFacts {
        GameFacts {
            idx,
            state: SummaryState::Recorded,
            ended: true,
            swap,
            picks: Picks::default(),
            record: Some(record),
        }
    }

    fn unrecorded(idx: u32, state: SummaryState, ended: bool, picks: Picks) -> GameFacts {
        GameFacts { idx, state, ended, swap: false, picks, record: None }
    }

    fn open_set(games: Vec<GameFacts>) -> SetFacts {
        SetFacts { series_id: "set".into(), started_at_ms: 7, closed: true, games, tourneys: vec![] }
    }

    fn named(slug: &str) -> Named {
        Named::Known { slug: slug.into(), name: slug.to_uppercase() }
    }

    fn champ(slug: &str, player: usize, damage: u32, combo: u32, seconds: u32) -> ChampRecord {
        ChampRecord {
            champ: named(slug),
            player,
            seconds,
            stats: Stats { damage, clean_hits: 1, punish_hits: 0, max_combo: combo, throws: 0, blocked: 0, saves: 0 },
            special: vec![],
        }
    }

    fn player(id: &str, is_self: bool, is_duo_partner: bool) -> PlayerRecord {
        PlayerRecord { puuid: id.into(), is_self, is_duo_partner }
    }

    fn team(players: Vec<PlayerRecord>, champs: Vec<ChampRecord>) -> TeamRecord {
        TeamRecord { fuse: named("fuse"), rounds_won: 0, players, champs }
    }

    /// One game; a lone player per side unless `me`/`them` bring their own teams.
    fn synth(won: bool, me: TeamRecord, them: TeamRecord) -> GameRecord {
        GameRecord {
            game: GameId("g".into()),
            series: SeriesId("s".into()),
            started_at: String::new(),
            length_s: 100,
            lobby: Lobby::Casual,
            won,
            me,
            them,
        }
    }

    fn solo(champs: Vec<ChampRecord>) -> TeamRecord {
        team(vec![player("p", true, false)], champs)
    }

    fn rival(champs: Vec<ChampRecord>) -> TeamRecord {
        team(vec![player("r", false, false)], champs)
    }

    fn names() -> Names {
        Names::new()
    }

    fn whole(set: &SetFacts) -> Board {
        set_detail(set, &names(), &Roster::bundled(), Lang::En).boards[0].clone().unwrap()
    }

    #[test]
    fn the_line_has_one_letter_per_game_in_order() {
        let me = || solo(vec![champ("lux", 0, 1, 1, 1)]);
        let them = || rival(vec![champ("ahri", 0, 1, 1, 1)]);
        let set = open_set(vec![
            recorded(1, false, synth(true, me(), them())),
            recorded(2, false, synth(false, me(), them())),
            unrecorded(3, SummaryState::Pending, true, Picks::default()),
            unrecorded(4, SummaryState::LogOnly, true, Picks::default()),
        ]);
        assert_eq!(history_row(&set, &names(), &Roster::bundled(), Lang::En).line, "wlnn");
        // A recorded game whose record is missing has no known winner.
        let mut broken = recorded(1, false, synth(true, me(), them()));
        broken.record = None;
        let set = open_set(vec![
            broken,
            unrecorded(2, SummaryState::Unreadable, true, Picks::default()),
            unrecorded(3, SummaryState::None, false, Picks::default()),
        ]);
        assert_eq!(history_row(&set, &names(), &Roster::bundled(), Lang::En).line, "nnn");
        assert_eq!(history_row(&open_set(vec![]), &names(), &Roster::bundled(), Lang::En).line, "");
    }

    #[test]
    fn jug_them_one_face_in_the_row_the_tile_and_the_board() {
        let juggernaut = Named::Known { slug: "juggernaut".into(), name: "Juggernaut".into() };
        let mut game = synth(
            true,
            solo(vec![champ("warwick", 0, 1, 1, 207), champ("sett", 0, 0, 0, 0)]),
            rival(vec![champ("lux", 0, 1, 1, 200), champ("thresh", 0, 0, 0, 0)]),
        );
        let slugs = |faces: &[Face]| faces.iter().map(|f| f.slug.clone()).collect::<Vec<_>>();
        let seen = |game: &GameRecord| {
            let set = open_set(vec![recorded(1, false, game.clone())]);
            let row = history_row(&set, &names(), &Roster::bundled(), Lang::En);
            let detail = set_detail(&set, &names(), &Roster::bundled(), Lang::En);
            let board = detail.boards[0].as_ref().unwrap();
            let cards = |side: &[crate::views::Card]| side.iter().map(|c| c.face.slug.clone()).collect::<Vec<_>>();
            [
                (slugs(&row.my_faces), slugs(&row.their_faces)),
                (slugs(&detail.tiles[0].my_faces), slugs(&detail.tiles[0].their_faces)),
                (slugs(&board.me[0].faces), slugs(&board.them[0].faces)),
                (cards(&board.left), cards(&board.right)),
            ]
        };
        assert!(seen(&game).iter().all(|(mine, theirs)| mine.len() == 2 && theirs.len() == 2));
        (game.me.fuse, game.them.fuse) = (juggernaut.clone(), juggernaut);
        for (mine, theirs) in seen(&game) {
            assert_eq!((mine, theirs), (vec!["warwick".to_string()], vec!["lux".to_string()]));
        }
    }

    #[test]
    fn jug_them_the_picks_of_a_running_game_follow_the_fuse_of_their_side() {
        use crate::testdata::roster_guid;
        let picks = |left: &str, right: &str| Picks {
            champions: [(Slot::LeftPoint, "warwick"), (Slot::LeftAssist, "sett"), (Slot::RightPoint, "lux"), (Slot::RightAssist, "thresh")]
                .map(|(slot, slug)| (slot, roster_guid("champions", slug)))
                .into(),
            modifiers: [(Slot::LeftPoint, left), (Slot::RightPoint, right)].map(|(slot, slug)| (slot, roster_guid("fuses", slug))).into(),
        };
        let shown = |left, right| pick_faces(&picks(left, right), &Roster::bundled(), Lang::En).into_iter().map(|f| f.slug).collect::<Vec<_>>();
        assert_eq!(shown("2x-assist", "freestyle"), ["warwick", "sett", "lux", "thresh"]);
        assert_eq!(shown("juggernaut", "freestyle"), ["warwick", "lux", "thresh"]);
        assert_eq!(shown("2x-assist", "juggernaut"), ["warwick", "sett", "lux"]);
    }

    #[test]
    fn the_six_captured_sets_have_their_scores() {
        let expected = [
            ("a77ea608", (5, 0), Outcome::Win),
            ("ed8451e9", (9, 13), Outcome::Loss),
            ("e248ef72", (2, 0), Outcome::Win),
            ("d64f49f6", (3, 1), Outcome::Win),
            ("04aa6bc5", (6, 5), Outcome::Win),
            ("38be9dd0", (8, 8), Outcome::Even),
        ];
        for (prefix, score, outcome) in expected {
            let row = history_row(&fixture_set(prefix), &names(), &Roster::bundled(), Lang::En);
            assert_eq!(row.score, Some(score), "{prefix} score");
            assert_eq!(row.outcome, outcome, "{prefix} outcome");
            assert_eq!(row.unscored, 0);
            assert!(!row.live);
        }
    }

    #[test]
    fn the_long_set_has_22_tiles_and_23_boards() {
        let set = fixture_set("ed8451e9");
        let roster = Roster::bundled();
        let detail = set_detail(&set, &names(), &roster, Lang::En);
        assert_eq!(detail.tiles.len(), 22);
        assert_eq!(detail.boards.len(), 23);
        assert!(detail.boards.iter().all(Option::is_some));
        let swapped: Vec<usize> = detail.tiles.iter().enumerate().filter(|(_, t)| t.swap).map(|(i, _)| i).collect();
        assert_eq!(swapped, vec![3]);
        assert_eq!(detail.boards[0].as_ref().unwrap().score, (9, 13));
        assert!(history_row(&set, &names(), &roster, Lang::En).swap);
        assert_eq!(detail.tiles[0].label, "G1");
        assert_eq!(detail.tiles[0].state, TileState::Recorded);
        assert!(detail.tiles[0].rounds.is_some() && detail.tiles[0].won.is_some());
    }

    /// `games` solo games won by the player, with a team change at each number of `swaps`.
    fn long_set(games: u32, swaps: &[u32]) -> SetFacts {
        let game = || synth(true, solo(vec![champ("lux", 0, 1, 1, 1)]), rival(vec![champ("ahri", 0, 1, 1, 1)]));
        open_set((1..=games).map(|idx| recorded(idx, swaps.contains(&idx), game())).collect())
    }

    fn match_ups_of(set: &SetFacts) -> Vec<MatchUp> {
        set_detail(set, &names(), &Roster::bundled(), Lang::En).match_ups
    }

    fn spans(set: &SetFacts) -> Vec<(u32, u32)> {
        match_ups_of(set).iter().map(|m| (m.from, m.to)).collect()
    }

    /// The game keeps its `swap` and has no stats.
    fn without_stats(set: &mut SetFacts, idx: usize, state: SummaryState) {
        let game = &mut set.games[idx - 1];
        (game.state, game.record) = (state, None);
    }

    #[test]
    fn long_cut_a_team_change_starts_a_match_up() {
        assert_eq!(spans(&fixture_set("ed8451e9")), [(1, 3), (4, 22)]);
        assert_eq!(spans(&long_set(12, &[2, 3, 12])), [(1, 1), (2, 2), (3, 11), (12, 12)]);
    }

    #[test]
    fn long_cut_a_game_without_stats_stays_in_the_match_up_before_it() {
        let mut set = long_set(12, &[5]);
        without_stats(&mut set, 4, SummaryState::Pending);
        assert_eq!(spans(&set), [(1, 4), (5, 12)]);
        without_stats(&mut set, 5, SummaryState::Unreadable);
        assert_eq!(spans(&set), [(1, 5), (6, 12)], "LONG-cut: the change the unread game carries goes to the next one");
        let mut recorded_only = long_set(12, &[5]);
        recorded_only.games[4].record = None;
        assert_eq!(spans(&recorded_only), [(1, 5), (6, 12)], "LONG-cut: recorded, and its record is missing");
    }

    #[test]
    fn long_cut_no_match_up_is_without_a_game_that_counts() {
        let mut first_unread = long_set(13, &[2]);
        without_stats(&mut first_unread, 1, SummaryState::LogOnly);
        assert_eq!(spans(&first_unread), [(1, 13)]);
        let mut last_unread = long_set(13, &[13]);
        without_stats(&mut last_unread, 13, SummaryState::Unreadable);
        assert_eq!(spans(&last_unread), [(1, 13)]);
        let mut none = long_set(12, &[3]);
        (1..=12).for_each(|idx| without_stats(&mut none, idx, SummaryState::LogOnly));
        assert_eq!(match_ups_of(&none), [MatchUp { from: 1, to: 12, board: None }]);
    }

    #[test]
    fn long_short_twelve_games_have_match_ups_the_one_being_played_counted_and_eleven_none() {
        let short = long_set(11, &[5]);
        assert_eq!(spans(&short), []);
        let said = serde_json::to_string(&set_detail(&short, &names(), &Roster::bundled(), Lang::En)).unwrap();
        assert!(!said.contains("matchUps"), "LONG-short: an answer about a short set is as it was");
        let mut playing = long_set(11, &[5]);
        playing.games.push(unrecorded(12, SummaryState::None, false, Picks::default()));
        assert_eq!(spans(&playing), [(1, 4), (5, 12)], "LONG-short: twelve games");
    }

    #[test]
    fn long_board_a_match_up_counts_its_own_games_only() {
        let set = fixture_set("ed8451e9");
        let boards: Vec<Board> = match_ups_of(&set).into_iter().map(|m| m.board.unwrap()).collect();
        let whole = whole(&set);
        assert_eq!(boards.iter().map(|b| b.score.0 + b.score.1).collect::<Vec<_>>(), [3, 19], "LONG-board: the games of each");
        let sum = |of: fn(&Board) -> u32| boards.iter().map(of).sum::<u32>();
        assert_eq!((sum(|b| b.score.0), sum(|b| b.score.1)), whole.score);
        assert_eq!((sum(|b| b.rows[4].mine.parse().unwrap()), sum(|b| b.rows[4].theirs.parse().unwrap())),
            (whole.rows[4].mine.parse().unwrap(), whole.rows[4].theirs.parse().unwrap()));
        assert!(boards[1].meta.ends_with("19 games"), "{}", boards[1].meta);
        assert!(boards.iter().all(|b| b.left.len() == 2 && b.right.len() == 2 && b.left.iter().chain(&b.right).all(|c| c.games.is_none())));
    }

    #[test]
    fn long_one_a_long_set_without_a_change_is_one_match_up_and_has_no_board() {
        assert_eq!(match_ups_of(&fixture_set("38be9dd0")), [MatchUp { from: 1, to: 16, board: None }]);
    }

    #[test]
    fn a_one_game_board_adds_up_to_the_record() {
        let sets = load_sets();
        let (series, pos, record) = sets
            .iter()
            .find_map(|(id, games)| {
                let pos = games.iter().position(|g| g.game.0.starts_with("aac8a886"))?;
                Some((id.clone(), pos, games[pos].clone()))
            })
            .expect("fixture game aac8a886");
        let set = fixture_set(&series[..8]);
        let detail = set_detail(&set, &names(), &Roster::bundled(), Lang::En);
        let b = detail.boards[pos + 1].clone().unwrap();
        let sum = |f: fn(&ChampRecord) -> u32, team: &TeamRecord| team.champs.iter().map(f).sum::<u32>();
        let k = |v: u32| format!("{:.1}k", v as f64 / 1000.0);
        let clock = |v: u32| format!("{}:{:02}", v / 60, v % 60);
        let best = |team: &TeamRecord| team.champs.iter().map(|c| c.stats.max_combo).max().unwrap();
        for (team, pick) in [(&record.me, 0), (&record.them, 1)] {
            let shown = |row: usize| if pick == 0 { b.rows[row].mine.clone() } else { b.rows[row].theirs.clone() };
            assert_eq!(shown(0), k(sum(|c| c.stats.damage, team)));
            assert_eq!(shown(1), sum(|c| c.stats.clean_hits, team).to_string());
            assert_eq!(shown(2), sum(|c| c.stats.punish_hits, team).to_string());
            assert_eq!(shown(3), format!("{}+", best(team)));
            assert_eq!(shown(4), sum(|c| c.stats.throws, team).to_string());
            assert_eq!(shown(5), sum(|c| c.stats.blocked, team).to_string());
            assert_eq!(shown(6), sum(|c| c.stats.saves, team).to_string());
            assert_eq!(shown(7), clock(sum(|c| c.seconds, team)));
        }
        assert_eq!(b.score, (record.me.rounds_won, record.them.rounds_won));
        assert!(b.meta.starts_with(&format!("Game {} of {} · {}", pos + 1, set.games.len(), clock(record.length_s))));
        assert!(b.left.iter().chain(&b.right).all(|c| c.games.is_none()));
    }

    #[test]
    fn the_set_board_marks_champions_not_in_every_game() {
        let board = whole(&fixture_set("ed8451e9"));
        let labels: Vec<Option<&str>> = board.right.iter().map(|c| c.games.as_deref()).collect();
        assert_eq!(board.right.len(), 4);
        assert_eq!(labels, vec![Some("G1-3"), Some("G1-3"), Some("G4-22"), Some("G4-22")]);
        assert!(board.left.iter().all(|c| c.games.is_none()));
    }

    #[test]
    fn game_labels_join_runs_and_keep_gaps() {
        let games: Vec<GameFacts> = (1..=8u32)
            .map(|i| {
                let mut theirs = vec![champ("steady", 0, 10, 1, 1)];
                if [2, 5, 6, 7].contains(&i) {
                    theirs.push(champ("gappy", 0, 10, 1, 1));
                }
                if i <= 2 {
                    theirs.push(champ("early", 0, 10, 1, 1));
                }
                recorded(i, false, synth(true, solo(vec![champ("mine", 0, 10, 1, 1)]), rival(theirs)))
            })
            .collect();
        let board = whole(&open_set(games));
        let label = |slug: &str| -> Option<String> {
            board.right.iter().find(|c| c.face.slug == slug).unwrap().games.clone()
        };
        assert_eq!(label("steady"), None);
        assert_eq!(label("gappy").as_deref(), Some("G2 G5-7"));
        assert_eq!(label("early").as_deref(), Some("G1-2"));
    }

    fn best_flags(card: &Card) -> Vec<bool> {
        card.cells.iter().map(|c| c.best).collect()
    }

    #[test]
    fn best_needs_two_cards_and_a_single_leader() {
        let with = |theirs: Vec<ChampRecord>| {
            let b = whole(&open_set(vec![recorded(1, false, synth(true, solo(vec![champ("m", 0, 5, 1, 1)]), rival(theirs)))]));
            b.right
        };
        let one = with(vec![champ("a", 0, 900, 8, 50)]);
        assert!(best_flags(&one[0]).iter().all(|b| !b));
        let tie = with(vec![champ("a", 0, 900, 8, 50), champ("b", 0, 900, 8, 50)]);
        assert!(tie.iter().all(|c| best_flags(c).iter().all(|b| !b)));
        let two = with(vec![champ("a", 0, 900, 8, 50), champ("b", 0, 300, 13, 50)]);
        // damage: a leads; combo: b leads; clean hits and seconds tie.
        assert!(two[0].cells[0].best && !two[1].cells[0].best);
        assert!(!two[0].cells[3].best && two[1].cells[3].best);
        assert!(!two[0].cells[1].best && !two[1].cells[1].best);
        assert!(!two[0].cells[6].best && !two[1].cells[6].best);
    }

    #[test]
    fn our_point_champion_sits_next_to_the_totals() {
        let record = synth(
            true,
            solo(vec![champ("point", 0, 10, 1, 1), champ("assist", 0, 20, 1, 1)]),
            rival(vec![champ("x", 0, 10, 1, 1), champ("y", 0, 20, 1, 1)]),
        );
        let b = whole(&open_set(vec![recorded(1, false, record)]));
        let slugs = |cards: &[Card]| cards.iter().map(|c| c.face.slug.clone()).collect::<Vec<_>>();
        assert_eq!(slugs(&b.left), ["assist", "point"]);
        assert_eq!(slugs(&b.right), ["x", "y"]);
    }

    #[test]
    fn a_set_without_any_summary_still_has_a_row_and_tiles() {
        let roster = Roster::bundled();
        let lux = roster
            .champion(&Guid::parse("311b6725-50b8-468b-b40e-9a33f25323af").unwrap());
        let Named::Known { slug, .. } = &lux else { panic!("lux is in the roster") };
        let mut picks = Picks::default();
        picks.champions.insert(journal_core::log::Slot::LeftPoint, Guid::parse("311b6725-50b8-468b-b40e-9a33f25323af").unwrap());
        let set = open_set(vec![
            unrecorded(1, SummaryState::Pending, true, picks.clone()),
            unrecorded(2, SummaryState::Pending, true, picks),
        ]);
        let row = history_row(&set, &names(), &roster, Lang::En);
        assert_eq!((row.score, row.outcome, row.unscored, row.games), (None, Outcome::None, 2, 2));
        assert_eq!(row.my_faces.len(), 1);
        assert_eq!(&row.my_faces[0].slug, slug);
        assert!(row.their_faces.is_empty() && row.their_names.is_empty());
        let detail = set_detail(&set, &names(), &roster, Lang::En);
        assert_eq!(detail.tiles.len(), 2);
        assert!(detail.tiles.iter().all(|t| t.state == TileState::Pending && t.my_faces.len() == 1));
        assert_eq!(detail.boards, vec![None, None, None]);
        assert_eq!(detail.notes[0].as_deref(), Some("No stats yet for this set."));
        assert_eq!(detail.notes[1].as_deref(), Some("Stats are still downloading."));
    }

    #[test]
    fn gvs_tile_each_unshown_game_says_why() {
        let set = open_set(vec![
            unrecorded(1, SummaryState::LogOnly, true, Picks::default()),
            unrecorded(2, SummaryState::Unreadable, true, Picks::default()),
            unrecorded(3, SummaryState::None, false, Picks::default()),
        ]);
        let d = set_detail(&set, &names(), &Roster::bundled(), Lang::En);
        let states: Vec<TileState> = d.tiles.iter().map(|t| t.state).collect();
        assert_eq!(states, [TileState::LogOnly, TileState::Unreadable, TileState::Running]);
        assert_eq!(d.notes[1].as_deref(), Some("No stats for this game: they couldn't be downloaded."), "GVS-tile: the log-only tile text");
        assert_eq!(d.notes[2].as_deref(), Some("This game's summary could not be read."));
        assert_eq!(d.notes[3].as_deref(), Some("This game is being played."));
    }

    #[test]
    fn an_unknown_champion_is_shown_not_dropped() {
        let mut record = synth(
            true,
            solo(vec![champ("known", 0, 1000, 1, 1), champ("other", 0, 500, 1, 1)]),
            rival(vec![champ("x", 0, 10, 1, 1)]),
        );
        record.me.champs[1].champ = Named::Unknown(Guid::parse("ffffffffffffffffffffffffffffffff").unwrap());
        let b = whole(&open_set(vec![recorded(1, false, record)]));
        assert_eq!(b.left.len(), 2);
        let unknown = b.left.iter().find(|c| c.face.slug == "unknown").unwrap();
        assert_eq!(unknown.face.name, "Unknown fighter");
        assert_eq!(b.rows[0].mine, "1.5k");
    }

    #[test]
    fn lbl_named_every_key_seen_in_real_data_has_a_name() {
        let mut seen = std::collections::BTreeSet::new();
        for games in load_sets().values() {
            for g in games {
                for c in g.me.champs.iter().chain(&g.them.champs) {
                    seen.extend(c.special.iter().map(|(k, _)| k.clone()));
                }
            }
        }
        assert!(seen.len() >= 21, "the fixtures carry the character stats: {seen:?}");
        let unnamed: Vec<&String> = seen.iter().filter(|k| super::super::words::special_label(k, Lang::En).is_none()).collect();
        assert!(unnamed.is_empty(), "stats seen in real data with no name: {unnamed:?}");
    }

    #[test]
    fn lbl_hidden_an_unnamed_key_is_absent_from_the_board() {
        let mut akali = champ("akali", 0, 1000, 5, 60);
        akali.special = vec![("kunaihits".into(), 4), ("madeupkey".into(), 9)];
        let b = whole(&open_set(vec![recorded(1, false, synth(true, solo(vec![akali]), rival(vec![champ("lux", 0, 500, 3, 60)])))]));
        let card = b.left.iter().chain(&b.right).find(|c| c.face.slug == "akali").unwrap();
        assert_eq!(card.special, [("Kunai hits".to_string(), "4".to_string())]);
    }

    #[test]
    fn an_open_set_is_marked_live() {
        let mut set = fixture_set("e248ef72");
        set.closed = false;
        let row = history_row(&set, &names(), &Roster::bundled(), Lang::En);
        assert!(row.live);
        assert_eq!(row.outcome, Outcome::Open);
        assert!(set_detail(&set, &names(), &Roster::bundled(), Lang::En).live);
    }

    #[test]
    fn names_fall_back_to_unknown_and_duos_are_tagged() {
        let me = team(
            vec![player("me", true, false), player("partner", false, true)],
            vec![champ("a", 0, 10, 1, 1), champ("b", 1, 20, 1, 1)],
        );
        let them = team(
            vec![player("r1", false, false), player("r2", false, false)],
            vec![champ("x", 0, 10, 1, 1), champ("y", 1, 20, 1, 1)],
        );
        let set = open_set(vec![recorded(1, false, synth(true, me, them))]);
        let mut known = Names::new();
        known.insert("me".into(), "Owner".into());
        known.insert("partner".into(), "Buddy".into());
        known.insert("r1".into(), "Rival".into());
        let roster = Roster::bundled();
        let row = history_row(&set, &known, &roster, Lang::En);
        assert_eq!(row.duo_partner.as_deref(), Some("Buddy"));
        assert_eq!(row.their_names, ["Rival", "Unknown"]);
        assert_eq!(row.my_faces.iter().map(|f| f.slug.as_str()).collect::<Vec<_>>(), ["a"]);
        let b = set_detail(&set, &known, &roster, Lang::En).boards[0].clone().unwrap();
        assert_eq!((b.my_total_label.as_str(), b.their_total_label.as_str()), ("TEAM", "TEAM"));
        let owners: Vec<Option<&str>> = b.left.iter().map(|c| c.player.as_deref()).collect();
        assert_eq!(owners, [Some("Buddy"), Some("Owner")]);
        let theirs: Vec<Option<&str>> = b.right.iter().map(|c| c.player.as_deref()).collect();
        assert_eq!(theirs, [Some("Rival"), Some("Unknown")]);
        assert_eq!(b.me[0].fuse.as_deref(), Some("FUSE"));
        assert_eq!(b.me[1].fuse, None);
        assert_eq!(b.me[1].name, "Buddy");
    }

    #[test]
    fn rows_and_headers_carry_the_opposing_ids_only() {
        let me = team(
            vec![player("Me", true, false), player("Partner", false, true)],
            vec![champ("a", 0, 10, 1, 1), champ("b", 1, 20, 1, 1)],
        );
        let them = team(
            vec![player("R1AB", false, false), player("r2cd", false, false)],
            vec![champ("x", 0, 10, 1, 1), champ("y", 1, 20, 1, 1)],
        );
        let set = open_set(vec![recorded(1, false, synth(true, me, them))]);
        let roster = Roster::bundled();
        let row = history_row(&set, &names(), &roster, Lang::En);
        assert_eq!(row.their_ids, ["r1ab", "r2cd"]);
        assert_eq!(row.their_ids.len(), row.their_names.len());
        let b = set_detail(&set, &names(), &roster, Lang::En).boards[0].clone().unwrap();
        assert_eq!(b.them.iter().map(|p| p.id.as_deref()).collect::<Vec<_>>(), [Some("r1ab"), Some("r2cd")]);
        assert!(b.me.iter().all(|p| p.id.is_none()), "never the owner or the partner");
        // No record yet: no names, no ids.
        let none = open_set(vec![]);
        assert!(history_row(&none, &names(), &roster, Lang::En).their_ids.is_empty());
    }

    #[test]
    fn an_enemy_duo_does_not_set_a_partner_and_solos_say_total() {
        let them = team(
            vec![player("r1", false, true), player("r2", false, false)],
            vec![champ("x", 0, 10, 1, 1)],
        );
        let set = open_set(vec![recorded(1, false, synth(true, solo(vec![champ("a", 0, 1, 1, 1)]), them))]);
        let roster = Roster::bundled();
        assert_eq!(history_row(&set, &names(), &roster, Lang::En).duo_partner, None);
        let b = whole(&set);
        assert_eq!((b.my_total_label.as_str(), b.their_total_label.as_str()), ("TOTAL", "TEAM"));
        assert!(b.left[0].player.is_none());
    }

    #[test]
    fn leads_follow_the_higher_total_and_equal_is_none() {
        let record = synth(
            true,
            solo(vec![champ("a", 0, 900, 21, 60)]),
            rival(vec![champ("x", 0, 400, 13, 60)]),
        );
        let b = whole(&open_set(vec![recorded(1, false, record)]));
        let lead = |label: &str| b.rows.iter().find(|r| r.label == label).unwrap().lead;
        assert_eq!(lead("Damage"), Lead::Me);
        assert_eq!(lead("Time active"), Lead::None);
        assert_eq!(b.rows[0].theirs, "0.4k");
        assert_eq!(b.rows[3].mine, "21+");
        let labels: Vec<&str> = b.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Damage", "Hits", "Punishes", "Best combo", "Throws", "Blocks", "Dyn. saves", "Time active"]);
    }

    /// BLK-board: Blocks is row 5, each side's champions summed, led like every row; best combo and the clock keep their rows.
    #[test]
    fn blk_board_blocks_row_sums_each_side() {
        let mut a = champ("a", 0, 900, 21, 70);
        a.stats.blocked = 19;
        a.stats.saves = 2;
        let mut b = champ("b", 0, 500, 8, 65);
        b.stats.blocked = 7;
        let mut x = champ("x", 0, 400, 13, 60);
        x.stats.blocked = 7;
        let mut y = champ("y", 0, 300, 5, 75);
        y.stats.blocked = 13;
        let record = synth(true, solo(vec![a, b]), rival(vec![x, y]));
        let board = whole(&open_set(vec![recorded(1, false, record)]));
        let row = &board.rows[5];
        assert_eq!((row.label.as_str(), row.mine.as_str(), row.theirs.as_str(), row.lead), ("Blocks", "26", "20", Lead::Me));
        assert_eq!((board.rows[3].mine.as_str(), board.rows[3].theirs.as_str()), ("21+", "13+"));
        assert_eq!((board.rows[6].mine.as_str(), board.rows[7].mine.as_str()), ("2", "2:15"));
    }

    #[test]
    fn set_detail_matches_its_snapshot() {
        let set = fixture_set("e248ef72");
        let sets = load_sets();
        let games = sets.iter().find(|(id, _)| id.starts_with("e248ef72")).unwrap().1;
        let mut known = Names::new();
        known.insert(games[0].them.players[0].puuid.clone(), "Rival One".into());
        let detail = set_detail(&set, &known, &Roster::bundled(), Lang::En);
        insta::with_settings!({ snapshot_path => "../../tests/snapshots" }, {
            insta::assert_yaml_snapshot!(detail);
        });
    }
}
