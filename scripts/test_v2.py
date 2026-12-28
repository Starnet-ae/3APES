#!/usr/bin/env python3
"""Run migration over an existing V1 database, and exercise durable V2 invariants."""
import sqlite3
from pathlib import Path
root=Path(__file__).resolve().parents[1]
conn=sqlite3.connect(':memory:');conn.execute('PRAGMA foreign_keys=ON')
conn.executescript((root/'backend/migrations/0001_v1.sql').read_text())
conn.execute("INSERT INTO users(id,email,password_hash) VALUES('u','u@example.test','dummy')")
conn.execute("INSERT INTO wallets VALUES('u',100,0)")
conn.execute("INSERT INTO sessions VALUES('ss','u',9999999999)")
conn.commit();conn.executescript((root/'backend/migrations/0002_security_and_accounting.sql').read_text())
assert conn.execute('SELECT pop_key FROM sessions').fetchone()==(None,)
conn.execute("UPDATE sessions SET pop_key='test-only'")
conn.execute("INSERT INTO auth_windows VALUES('login','u',123,1)")
conn.execute("INSERT INTO auth_windows VALUES('login','u',123,1) ON CONFLICT(category,subject,window) DO UPDATE SET attempts=attempts+1")
assert conn.execute('SELECT attempts FROM auth_windows').fetchone()==(2,)
conn.execute("INSERT INTO receipt_claims VALUES('receipt1','exec1')")
conn.execute("INSERT INTO ledger(id,user_id,kind,amount,reason,reference) VALUES('l','u','correction',1,'test','adjustment:1')")
conn.execute("INSERT INTO adjustments VALUES('l',NULL,'evidence')")
conn.commit()
for sql in ["INSERT INTO receipt_claims VALUES('receipt1','exec2')","INSERT INTO receipt_claims VALUES('receipt2','exec1')","DELETE FROM receipt_claims","UPDATE adjustments SET evidence_ref='modified'","DELETE FROM adjustments"]:
    try:conn.execute(sql);raise AssertionError(sql)
    except sqlite3.IntegrityError:conn.rollback()
assert conn.execute('PRAGMA integrity_check').fetchone()==('ok',)
assert conn.execute('PRAGMA foreign_key_check').fetchall()==[]
print('PASS: additive V1→V2 migration, session metadata, throttle counter, durable unique receipts, immutable adjustment evidence')
