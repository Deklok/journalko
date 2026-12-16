//! The words the Rust side builds, in both languages the app speaks.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    Es,
}

impl Lang {
    /// The `state.db` setting that holds the chosen language.
    pub const SETTING_KEY: &'static str = "language";

    /// The stored form back to a language; anything but `en` or `es` is none.
    pub fn parse(stored: &str) -> Option<Lang> {
        match stored {
            "en" => Some(Lang::En),
            "es" => Some(Lang::Es),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
        }
    }
}

/// A fixed word or phrase the Rust side shows. Phrases with a value end where the value goes (`InstallUpdate` + ` 1.2.3`), so the caller adds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    Watching,
    GameRunning,
    Fetching,
    /// Before the status in the tray: `Status: Watching`.
    StatusLine,
    /// Before a problem's reason: `Problem: can't write to disk`.
    Problem,
    OpenApp,
    ReportBugItem,
    RebuildJournal,
    StartWithWindows,
    CheckDaily,
    AboutItem,
    Quit,
    CheckForUpdates,
    CheckingForUpdates,
    InstallUpdate,
    UpdatingTo,
    ProblemGameLog,
    ProblemDisk,
    ProblemTracking,
    ProblemDatabase,
    ProblemRestarting,
    TroubleUnreadable,
    /// Followed by ` ({code})`.
    TroubleRejected,
    TroubleRegion,
}

pub fn word(word: Word, lang: Lang) -> &'static str {
    use Word::*;
    match (word, lang) {
        (Watching, Lang::En) => "Watching",
        (Watching, Lang::Es) => "Esperando",
        (GameRunning, Lang::En) => "Game running",
        (GameRunning, Lang::Es) => "Partida en curso",
        (Fetching, Lang::En) => "Fetching results",
        (Fetching, Lang::Es) => "Bajando resultados",
        (StatusLine, Lang::En) => "Status:",
        (StatusLine, Lang::Es) => "Estado:",
        (Problem, Lang::En) => "Problem:",
        (Problem, Lang::Es) => "Problema:",
        (OpenApp, Lang::En) => "Open JournalKO",
        (OpenApp, Lang::Es) => "Abrir JournalKO",
        (ReportBugItem, Lang::En) => "Report a bug\u{2026}",
        (ReportBugItem, Lang::Es) => "Reportar un error\u{2026}",
        (RebuildJournal, Lang::En) => "Rebuild journal",
        (RebuildJournal, Lang::Es) => "Reconstruir diario",
        (StartWithWindows, Lang::En) => "Start with Windows",
        (StartWithWindows, Lang::Es) => "Iniciar con Windows",
        (CheckDaily, Lang::En) => "Check for updates daily",
        (CheckDaily, Lang::Es) => "Buscar actualizaciones a diario",
        (AboutItem, Lang::En) => "About JournalKO",
        (AboutItem, Lang::Es) => "Acerca de JournalKO",
        (Quit, Lang::En) => "Quit",
        (Quit, Lang::Es) => "Salir",
        (CheckForUpdates, Lang::En) => "Check for updates",
        (CheckForUpdates, Lang::Es) => "Buscar actualizaciones",
        (CheckingForUpdates, Lang::En) => "Checking for updates...",
        (CheckingForUpdates, Lang::Es) => "Buscando actualizaciones...",
        (InstallUpdate, Lang::En) => "Install update",
        (InstallUpdate, Lang::Es) => "Instalar actualización",
        (UpdatingTo, Lang::En) => "Updating to",
        (UpdatingTo, Lang::Es) => "Actualizando a",
        (ProblemGameLog, Lang::En) => "can't read the game log",
        (ProblemGameLog, Lang::Es) => "no se puede leer el log del juego",
        (ProblemDisk, Lang::En) => "can't write to disk",
        (ProblemDisk, Lang::Es) => "no se puede escribir en el disco",
        (ProblemTracking, Lang::En) => "tracking may be broken",
        (ProblemTracking, Lang::Es) => "el registro podría estar fallando",
        (ProblemDatabase, Lang::En) => "database problem",
        (ProblemDatabase, Lang::Es) => "problema con la base de datos",
        (ProblemRestarting, Lang::En) => "watcher restarting",
        (ProblemRestarting, Lang::Es) => "reiniciando el registro",
        (TroubleUnreadable, Lang::En) => "a game's summary couldn't be read",
        (TroubleUnreadable, Lang::Es) => "no se pudo leer el resumen de una partida",
        (TroubleRejected, Lang::En) => "Riot's service refused a game's stats",
        (TroubleRejected, Lang::Es) => "el servicio de Riot rechazó las stats de una partida",
        (TroubleRegion, Lang::En) => "Riot's service has no stats for your region",
        (TroubleRegion, Lang::Es) => "el servicio de Riot no tiene stats para tu región",
    }
}

