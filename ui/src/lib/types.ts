// What the app sends to the screens. Mirrors crates/store/src/views/mod.rs (camelCase).
// Every number arrives as display text: the UI never adds or formats. `SetTotal` is the exception: the demo counts it
// again when a bracket set is taken off.

export type Face = { slug: string; name: string };

export type Outcome = 'win' | 'loss' | 'even' | 'open' | 'none';
export type TileState = 'running' | 'pending' | 'recorded' | 'logonly' | 'unreadable';
export type Lead = 'me' | 'them' | 'none';

export type HistoryRow = {
  seriesId: string;
  startedAtMs: number;
  score: [number, number] | null;
  outcome: Outcome;
  live: boolean;
  games: number;
  unscored: number;
  lobby: string | null;
  // The lobby itself: what the UI decides by (the private icon), whatever the words.
  lobbyKind: LobbyKind | null;
  // The bracket sets it was, as they were reported. The web's only.
  tourneys?: SetTourney[];
  theirFaces: Face[];
  theirNames: string[];
  // Player ids of theirNames, same order, lower case.
  theirIds: string[];
  myFaces: Face[];
  duoPartner: string | null;
  swap: boolean;
  // One letter per game, in order: 'w' won, 'l' lost, 'n' no known winner.
  line: string;
};

// What the history list is narrowed to. Mirrors HistoryFilter in crates/store/src/views/mod.rs.
export type HistoryFilter = {
  opponent?: string;
  // One opponent by player id (replaces `opponent`).
  opponentId?: string;
  // The chip's label only; the Rust side ignores it.
  opponentName?: string;
  result?: 'win' | 'loss';
  // `casual`, `private`, `tournament` or `series:<key>`.
  lobby?: string;
  character?: string;
  // With `character`: only sets where the player played it.
  mine?: boolean;
};

// One account, as the top bar's picker shows it. Mirrors AccountRow in crates/store/src/views/account.rs.
export type AccountRow = {
  id: string;
  label: string;
  name: string | null;
  tag: string | null;
  lastPlayedMs: number;
};

// The top bar. Mirrors ShellView in crates/app/src/commands.rs. `player`, `sinceMs` and `sets` are
// those of `account`. With fewer than two `accounts` there is no picker.
export type ShellView = {
  player: string | null;
  sinceMs: number | null;
  sets: number;
  roster: Face[];
  // The tournament series there are sets of, the newest first.
  series?: SeriesName[];
  // Another number when the bracket sets are others; none without any.
  marks?: number;
  // The app can ask for bracket sets, and no start.gg profile is connected.
  startggToConnect: boolean;
  // The app's only: the web's is in its `Me`.
  startgg?: Startgg | null;
  status: string;
  // What the status is; the bar's dot reads this, never the words.
  statusKind: 'watching' | 'gameRunning' | 'fetching' | 'problem';
  firstStartNotice: boolean;
  // Games the linked account gave that the player was not told of yet; 0 while they are too few to tell.
  pastGames: number;
  account: string;
  accounts: AccountRow[];
  canFeedback: boolean;
  // `id` names the reason whatever the language; the strip's × sends it back.
  trouble: { id: string; text: string } | null;
  // A newer version waiting to be installed, for the strip under the trouble strip; null during a
  // game, for a day after its ×, and while none waits. `notes` is already in the app's language.
  update: { version: string; notes: string | null; installing: boolean } | null;
};

// A connected start.gg profile, and what was found with it. Mirrors Shown in crates/store/src/marks.rs. `profile`: its
// address, with no `https://`. `unknown`: not connected, start.gg has no such profile.
// `shared`: the web's only, a linked app has this connection too.
export type Startgg = { profile: string; sets: number; tourneys: number; looking: boolean; trouble: boolean; unknown?: boolean; shared?: boolean };

// Mirrors StartggInfo in crates/app/src/startgg.rs. `canConnect`: this copy has somewhere to ask.
// `shared`: the web account has the same connection.
export type StartggInfo = { canConnect: boolean; startgg: Startgg | null; shared: boolean };

export type Banner = { text: string };

// What About shows. `checking`: a check is out, the button waits. `found`: a version on offer or
// being installed. `lastResult`: how the last check ended, `none` since a check started.
export type AboutInfo = {
  version: string;
  canUpdate: boolean;
  checking: boolean;
  lastResult: 'none' | 'newest' | 'failed';
  found: string | null;
};

// The link to a web account. Mirrors LinkInfo in crates/app/src/link.rs.
export type LinkInfo = {
  canLink: boolean;
  state: 'none' | 'asking' | 'linking' | 'waiting' | 'linked' | 'refused';
  riotId: string | null;
  // The question's, only while `asking`.
  address: string | null;
  // How the last attempt to link ended, when it did without a link.
  failed: 'late' | 'failed' | null;
  past: PastGames;
};

