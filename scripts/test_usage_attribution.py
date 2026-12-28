#!/usr/bin/env python3
"""Exercise migration, durable attribution, retention, and settlement rollback."""
import pathlib, sqlite3
root = pathlib.Path(__file__).resolve().parents[1]
db = sqlite3.connect(':memory:')
db.execute('PRAGMA foreign_keys=ON')
for path in sorted((root/'backend/migrations').glob('000[1-3]*.sql')):
    db.executescript(path.read_text())
db.execute("INSERT INTO users(id,email,password_hash) VALUES('u','u@test','hash')")
db.execute("INSERT INTO wallets VALUES('u',1000000000,0)")
db.execute("INSERT INTO api_keys(id,user_id,name,hash,prefix) VALUES('k','u','Test key','hash','3a_')")
db.execute("INSERT INTO chats(id,user_id,title) VALUES('c','u','Test')")
db.execute("INSERT INTO models(alias,provider_id,name,capability,input_ceiling,output_ceiling) VALUES('m','mock','Mock','chat',100,100)")
db.execute("INSERT INTO prices(id,alias,provider_input,provider_output,customer_input,customer_output,markup_bps) VALUES('p','m',1,1,1,1,0)")
def insert(id, key=None, chat=None, source=None, settled=False):
    columns='id,user_id,key_id,chat_id,idem,alias,price_id,reserved,input_ceiling,output_ceiling,status,input_tokens,output_tokens,charge'
    values=[id,'u',key,chat,id,'m','p',20,100,100,'settled' if settled else 'reserved',10 if settled else None,5 if settled else None,15 if settled else None]
    if source is not None: columns+=',source';values.append(source)
    db.execute(f'INSERT INTO executions({columns}) VALUES({",".join("?" for _ in values)})',values)
insert('legacy-chat',chat='c',settled=True)
insert('legacy-api',key='k',settled=True)
insert('legacy-ambiguous',settled=True)
# Includes one previously pruned execution in addition to the three retained.
db.execute("INSERT INTO daily_usage VALUES('u',date('now'),'m',4,40,20,60)")
db.commit()
db.executescript((root/'backend/migrations/0004_usage_attribution.sql').read_text())
def totals():
    return dict(db.execute('SELECT source,SUM(charge) FROM daily_usage_attribution GROUP BY source'))
assert totals()=={'api':15,'chat':15,'unknown':30}
assert db.execute("SELECT balance,reserved FROM wallets").fetchone()==(1000000000,0)
for id,key,chat,source in [('new-chat',None,'c','chat'),('new-api','k',None,'api'),('new-play',None,None,'playground')]:
    insert(id,key,chat,source)
    db.execute("UPDATE executions SET status='settled' WHERE id=?",(id,))
    db.execute("UPDATE executions SET charge=15,input_tokens=10,output_tokens=5 WHERE id=?",(id,))
assert totals()=={'api':30,'chat':30,'playground':15,'unknown':30}
db.commit()
try:
    db.execute("UPDATE executions SET source='playground' WHERE id='new-chat'")
    raise AssertionError('Source mutation accepted')
except sqlite3.IntegrityError: db.rollback()
try:
    insert('invalid',source='api')
    raise AssertionError('Invalid source accepted')
except sqlite3.IntegrityError: db.rollback()
db.execute("DELETE FROM chats WHERE id='c'")
assert db.execute("SELECT source,chat_id FROM executions WHERE id='new-chat'").fetchone()==('chat',None)
db.execute("UPDATE api_keys SET revoked_at=unixepoch() WHERE id='k'")
db.execute("DELETE FROM executions WHERE status='settled'")
assert totals()=={'api':30,'chat':30,'playground':15,'unknown':30}
assert db.execute("SELECT SUM(charge) FROM daily_usage_attribution WHERE key_id='k'").fetchone()==(30,)
db.commit()
insert('rollback',source='playground')
db.execute("UPDATE executions SET status='settled',charge=15,input_tokens=10,output_tokens=5 WHERE id='rollback'")
db.rollback()
assert totals()=={'api':30,'chat':30,'playground':15,'unknown':30}
print('PASS: legacy residuals, durable source and key attribution, deletion/revocation/pruning, settlement rollback')