/// The fixed words of the views. Like `Word`, but for what the journal's screens show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewWord {
    /// Before a game's number on a tile or a card: `G1`, `G1-3`.
    GameLetter,
    TeamLabel,
    TotalLabel,
    UnknownFighter,
    UnknownFuse,
    Unknown,
    DeletedPlayer,
    Casual,
    Private,
    Tournament,
    NoStatsYet,
    TilePending,
    TileLogOnly,
    TileUnreadable,
    TileRunning,
    NoGamesRecorded,
}

pub fn view_word(word: ViewWord, lang: Lang) -> &'static str {
    use ViewWord::*;
    match (word, lang) {
        (GameLetter, Lang::En) => "G",
        (GameLetter, Lang::Es) => "P",
        (TeamLabel, Lang::En) => "TEAM",
        (TeamLabel, Lang::Es) => "EQUIPO",
        (TotalLabel, _) => "TOTAL",
        (UnknownFighter, Lang::En) => "Unknown fighter",
        (UnknownFighter, Lang::Es) => "Luchador desconocido",
        (UnknownFuse, Lang::En) => "Unknown fuse",
        (UnknownFuse, Lang::Es) => "Fuse desconocido",
        (Unknown, Lang::En) => "Unknown",
        (Unknown, Lang::Es) => "Desconocido",
        (DeletedPlayer, Lang::En) => "Deleted player",
        (DeletedPlayer, Lang::Es) => "Jugador eliminado",
        (Casual, _) => "Casual",
        (Private, Lang::En) => "Private",
        (Private, Lang::Es) => "Privada",
        (Tournament, Lang::En) => "Tournament",
        (Tournament, Lang::Es) => "Torneo",
        (NoStatsYet, Lang::En) => "No stats yet for this set.",
        (NoStatsYet, Lang::Es) => "Aún no hay stats de este set.",
        (TilePending, Lang::En) => "Stats are still downloading.",
        (TilePending, Lang::Es) => "Las stats aún se están descargando.",
        (TileLogOnly, Lang::En) => "No stats for this game: they couldn't be downloaded.",
        (TileLogOnly, Lang::Es) => "Sin stats para esta partida: no se pudieron descargar.",
        (TileUnreadable, Lang::En) => "This game's summary could not be read.",
        (TileUnreadable, Lang::Es) => "No se pudo leer el resumen de esta partida.",
        (TileRunning, Lang::En) => "This game is being played.",
        (TileRunning, Lang::Es) => "Esta partida está en curso.",
        (NoGamesRecorded, Lang::En) => "No games recorded yet",
        (NoGamesRecorded, Lang::Es) => "Aún no hay partidas registradas",
    }
}

pub const STAT_ROWS: usize = 8;

/// The board's stat rows, in order: damage, hits, punishes, best combo, throws, blocks, saves, time active.
pub fn stat_labels(lang: Lang) -> [&'static str; STAT_ROWS] {
    match lang {
        Lang::En => ["Damage", "Hits", "Punishes", "Best combo", "Throws", "Blocks", "Dyn. saves", "Time active"],
        Lang::Es => ["Daño", "Golpes", "Castigos", "Mejor combo", "Agarres", "Bloqueos", "Dyn. saves", "Tiempo activo"],
    }
}

