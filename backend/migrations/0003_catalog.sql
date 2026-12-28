-- A catalog observation is not a model approval. Existing registry and ledger stay intact.
CREATE TABLE provider_catalog (
 provider_id TEXT PRIMARY KEY,
 alias TEXT NOT NULL UNIQUE,
 name TEXT NOT NULL,
 capability TEXT NOT NULL,
 fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
 metadata TEXT NOT NULL,
 observed_at INTEGER NOT NULL,
 present INTEGER NOT NULL CHECK(present IN (0,1))
);
CREATE TABLE catalog_refresh (
 singleton INTEGER PRIMARY KEY CHECK(singleton=1),
 observed_at INTEGER NOT NULL
);
