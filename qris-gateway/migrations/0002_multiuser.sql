-- replaces the single-owner tables (their data is dropped)
DROP TABLE IF EXISTS merchants; DROP TABLE IF EXISTS invoices; DROP TABLE IF EXISTS events; DROP TABLE IF EXISTS state;
CREATE TABLE users (id TEXT PRIMARY KEY, email TEXT NOT NULL UNIQUE, salt TEXT NOT NULL, pass_hash TEXT NOT NULL,
  api_hash TEXT NOT NULL UNIQUE, device_secret TEXT NOT NULL, webhook_secret TEXT NOT NULL, last_seen INTEGER);
CREATE TABLE sessions (token_hash TEXT PRIMARY KEY, user_id TEXT NOT NULL, expires_at INTEGER NOT NULL);
CREATE TABLE attempts (key TEXT PRIMARY KEY, count INTEGER NOT NULL, reset_at INTEGER NOT NULL);
CREATE TABLE merchants (user_id TEXT NOT NULL, provider TEXT NOT NULL, qris TEXT NOT NULL, package TEXT NOT NULL DEFAULT '', PRIMARY KEY (user_id, provider));
CREATE TABLE invoices (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, order_ref TEXT NOT NULL, provider TEXT NOT NULL,
  amount INTEGER NOT NULL, total INTEGER NOT NULL, qris TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'open', callback_url TEXT,
  created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, paid_at INTEGER,
  hook_tries INTEGER NOT NULL DEFAULT 0, hook_next INTEGER NOT NULL DEFAULT 0, hook_done INTEGER NOT NULL DEFAULT 0,
  UNIQUE (user_id, order_ref));
CREATE UNIQUE INDEX open_total ON invoices(user_id, total) WHERE status = 'open';
CREATE INDEX by_user ON invoices(user_id, created_at);
CREATE TABLE events (user_id TEXT NOT NULL, id TEXT NOT NULL, package TEXT NOT NULL, body TEXT NOT NULL, amount INTEGER,
  invoice_id TEXT, posted_at INTEGER NOT NULL, received_at INTEGER NOT NULL, PRIMARY KEY (user_id, id));