/// `3 games` / `3 partidas`; `count` is already written out (`1,234`).
pub fn games(n: u64, count: &str, lang: Lang) -> String {
    let word = match (lang, n == 1) {
        (Lang::En, true) => "game",
        (Lang::En, false) => "games",
        (Lang::Es, true) => "partida",
        (Lang::Es, false) => "partidas",
    };
    format!("{count} {word}")
}

pub fn sets(n: u64, count: &str) -> String {
    format!("{count} {}", if n == 1 { "set" } else { "sets" })
}

/// A one-game board's line: `Game 2 of 3 · 1:45`.
pub fn game_of(idx: u32, of: usize, clock: &str, lang: Lang) -> String {
    match lang {
        Lang::En => format!("Game {idx} of {of} · {clock}"),
        Lang::Es => format!("Partida {idx} de {of} · {clock}"),
    }
}

/// Home's main team card: `12 of your 148 games`.
pub fn share_of_games(games: &str, of: &str, lang: Lang) -> String {
    match lang {
        Lang::En => format!("{games} of your {of} games"),
        Lang::Es => format!("{games} de tus {of} partidas"),
    }
}

/// A character's share of the games: none played, or some.
pub fn played_in(games: Option<&str>, of: &str, lang: Lang) -> String {
    match (games, lang) {
        (None, Lang::En) => format!("Played in none of your {of} games"),
        (None, Lang::Es) => format!("En ninguna de tus {of} partidas"),
        (Some(games), Lang::En) => format!("Played in {games} of your {of} games"),
        (Some(games), Lang::Es) => format!("En {games} de tus {of} partidas"),
    }
}

