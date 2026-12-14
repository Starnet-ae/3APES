-- Attribution is permanent, independent of chat/key lifecycle.
-- Legacy rows with neither link cannot be distinguished from deleted chats.
ALTER TABLE executions ADD COLUMN source TEXT NOT NULL DEFAULT 'unknown'
    CHECK(source IN ('chat','api','playground','unknown'));
UPDATE executions SET source = CASE
    WHEN key_id IS NOT NULL THEN 'api'
    WHEN chat_id IS NOT NULL THEN 'chat'
    ELSE 'unknown' END;

CREATE TRIGGER execution_source_insert BEFORE INSERT ON executions
WHEN NOT (
    (NEW.source='chat' AND NEW.chat_id IS NOT NULL AND NEW.key_id IS NULL) OR
    (NEW.source='api' AND NEW.key_id IS NOT NULL AND NEW.chat_id IS NULL) OR
    (NEW.source='playground' AND NEW.key_id IS NULL AND NEW.chat_id IS NULL)
)
BEGIN SELECT RAISE(ABORT,'invalid execution attribution'); END;
CREATE TRIGGER execution_source_immutable BEFORE UPDATE OF source ON executions
WHEN NEW.source <> OLD.source
BEGIN SELECT RAISE(ABORT,'immutable execution attribution'); END;

-- Empty key_id is an aggregate sentinel, never a credential. Retain aggregates
-- after 30-day execution pruning. Monetary amounts remain integer nanodollars.
CREATE TABLE daily_usage_attribution (
    user_id TEXT NOT NULL REFERENCES users(id),
    day TEXT NOT NULL,
    alias TEXT NOT NULL,
    source TEXT NOT NULL CHECK(source IN ('chat','api','playground','unknown')),
    key_id TEXT NOT NULL DEFAULT '',
    requests INTEGER NOT NULL CHECK(requests >= 0),
    input_tokens INTEGER NOT NULL CHECK(input_tokens >= 0),
    output_tokens INTEGER NOT NULL CHECK(output_tokens >= 0),
    charge INTEGER NOT NULL CHECK(charge >= 0),
    PRIMARY KEY(user_id,day,alias,source,key_id),
    CHECK((source='api' AND key_id<>'') OR (source<>'api' AND key_id=''))
);
INSERT INTO daily_usage_attribution
SELECT user_id,date(created_at,'unixepoch'),alias,source,COALESCE(key_id,''),
       COUNT(*),SUM(input_tokens),SUM(output_tokens),SUM(charge)
FROM executions WHERE status='settled' AND source IN ('chat','api')
GROUP BY user_id,date(created_at,'unixepoch'),alias,source,COALESCE(key_id,'');

-- Keep all old totals, including already-pruned executions, without guessing
-- their source or double-counting retained executions.
INSERT INTO daily_usage_attribution
SELECT d.user_id,d.day,d.alias,'unknown','',
       d.requests-COALESCE(a.requests,0),
       d.input_tokens-COALESCE(a.input_tokens,0),
       d.output_tokens-COALESCE(a.output_tokens,0),
       d.charge-COALESCE(a.charge,0)
FROM daily_usage d LEFT JOIN (
    SELECT user_id,day,alias,SUM(requests) requests,SUM(input_tokens) input_tokens,
           SUM(output_tokens) output_tokens,SUM(charge) charge
    FROM daily_usage_attribution GROUP BY user_id,day,alias
) a ON a.user_id=d.user_id AND a.day=d.day AND a.alias=d.alias
WHERE d.requests-COALESCE(a.requests,0) <> 0
   OR d.input_tokens-COALESCE(a.input_tokens,0) <> 0
   OR d.output_tokens-COALESCE(a.output_tokens,0) <> 0
   OR d.charge-COALESCE(a.charge,0) <> 0;

-- V3 settlement writes charge in the same transaction as ledger and wallet.
-- This trigger observes that write, not the earlier status transition.
CREATE TRIGGER usage_attribution_settle AFTER UPDATE OF charge ON executions
WHEN OLD.charge IS NULL AND NEW.charge IS NOT NULL AND NEW.status='settled'
BEGIN
    INSERT INTO daily_usage_attribution VALUES (
        NEW.user_id,date(NEW.created_at,'unixepoch'),NEW.alias,NEW.source,
        COALESCE(NEW.key_id,''),1,NEW.input_tokens,NEW.output_tokens,NEW.charge
    ) ON CONFLICT(user_id,day,alias,source,key_id) DO UPDATE SET
        requests=requests+1,
        input_tokens=input_tokens+excluded.input_tokens,
        output_tokens=output_tokens+excluded.output_tokens,
        charge=charge+excluded.charge;
END;
