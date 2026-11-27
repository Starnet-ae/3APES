-- Brand-new 3apes Next database schema. Do not run against existing 3apes data
-- without an audited migration plan. Amounts are integer nanodollars: 1 USD=1e9.
PRAGMA foreign_keys = ON;
CREATE TABLE users (
  id TEXT PRIMARY KEY, email TEXT NOT NULL UNIQUE,
  password_hash TEXT NOT NULL, role TEXT NOT NULL DEFAULT 'user'
    CHECK (role IN ('user', 'admin')),
  disabled INTEGER NOT NULL DEFAULT 0 CHECK(disabled IN (0,1)),
  created_at INTEGER NOT NULL
);
CREATE TABLE sessions (
  token_hash TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  expires_at INTEGER NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE INDEX idx_sessions_user ON sessions(user_id);
CREATE TABLE api_keys (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  label TEXT NOT NULL, prefix TEXT NOT NULL,
  key_hash TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL,
  expires_at INTEGER, revoked_at INTEGER, last_used_at INTEGER
);
CREATE INDEX idx_keys_user ON api_keys(user_id);
CREATE TABLE wallets (
  user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE RESTRICT,
  balance_units INTEGER NOT NULL DEFAULT 0 CHECK(balance_units>=0),
  reserved_units INTEGER NOT NULL DEFAULT 0 CHECK(reserved_units>=0),
  CHECK(reserved_units<=balance_units)
);
CREATE TABLE credit_ledger (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  kind TEXT NOT NULL CHECK(kind IN ('grant','charge','refund','adjustment')),
  amount_units INTEGER NOT NULL CHECK(amount_units<>0),
  related_request_id TEXT, actor_user_id TEXT,
  reason TEXT NOT NULL DEFAULT '', idempotency_key TEXT UNIQUE,
  created_at INTEGER NOT NULL
);
CREATE INDEX idx_credit_ledger_user ON credit_ledger(user_id,created_at DESC);
CREATE TABLE models (
  id TEXT PRIMARY KEY, provider_id TEXT NOT NULL UNIQUE,
  display_name TEXT NOT NULL, capability TEXT NOT NULL DEFAULT 'chat',
  available INTEGER NOT NULL DEFAULT 1 CHECK(available IN (0,1)),
  enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0,1)),
  max_input_tokens INTEGER NOT NULL DEFAULT 0 CHECK(max_input_tokens>=0),
  max_output_tokens INTEGER NOT NULL DEFAULT 0 CHECK(max_output_tokens>=0),
  provider_caps_verified INTEGER NOT NULL DEFAULT 0 CHECK(provider_caps_verified IN (0,1)),
  last_seen_at INTEGER NOT NULL
);
CREATE TABLE model_prices (
  id TEXT PRIMARY KEY, model_id TEXT NOT NULL REFERENCES models(id),
  version INTEGER NOT NULL,
  provider_input_rate INTEGER NOT NULL CHECK(provider_input_rate>=0),
  provider_output_rate INTEGER NOT NULL CHECK(provider_output_rate>=0),
  markup_bps INTEGER NOT NULL CHECK(markup_bps>=0),
  customer_input_rate INTEGER NOT NULL CHECK(customer_input_rate>=0),
  customer_output_rate INTEGER NOT NULL CHECK(customer_output_rate>=0),
  override_enabled INTEGER NOT NULL DEFAULT 0 CHECK(override_enabled IN (0,1)),
  created_at INTEGER NOT NULL, actor_user_id TEXT NOT NULL,
  UNIQUE(model_id,version)
);
CREATE INDEX idx_prices_model_version ON model_prices(model_id,version DESC);
CREATE TABLE chats (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  title TEXT NOT NULL, created_at INTEGER NOT NULL
);
CREATE INDEX idx_chats_user ON chats(user_id,created_at DESC);
CREATE TABLE messages (
  id TEXT PRIMARY KEY, chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
  role TEXT NOT NULL CHECK(role IN ('user','assistant')),
  content TEXT NOT NULL,
  model_id TEXT, status TEXT NOT NULL DEFAULT 'complete'
    CHECK(status IN ('pending','complete','partial','failed')),
  created_at INTEGER NOT NULL
);
CREATE INDEX idx_messages_chat ON messages(chat_id,created_at);
CREATE TABLE inference_requests (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  api_key_id TEXT,
  chat_id TEXT,
  model_id TEXT NOT NULL REFERENCES models(id),
  price_id TEXT NOT NULL REFERENCES model_prices(id),
  input_rate_snapshot INTEGER NOT NULL,
  output_rate_snapshot INTEGER NOT NULL,
  provider_input_rate_snapshot INTEGER NOT NULL,
  provider_output_rate_snapshot INTEGER NOT NULL,
  reserved_units INTEGER NOT NULL CHECK(reserved_units>0),
  customer_charge_units INTEGER,
  provider_cost_units INTEGER,
  input_tokens INTEGER,
  output_tokens INTEGER,
  finish_reason TEXT,
  status TEXT NOT NULL CHECK(status IN ('reserved','running','settled','closed_no_charge','needs_reconciliation')),
  provider_dispatched INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, completed_at INTEGER,
  idempotency_scope TEXT,
  UNIQUE(user_id,idempotency_scope)
);
CREATE INDEX idx_inference_user ON inference_requests(user_id,created_at DESC);
CREATE INDEX idx_inference_pending ON inference_requests(status);
CREATE TABLE credit_reservations (
  request_id TEXT PRIMARY KEY REFERENCES inference_requests(id) ON DELETE RESTRICT,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  amount_units INTEGER NOT NULL CHECK(amount_units>0),
  status TEXT NOT NULL CHECK(status IN ('reserved','settled','released','needs_reconciliation')),
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