/// The same over the games of one mode. `series` is the tournament series' name when the mode is one.
pub fn played_in_mode(games: Option<&str>, of: &str, mode: &str, series: &str, lang: Lang) -> String {
    let games = games.unwrap_or(if lang == Lang::En { "none" } else { "ninguna" });
    match (mode, lang) {
        ("casual", Lang::En) => format!("Played in {games} of your {of} casual games"),
        ("casual", Lang::Es) => format!("Jugado en {games} de tus {of} partidas casuales"),
        ("private", Lang::En) => format!("Played in {games} of your {of} private games"),
        ("private", Lang::Es) => format!("Jugado en {games} de tus {of} partidas privadas"),
        ("tournament", Lang::En) => format!("Played in {games} of your {of} tournament games"),
        ("tournament", Lang::Es) => format!("Jugado en {games} de tus {of} partidas de torneo"),
        (_, Lang::En) => format!("Played in {games} of your {of} games at {series}"),
        (_, Lang::Es) => format!("Jugado en {games} de tus {of} partidas en {series}"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LabNote {
    NotPlayedIn7Days,
    NotPlayedIn30Days,
    NeverPlayed,
    LabbedMore(f64),
    PlayedMore(f64),
    AboutTheSame,
}

pub fn lab_note(note: LabNote, lang: Lang) -> String {
    match (note, lang) {
        (LabNote::NotPlayedIn7Days, Lang::En) => "not taken into a match in 7 days".into(),
        (LabNote::NotPlayedIn7Days, Lang::Es) => "no lo llevas a partida hace 7 días".into(),
        (LabNote::NotPlayedIn30Days, Lang::En) => "not taken into a match in 30 days".into(),
        (LabNote::NotPlayedIn30Days, Lang::Es) => "no lo llevas a partida hace 30 días".into(),
        (LabNote::NeverPlayed, Lang::En) => "never taken into a match".into(),
        (LabNote::NeverPlayed, Lang::Es) => "nunca lo has llevado a partida".into(),
        (LabNote::LabbedMore(x), Lang::En) => format!("labbed {x:.1}× more than played"),
        (LabNote::LabbedMore(x), Lang::Es) => format!("lo labeas {x:.1}× más de lo que lo juegas"),
        (LabNote::PlayedMore(x), Lang::En) => format!("played {x:.1}× more than labbed"),
        (LabNote::PlayedMore(x), Lang::Es) => format!("lo juegas {x:.1}× más de lo que lo labeas"),
        (LabNote::AboutTheSame, Lang::En) => "labbed about as much as played".into(),
        (LabNote::AboutTheSame, Lang::Es) => "lo labeas más o menos lo mismo que lo juegas".into(),
    }
}

pub fn tracking_banner(n: i64, lang: Lang) -> String {
    match lang {
        Lang::En => format!("Tracking may be broken after the latest patch. {n} log lines were not understood in the last 7 days."),
        Lang::Es => format!("El registro podría estar fallando desde el último parche. {n} líneas del log no se entendieron en los últimos 7 días."),
    }
}

/// The readable name of a character's own stat, keyed by Riot's name with the character prefix
/// stripped. `None` for a stat with no name yet: the views leave it out, the report lists it.
pub fn special_label(key: &str, lang: Lang) -> Option<&'static str> {
    let (en, es) = match key {
        "hooksuccess" => ("Hooks landed", "Ganchos acertados"),
        "teleportsuccess" => ("Lantern teleports", "Teleports con linterna"),
        "rocketgrabsuccesses" => ("Rocket grabs", "Agarres con cohete"),
        "steamattackslanded" => ("Steam hits", "Golpes de vapor"),
        "cupcaketrapsuccess" => ("Trap catches", "Atrapados en trampa"),
        "bolacapturesuccess" => ("Bola catches", "Atrapados con bola"),
        "geysersuccess" => ("Geysers landed", "Géiseres acertados"),
        "minisparksuccess" => ("Mini sparks", "Mini chispas"),
        "bloodlustactivations" => ("Bloodlusts", "Sed de sangre (usos)"),
        "bloodlusthealing" => ("Bloodlust heal", "Curación de Sed de sangre"),
        "vaultfollowups" => ("Vault follow-ups", "Seguimientos tras salto"),
        "foxfirehits" => ("Fox-Fire hits", "Golpes de Fuego zorruno"),
        "spiritrushhits" => ("Spirit Rush hits", "Golpes de Ímpetu espiritual"),
        "damagewithfollowupnormals" => ("Follow-up damage", "Daño de seguimiento"),
        "kunaicleanhits" => ("Kunai clean hits", "Golpes limpios de kunai"),
        "kunaidamage" => ("Kunai damage", "Daño de kunai"),
        "kunaihits" => ("Kunai hits", "Golpes de kunai"),
        "smokespecialdamage" => ("Smoke damage", "Daño de humo"),
        "smokespecialuse" => ("Smokes used", "Humos usados"),
        "walljumps" => ("Wall jumps", "Saltos de pared"),
        "apprehendsuccess" => ("Apprehends", "Aprehensiones"),
        "bleedsuccess" => ("Bleeds applied", "Sangrados aplicados"),
        "opponentslows" => ("Slows applied", "Ralentizaciones"),
        "rewindhits" => ("Rewind hits", "Golpes de Rebobinar"),
        "tentaclesspawned" => ("Tentacles spawned", "Tentáculos invocados"),
        "tentaclefollowupdamagedealt" => ("Tentacle damage", "Daño de tentáculos"),
        "bulletdamagedealt" => ("Bullet damage", "Daño de balas"),
        "hitwithexplosion" => ("Explosion hits", "Golpes con explosión"),
        "daredevilimpulsedamagedealt" => ("Daredevil damage", "Daño temerario"),
        "stylegaugegradeincreases" => ("Style grade-ups", "Subidas de estilo"),
        "piercinglightsuccess" => ("Piercing Lights", "Luces perforantes"),
        "wraithactivations" => ("Wraiths raised", "Espectros alzados"),
        "hextechblastsuccess" => ("Hextech blasts", "Ráfagas hextech"),
        "vaultbreakersuccess" => ("Vault Breakers", "Rompebóvedas"),
        "hitwithcalmattack" => ("Calm hits", "Golpes en calma"),
        "windwalldamagedealt" => ("Wind Wall damage", "Daño de Muro de viento"),
        _ => return None,
    };
    Some(match lang {
        Lang::En => en,
        Lang::Es => es,
    })
}
