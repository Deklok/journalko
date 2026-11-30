// What the app sends to the screens. Mirrors crates/store/src/views/mod.rs (camelCase).
// Every number arrives as display text: the UI never adds or formats.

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
  lobby?: 'casual' | 'private';
  character?: string;
  // With `character`: only sets where the player played it.
  mine?: boolean;
};

// One account, as the top bar's picker shows it. Mirrors AccountRow in crates/store/src/views/account.rs.
export type AccountRow = {
  // The own player id; empty while the journal does not know whose it is.
  id: string;
  // What to call it: its name, else its region tag and "account", else "Account".
  label: string;
  name: string | null;
  // NA, EU, APAC; null when no run of it has shown a region.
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
  status: string;
  // What the status is; the bar's dot reads this, never the words.
  statusKind: 'watching' | 'gameRunning' | 'fetching' | 'problem';
  firstStartNotice: boolean;
  account: string;
  accounts: AccountRow[];
  // The copy has somewhere to send a report: the top bar shows Report a bug.
  canFeedback: boolean;
  // Trouble worth a bug report, for the strip under the top bar; null during a game.
  // `id` names the reason whatever the language; the strip's × sends it back.
  trouble: { id: string; text: string } | null;
  // A newer version waiting to be installed, for the strip under the trouble strip; null during a
  // game, for a day after its ×, and while none waits. `notes` is already in the app's language.
  update: { version: string; notes: string | null; installing: boolean } | null;
};

export type Banner = { text: string };

export type HistoryPage = {
  rows: HistoryRow[];
  nextBefore: number | null;
  banner: Banner | null;
  rebuilding: boolean;
};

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
};

// Start with Windows. Mirrors StartupView in crates/app/src/startup.rs (camelCase).
// `available` is false for a copy that is not placed (a build folder or test folders).
export type StartupView = { available: boolean; on: boolean; notice: boolean };

// Home. Mirrors crates/store/src/views/home.rs.
export type TeamRow = {
  team: string;
  faces: Face[];
  fuse: string | null;
  main: boolean;
  sets: string;
  setsPct: string | null;
  games: string;
  gamesRecord: string;
  gamesPct: string | null;
  setsWin: number | null;
  gamesWin: number | null;
  played: string;
  lab: string | null;
};
export type MainCard = { row: TeamRow; share: string };
export type SetChip = { seriesId: string; outcome: Outcome; score: [number, number] | null; theirFaces: Face[] };
// A sets record with its halves apart. Mirrors WonLost in crates/store/src/views/home.rs.
export type WonLost = { won: string; lost: string };
// Today's or this week's numbers; `sets` and `matches` are null with no sets. Mirrors DayTotals.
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
// Local day boundaries (UTC ms): today [start, end), week 8 boundaries from Monday 00:00.
export type HomeWindow = { today: [number, number]; week: number[] };

// Characters. Mirrors crates/store/src/views/characters.rs.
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

export type LobbyKind = 'casual' | 'private';
