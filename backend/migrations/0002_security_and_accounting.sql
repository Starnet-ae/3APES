ALTER TABLE sessions ADD COLUMN pop_key TEXT;
CREATE TABLE auth_windows(category TEXT NOT NULL, subject TEXT NOT NULL, window INTEGER NOT NULL, attempts INTEGER NOT NULL CHECK(attempts>0), PRIMARY KEY(category,subject,window));
CREATE TABLE adjustments(id TEXT PRIMARY KEY REFERENCES ledger(id), execution_id TEXT, evidence_ref TEXT NOT NULL);
CREATE TABLE provider_incidents(id TEXT PRIMARY KEY, execution_id TEXT NOT NULL, alias TEXT NOT NULL, code TEXT NOT NULL, observed_input INTEGER, observed_output INTEGER, cleared_at INTEGER, cleared_by TEXT REFERENCES users(id), clearance_evidence TEXT, created_at INTEGER NOT NULL DEFAULT(unixepoch()));
CREATE INDEX provider_incident_alias ON provider_incidents(alias);
CREATE UNIQUE INDEX execution_receipt_unique ON executions(receipt) WHERE receipt IS NOT NULL;

CREATE TABLE receipt_claims(receipt TEXT PRIMARY KEY,execution_id TEXT NOT NULL UNIQUE);
INSERT INTO receipt_claims SELECT receipt,id FROM executions WHERE receipt IS NOT NULL;
CREATE TRIGGER receipt_claims_no_update BEFORE UPDATE ON receipt_claims BEGIN SELECT RAISE(ABORT,'immutable receipt'); END;
CREATE TRIGGER receipt_claims_no_delete BEFORE DELETE ON receipt_claims BEGIN SELECT RAISE(ABORT,'immutable receipt'); END;
CREATE TRIGGER adjustments_no_update BEFORE UPDATE ON adjustments BEGIN SELECT RAISE(ABORT,'immutable adjustment'); END;
CREATE TRIGGER adjustments_no_delete BEFORE DELETE ON adjustments BEGIN SELECT RAISE(ABORT,'immutable adjustment'); END;