// What About says of the linked account's past games. `getting`: how far, while they come in. `importMore`: the player could
// import older ones on the site.
export type PastGames = { getting: { have: number; of: number } | null; importMore: boolean };

export type HistoryPage = {
  rows: HistoryRow[];
  nextBefore: number | null;
  banner: Banner | null;
  rebuilding: boolean;
  // Of every set the filter leaves, whatever result it asks for. Only on the first page.
  total: SetTotal | null;
};

// `sets`: tied and unfinished ones too, which are neither won nor lost.
export type SetTotal = { sets: number; won: number; lost: number; gamesWon: number; gamesLost: number };

export type Tile = {
  label: string;
  state: TileState;
  won: boolean | null;
  rounds: string | null;
  swap: boolean;
  myFaces: Face[];
  theirFaces: Face[];
};

export type HeaderPlayer = { name: string; id: string | null; fuse: string | null; faces: Face[] };

export type Cell = { text: string; best: boolean };

export type Card = {
  face: Face;
  player: string | null;
  games: string | null;
  cells: Cell[];
  special: [string, string][];
};

export type StatRow = { label: string; mine: string; theirs: string; lead: Lead };

export type Board = {
  score: [number, number];
  meta: string;
  lobbyKind: LobbyKind | null;
  me: HeaderPlayer[];
  them: HeaderPlayer[];
  myTotalLabel: string;
  theirTotalLabel: string;
  left: Card[];
  right: Card[];
  rows: StatRow[];
};

export type SetDetail = {
  seriesId: string;
  // The account the set belongs to, which need not be the one on screen.
  account: string;
  startedAtMs: number;
  live: boolean;
  tiles: Tile[];
  boards: (Board | null)[];
  notes: (string | null)[];
  // A long set's only: it holds every game, in order.
  matchUps?: MatchUp[];
  tourneys?: SetTourney[];
  // The sets right before and after that Merge may join to this one.
  mergeBefore?: MergeOffer;
  mergeAfter?: MergeOffer;
  // How many sets the game logged a merged set as; Split is offered with it.
  playedAs?: number;
};

// Mirrors MatchUp in crates/store/src/views/mod.rs: the games between two team changes. `from` and `to`: its first
// and last game. `board` null: it is the set's only one, and its board is the whole set's.
export type MatchUp = { from: number; to: number; board: Board | null };

// Mirrors MergeOffer in crates/store/src/views/mod.rs. `score`: that set's wins and losses.
export type MergeOffer = { seriesId: string; score: [number, number] };

// Start with Windows. Mirrors StartupView in crates/app/src/startup.rs (camelCase).
export type StartupView = { available: boolean; on: boolean; notice: boolean };

export type Totals = {
  sets: string;
  setsPct: string | null;
  setsWin: number | null;
  gamesRecord: string;
  gamesPct: string | null;
  gamesWin: number | null;
  played: string;
};
export type TeamRow = Totals & {
  team: string;
  faces: Face[];
  fuse: string | null;
  main: boolean;
  games: string;
  lab: string | null;
};
export type MainCard = { row: TeamRow; share: string };
export type SetChip = { seriesId: string; outcome: Outcome; score: [number, number] | null; theirFaces: Face[] };
export type WonLost = { won: string; lost: string };
export type DayTotals = { sets: WonLost | null; live: number; matches: string | null; lab: string | null };
export type Today = { chips: SetChip[]; more: number; totals: DayTotals };
export type WeekDay = { outcomes: Outcome[]; more: number; record: WonLost | null; lab: string | null };
export type Week = { days: WeekDay[]; totals: DayTotals };
export type HomeView = {
  live: string | null;
  main: MainCard | null;
  today: Today;
  week: Week;
  teams: TeamRow[];
  teamsTotal: number;
  recent: HistoryRow[];
  setsTotal: number;
};
export type HomeWindow = { today: [number, number]; week: number[] };

export type CharSort = 'games' | 'sets' | 'winrate' | 'time' | 'recent';
export type Range = '7d' | '30d' | 'all';
export const RANGES: Range[] = ['7d', '30d', 'all'];
// `key`: the kept key (a slug, or `id:<hex>` for a champion the roster does not know). Lists are
// keyed by it and it is what goes back to the app; two unknown champions share a face, never a key.
export type RosterEntry = { key: string; face: Face; played: boolean; badge: string | null };
export type CharactersView = { roster: RosterEntry[] };
export type Stat = { label: string; value: string };
export type PartnerRow = { key: string; face: Face; fuse: string | null; games: string; record: string; pct: string | null; win: number | null };
export type VersusRow = { key: string; face: Face; games: string; record: string; pct: string | null; win: number | null };
export type CharacterDetail = {
  key: string;
  face: Face;
  share: string;
  sets: string;
  setsPct: string | null;
  games: string;
  gamesPct: string | null;
  setsWin: number | null;
  gamesWin: number | null;
  onPoint: string;
  bestCombo: string;
  lab: string | null;
  perGame: Stat[];
  playedWith: PartnerRow[];
  against: VersusRow[];
  setsRows: HistoryRow[];
  setsTotal: number;
  empty: boolean;
};

