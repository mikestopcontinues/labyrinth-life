-- Initial Cloudflare D1 schema for Playtest decks & deterministic GameReplays.

CREATE TABLE IF NOT EXISTS engine_deck (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  seed TEXT NOT NULL,
  spec_hash TEXT NOT NULL,
  powers_json TEXT NOT NULL,
  max_delta INTEGER NOT NULL,
  span_value REAL NOT NULL,
  exit_value REAL NOT NULL,
  power_value_delta REAL NOT NULL,
  cards_json TEXT NOT NULL,
  created_at TEXT NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS engine_deck_seed_spec_idx
  ON engine_deck (seed, spec_hash);

CREATE TABLE IF NOT EXISTS game_replay (
  id TEXT PRIMARY KEY NOT NULL,
  seed TEXT NOT NULL,
  ruleset_schema_version INTEGER NOT NULL,
  player_count INTEGER NOT NULL,
  action_count INTEGER NOT NULL,
  replay_json TEXT NOT NULL,
  created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS game_replay_created_at_idx
  ON game_replay (created_at DESC);
