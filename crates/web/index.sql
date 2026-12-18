-- The index database: who may sign in, who is connected, what they share, and who played in which match.
CREATE TABLE IF NOT EXISTS invites(email TEXT PRIMARY KEY, riot_id TEXT NOT NULL);
-- `player`: the coded id of the player. `email`: the login, an invited email or `riot:<player>` after a Riot sign-in.
-- `leaving`: a disconnect has begun.
CREATE TABLE IF NOT EXISTS players(player TEXT PRIMARY KEY, email TEXT NOT NULL UNIQUE, puuid TEXT NOT NULL,
  name TEXT NOT NULL, tag TEXT NOT NULL, connected_at INTEGER NOT NULL, leaving INTEGER NOT NULL DEFAULT 0);
-- Every player of every match kept. `holds`: this player's own journal holds the match.
CREATE TABLE IF NOT EXISTS match_players(match_id TEXT NOT NULL, player TEXT NOT NULL, holds INTEGER NOT NULL,
  PRIMARY KEY(match_id, player));
CREATE INDEX IF NOT EXISTS match_players_by_player ON match_players(player);
-- What each player chose to share. No row: nothing was chosen yet, and nothing is shared. A row alone makes nobody public:
-- `index::PUBLIC` says who is. `address`: `name#tag` in lower case; `folded`: that without accents. `named_at`: when the
-- name was last known to be right.
CREATE TABLE IF NOT EXISTS profiles(player TEXT PRIMARY KEY, shared INTEGER NOT NULL, shared_at INTEGER NOT NULL,
  choices TEXT NOT NULL, name TEXT NOT NULL, tag TEXT NOT NULL, address TEXT NOT NULL, folded TEXT NOT NULL,
  named_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS profiles_by_address ON profiles(address);
CREATE INDEX IF NOT EXISTS profiles_by_folded ON profiles(folded);
-- The Windows apps linked to a player's journal. `player`: the coded id; `index::by_key` says whether the key still
-- opens anything. `id`: what the owner's page calls it. `seen_at`: when it last called. `known`: it has reported a
-- game of that player, so what it says of games nobody here has yet is theirs too.
CREATE TABLE IF NOT EXISTS pcs(key_hash TEXT PRIMARY KEY, id TEXT NOT NULL, player TEXT NOT NULL, name TEXT NOT NULL,
  made_at INTEGER NOT NULL, seen_at INTEGER NOT NULL, known INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS pcs_by_player ON pcs(player);
-- The last code each player asked for to link a PC, until it is used.
CREATE TABLE IF NOT EXISTS pc_codes(code_hash TEXT PRIMARY KEY, player TEXT NOT NULL UNIQUE, made_at INTEGER NOT NULL);
-- How `player`'s PCs say games group into sets, one row a game: of two PCs, the one that spoke last. `idx`: the
-- game's place in the set, from 0. `end`: `open`, `over` or `cut`, when the PC missed how it ended. `ended_ms`: the
-- end of the set's last game. `at`: when it was said. `gone`: taken back, and left only until everyone in it knows.
CREATE TABLE IF NOT EXISTS pc_sets(match_id TEXT NOT NULL, player TEXT NOT NULL, set_id TEXT NOT NULL, idx INTEGER NOT NULL,
  end TEXT NOT NULL, ended_ms INTEGER NOT NULL, at INTEGER NOT NULL, gone INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(match_id, player));
CREATE INDEX IF NOT EXISTS pc_sets_by_set ON pc_sets(player, set_id);
-- A deletion asked for by player id, until it is done; then only the id's hash is kept.
CREATE TABLE IF NOT EXISTS forget_requests(puuid TEXT PRIMARY KEY, asked_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS forgotten(id_hash TEXT PRIMARY KEY, done_at INTEGER NOT NULL);
-- The site's own notes. `key`: the digest of the Riot key the stored player ids belong to. `move`: `running` while one run
-- moves them to a new key's ids, since `at`.
CREATE TABLE IF NOT EXISTS site(key TEXT PRIMARY KEY, value TEXT NOT NULL, at INTEGER NOT NULL);
-- Players whose ids moved to a new key and who have not signed in with Riot since: nothing of theirs is collected or shown.
CREATE TABLE IF NOT EXISTS carried(player TEXT PRIMARY KEY, at INTEGER NOT NULL);
