#!/usr/bin/env python3
"""Actual SQLite tests, independent of Rust tooling. Not a substitute for API tests."""
import sqlite3, tempfile, threading
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
SCHEMA='\n'.join(p.read_text() for p in sorted((ROOT/'backend/migrations').glob('*.sql')))
with tempfile.TemporaryDirectory() as tmp:
    path=Path(tmp)/'test.db'
    db=sqlite3.connect(path)
    db.execute('PRAGMA foreign_keys=ON');db.execute('PRAGMA journal_mode=WAL');db.executescript(SCHEMA)
    db.execute("INSERT INTO users(id,email,password_hash) VALUES('u','u@example.test','dummy')")
    db.execute("INSERT INTO wallets VALUES('u',100,0)");db.commit()
    results=[];lock=threading.Lock();barrier=threading.Barrier(12)
    def attempt():
        c=sqlite3.connect(path,timeout=15);barrier.wait()
        with c:
            n=c.execute("UPDATE wallets SET reserved=reserved+20 WHERE user_id='u' AND balance-reserved>=20").rowcount
        c.close()
        with lock:results.append(n)
    threads=[threading.Thread(target=attempt) for _ in range(12)]
    for t in threads:t.start()
    for t in threads:t.join()
    assert sum(results)==5,results
    assert db.execute('SELECT balance,reserved FROM wallets').fetchone()==(100,100)
    try:db.execute('UPDATE wallets SET reserved=101');raise AssertionError('invariant not enforced')
    except sqlite3.IntegrityError:db.rollback()
    db.execute("INSERT INTO ledger(id,user_id,kind,amount,reason,reference) VALUES('l','u','grant',100,'test','grant:1')");db.commit()
    for sql in ("UPDATE ledger SET amount=0", "DELETE FROM ledger", "INSERT INTO ledger(id,user_id,kind,amount,reason,reference) VALUES('l2','u','grant',100,'test','grant:1')"):
        try:db.execute(sql);raise AssertionError('ledger invariant not enforced')
        except sqlite3.IntegrityError:db.rollback()
    db.execute("INSERT INTO models(alias,provider_id,name,capability,input_ceiling,output_ceiling) VALUES('m','mock/chat','mock','chat',100,20)")
    db.execute("INSERT INTO prices(id,alias,provider_input,provider_output,customer_input,customer_output,markup_bps) VALUES('p','m',1,1,2,2,10000)");db.commit()
    try:db.execute('UPDATE prices SET customer_input=999');raise AssertionError('price mutable')
    except sqlite3.IntegrityError:db.rollback()
    assert db.execute('PRAGMA integrity_check').fetchone()==('ok',)
    assert not db.execute('PRAGMA foreign_key_check').fetchall()
    print('PASS: schema, 12 concurrent wallet updates (5 allowed), balance invariant, immutable ledger, unique grant reference, immutable price, integrity and foreign keys')