// Rivals. Mirrors crates/store/src/views/rivals.rs. A rival is one opponent player id (lower case).
export type RivalSort = 'games' | 'sets' | 'winrate' | 'recent';
export type RivalEntry = {
  id: string;
  name: string;
  // The team they played most against you.
  faces: Face[];
  // "14 sets"
  sets: string;
  games: string;
  record: string;
  pct: string | null;
  win: number | null;
  lastAtMs: number;
};
// `under`: opponents below the 5-game cut left out (0 when all are shown or a search is on).
export type RivalsView = { rivals: RivalEntry[]; under: number };
// One closed set on the rivalry line: 'w' won, 'l' lost, 'e' even.
export type RivalStep = { seriesId: string; startedAtMs: number; result: 'w' | 'l' | 'e'; score: string };
// `sets` is a bare number ("3"): the screen adds the word.
export type TeamVsRow = {
  key: string;
  faces: Face[];
  fuse: string | null;
  sets: string;
  record: string;
  pct: string | null;
  win: number | null;
};
export type RivalDetail = {
  id: string;
  name: string;
  faces: Face[];
  // First and last set against them, all time.
  firstAtMs: number;
  lastAtMs: number;
  sets: string;
  setsPct: string | null;
  setsWin: number | null;
  games: string;
  gamesPct: string | null;
  gamesWin: number | null;
  setsPlayed: string;
  gamesPlayed: string;
  steps: RivalStep[];
  stepsTotal: number;
  theirTeams: TeamVsRow[];
  myTeams: TeamVsRow[];
  setsRows: HistoryRow[];
  setsTotal: number;
  // No set against them in the range.
  empty: boolean;
};

// Training. Mirrors crates/store/src/views/training.rs.
export type LabTeamCard = {
  team: string;
  faces: Face[];
  fuse: string | null;
  main: boolean;
  lab: string;
  matches: string;
  sessions: string;
  lastMs: number;
  note: string;
};
export type LabTeamRow = {
  team: string;
  faces: Face[];
  fuse: string | null;
  main: boolean;
  sessions: string;
  lastMs: number;
  lab: string;
  matches: string;
};
export type LabSession = { key: string; startedAtMs: number; faces: Face[]; fuse: string | null; active: string };
// level: 0 no lab, then 1 under 15 min, 2 under 45, 3 under 90, 4 from 90.
export type CalendarDay = { active: string | null; level: number };
export type TrainingView = {
  cards: LabTeamCard[];
  rows: LabTeamRow[];
  latest: LabSession[];
  sessionsTotal: number;
  calendar: CalendarDay[];
  week: string;
  month: string;
  allTime: string;
  empty: boolean;
};
export type LabSessionsPage = { rows: LabSession[]; nextBefore: number | null };
// This week [Monday 00:00, next Monday 00:00) and the shown month's day boundaries (days + 1), UTC ms.
export type TrainingWindow = { week: [number, number]; month: number[] };

export type LobbyKind = 'casual' | 'private' | 'tournament';
// `name` is the tournament's, `series` what its editions are called together.
export type SetTourney = { bracketSet: number; name: string; series: string; seriesKey: string; round: string; url: string; event?: string };
export type SeriesName = { key: string; name: string };

// The Tournaments screen. Mirrors crates/store/src/views/tourneys.rs.
export type TourneySort = 'recent' | 'sets' | 'winrate';

// A series, or all of them: `key` and `name` are null.
export type SeriesEntry = { key: string | null; name: string | null; icon: string | null; tournaments: number; lastAtMs: number; total: SetTotal };

// `all`: null when there are none.
export type TournamentsView = { rebuilding: boolean; all: SeriesEntry | null; series: SeriesEntry[] };

export type Bracket = 'main' | 'side';

export type TournamentDetail = {
  rebuilding: boolean;
  key: string | null;
  name: string | null;
  icon: string | null;
  // The player's team in the most sets here.
  faces: Face[];
  total: SetTotal;
  // Null unless main and side brackets were played.
  split: { all: SetTotal; main: SetTotal; side: SetTotal } | null;
  best: number | null;
  // The newest first.
  cards: BracketCard[];
};

export type BracketCard = {
  id: string;
  seriesKey: string;
  series: string;
  tourney: string;
  side: boolean;
  // What tells it from the others of its tournament.
  label: { kind: Bracket } | { kind: 'event'; name: string } | null;
  atMs: number;
  icon: string | null;
  placement: number | null;
  entrants: number | null;
  // False while the placement is only the one so far.
  finished: boolean;
  total: SetTotal;
  // The first played first.
  sets: BracketTile[];
};

export type BracketTile = {
  seriesId: string;
  names: string[];
  faces: Face[];
  score: [number, number] | null;
  outcome: Outcome;
  rounds: string[];
};
