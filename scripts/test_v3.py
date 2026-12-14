#!/usr/bin/env python3
"""Exercise V3 migration and exact snapshot SQL against SQLite (not Rust integration)."""
import sqlite3,pathlib,hashlib,json
root=pathlib.Path(__file__).resolve().parents[1]; db=sqlite3.connect(':memory:');db.execute('PRAGMA foreign_keys=ON')
for p in sorted((root/'backend/migrations').glob('000[12]*.sql')):db.executescript(p.read_text())
db.execute("INSERT INTO users(id,email,password_hash) VALUES('u','u@test.example','dummy')")
db.execute("INSERT INTO wallets VALUES('u',100,0)")
db.execute("INSERT INTO models(alias,provider_id,name,capability,enabled,input_ceiling,output_ceiling) VALUES('existing','old','old','chat',0,10,10)")
db.execute("INSERT INTO prices(id,alias,provider_input,provider_output,customer_input,customer_output,markup_bps) VALUES('p','existing',1,2,3,4,500)")
db.execute("UPDATE models SET price_revision='p' WHERE alias='existing'")
db.commit();db.executescript((root/'backend/migrations/0003_catalog.sql').read_text())
upsert="INSERT INTO provider_catalog(provider_id,alias,name,capability,fingerprint,metadata,observed_at,present) VALUES(?,?,?,?,?,?,?,1) ON CONFLICT(provider_id) DO UPDATE SET name=excluded.name,capability=excluded.capability,fingerprint=excluded.fingerprint,metadata=excluded.metadata,observed_at=excluded.observed_at,present=1"
def entry(pid,price,at):
    meta=json.dumps({'id':pid,'price':price},sort_keys=True,separators=(',',':')); return (pid,'3apes-'+hashlib.sha256(pid.encode()).hexdigest()[:20],pid,'unreviewed',hashlib.sha256(meta.encode()).hexdigest(),meta,at)
def snapshot(entries,at):
    with db:
        db.execute('UPDATE provider_catalog SET present=0')
        db.executemany(upsert,entries)
        db.execute('INSERT INTO catalog_refresh VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET observed_at=excluded.observed_at',(at,))
a=entry('a','1',100);b=entry('b','2',100);snapshot([a,b],100)
assert db.execute('SELECT count(*) FROM provider_catalog WHERE present=1').fetchone()==(2,)
assert db.execute('SELECT count(*) FROM models').fetchone()==(1,) # discovery never enables
changed=entry('a','9',200);snapshot([changed],200)
assert a[1]==changed[1] and a[4]!=changed[4]
assert db.execute("SELECT present FROM provider_catalog WHERE provider_id='b'").fetchone()==(0,)
assert db.execute("SELECT fingerprint FROM provider_catalog WHERE provider_id='a'").fetchone()==(changed[4],)
# Failed snapshot preserves previous catalog and freshness.
try:snapshot([entry('c','1',300),('d','unique','d','chat','invalid','{}',300)],300);raise AssertionError('accepted invalid fingerprint')
except sqlite3.IntegrityError:pass
assert db.execute('SELECT observed_at FROM catalog_refresh').fetchone()==(200,)
assert db.execute('SELECT count(*) FROM provider_catalog WHERE present=1').fetchone()==(1,)
# Bulk activation SQL is insert-only and leaves disabled/priced models unchanged.
insert="INSERT INTO models(alias,provider_id,name,capability,enabled,input_ceiling,output_ceiling) VALUES(?,?,?,'chat',1,?,?) ON CONFLICT(provider_id) DO NOTHING"
assert db.execute(insert,('newalias','old','new',100,100)).rowcount==0
assert db.execute("SELECT enabled,price_revision FROM models WHERE provider_id='old'").fetchone()==(0,'p')
assert db.execute('SELECT balance,reserved FROM wallets').fetchone()==(100,0)
assert db.execute('PRAGMA integrity_check').fetchone()==('ok',)
assert db.execute('PRAGMA foreign_key_check').fetchall()==[]
print('PASS: additive V3 migration, discovery isolated from activation, changed fingerprint, stable alias, removed models, failed snapshot rollback, existing pricing and wallet preservation')
