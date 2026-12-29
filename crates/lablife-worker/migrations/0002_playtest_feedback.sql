-- Additive playtest feedback & rating metadata linked to immutable game_replay rows.

CREATE TABLE IF NOT EXISTS playtest_feedback (
  replay_id TEXT PRIMARY KEY NOT NULL REFERENCES game_replay(id) ON DELETE CASCADE,
  fun_rating INTEGER NOT NULL CHECK (fun_rating BETWEEN 1 AND 5),
  tension_rating INTEGER NOT NULL CHECK (tension_rating BETWEEN 1 AND 5),
  clarity_rating INTEGER NOT NULL CHECK (clarity_rating BETWEEN 1 AND 5),
  notes TEXT NOT NULL DEFAULT '',
  ruleset_summary TEXT NOT NULL DEFAULT '',
  url_search TEXT NOT NULL DEFAULT '',
  updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS playtest_feedback_updated_at_idx
  ON playtest_feedback (updated_at DESC);
