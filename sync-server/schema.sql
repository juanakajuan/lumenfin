PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS accounts (
  id TEXT PRIMARY KEY,
  email TEXT NOT NULL UNIQUE,
  password_hash TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  sync_cursor INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS sessions (
  token_hash TEXT PRIMARY KEY,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  created_at_ms INTEGER NOT NULL,
  expires_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sessions_account_id ON sessions(account_id);

CREATE TABLE IF NOT EXISTS progress (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  meta_id TEXT NOT NULL,
  video_id TEXT NOT NULL,
  title TEXT NOT NULL,
  poster TEXT,
  position_ms INTEGER NOT NULL,
  duration_ms INTEGER NOT NULL,
  watched INTEGER NOT NULL,
  times_watched INTEGER NOT NULL,
  watch_month_ms INTEGER,
  watch_year_ms INTEGER,
  updated_at_ms INTEGER NOT NULL,
  removed INTEGER NOT NULL,
  server_seq INTEGER NOT NULL,
  PRIMARY KEY (account_id, kind, video_id)
);

CREATE INDEX IF NOT EXISTS idx_progress_account_seq ON progress(account_id, server_seq);

CREATE TABLE IF NOT EXISTS library (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  meta_id TEXT NOT NULL,
  title TEXT NOT NULL,
  poster TEXT,
  removed INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  server_seq INTEGER NOT NULL,
  PRIMARY KEY (account_id, kind, meta_id)
);

CREATE INDEX IF NOT EXISTS idx_library_account_seq ON library(account_id, server_seq);

CREATE TABLE IF NOT EXISTS lists (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  id TEXT NOT NULL,
  name TEXT NOT NULL,
  position INTEGER NOT NULL DEFAULT 0,
  removed INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  server_seq INTEGER NOT NULL,
  PRIMARY KEY (account_id, id)
);

CREATE INDEX IF NOT EXISTS idx_lists_account_seq ON lists(account_id, server_seq);

CREATE TABLE IF NOT EXISTS list_items (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  list_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  meta_id TEXT NOT NULL,
  title TEXT NOT NULL,
  poster TEXT,
  removed INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  server_seq INTEGER NOT NULL,
  PRIMARY KEY (account_id, list_id, kind, meta_id)
);

CREATE INDEX IF NOT EXISTS idx_list_items_account_seq ON list_items(account_id, server_seq);

CREATE TABLE IF NOT EXISTS release_notifications (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  meta_id TEXT NOT NULL,
  title TEXT NOT NULL,
  poster TEXT,
  removed INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  server_seq INTEGER NOT NULL,
  PRIMARY KEY (account_id, kind, meta_id)
);

CREATE INDEX IF NOT EXISTS idx_release_notifications_account_seq ON release_notifications(account_id, server_seq);

CREATE TABLE IF NOT EXISTS ratings (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  meta_id TEXT NOT NULL,
  title TEXT NOT NULL,
  poster TEXT,
  stars INTEGER CHECK (stars IS NULL OR stars BETWEEN 1 AND 5),
  updated_at_ms INTEGER NOT NULL,
  server_seq INTEGER NOT NULL,
  PRIMARY KEY (account_id, kind, meta_id)
);

CREATE INDEX IF NOT EXISTS idx_ratings_account_seq ON ratings(account_id, server_seq);
