CREATE TABLE merchants (
  provider TEXT PRIMARY KEY,
  qris TEXT NOT NULL,
  package TEXT NOT NULL DEFAULT ''
);
CREATE TABLE invoices (
  id TEXT PRIMARY KEY,
  order_ref TEXT NOT NULL UNIQUE,
  provider TEXT NOT NULL,
  amount INTEGER NOT NULL,
  total INTEGER NOT NULL,
  qris TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'open',
  callback_url TEXT,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  paid_at INTEGER,
  hook_tries INTEGER NOT NULL DEFAULT 0,
  hook_next INTEGER NOT NULL DEFAULT 0,
  hook_done INTEGER NOT NULL DEFAULT 0
);
-- one open invoice per payable total: this is what makes matching unambiguous
CREATE UNIQUE INDEX open_total ON invoices(total) WHERE status = 'open';
CREATE TABLE events (
  id TEXT PRIMARY KEY,
  package TEXT NOT NULL,
  body TEXT NOT NULL,
  amount INTEGER,
  invoice_id TEXT,
  posted_at INTEGER NOT NULL,
  received_at INTEGER NOT NULL
);
CREATE TABLE state (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
