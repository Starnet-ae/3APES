"""Run: python -m unittest discover -s tests -v
Tests the actual schema and its prepaid billing invariants without Rust dependencies.
These tests are NOT a replacement for cargo test/integration/hardware testing.
"""
import os
from pathlib import Path
import sqlite3
import tempfile
import threading
import unittest

ROOT=Path(__file__).resolve().parents[1]
DDL=(ROOT/'backend/migrations/0001_init.sql').read_text()

class Invariants(unittest.TestCase):
    def setUp(self):
        self.dir=tempfile.TemporaryDirectory()
        self.path=os.path.join(self.dir.name,'wallet.db')
        self.db=sqlite3.connect(self.path)
        self.db.execute('PRAGMA foreign_keys=ON')
        self.db.executescript(DDL)
        self.db.execute("INSERT INTO users(id,email,password_hash,role,created_at) VALUES('u','u@example.com','hashed','user',1)")
        self.db.execute("INSERT INTO wallets(user_id,balance_units,reserved_units) VALUES('u',10000,0)")
        self.db.commit()
    def tearDown(self):
        self.db.close();self.dir.cleanup()
    def test_wallet_balance_constraints(self):
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("UPDATE wallets SET reserved_units=12000 WHERE user_id='u'")
        self.db.rollback()
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("UPDATE wallets SET balance_units=-1 WHERE user_id='u'")
        self.db.rollback()
    def test_concurrent_reservations_cannot_overspend(self):
        barrier=threading.Barrier(3)
        results=[]
        def reserve():
            conn=sqlite3.connect(self.path,timeout=3)
            conn.execute('PRAGMA busy_timeout=3000')
            barrier.wait()
            with conn:
                cur=conn.execute("UPDATE wallets SET reserved_units=reserved_units+7000 WHERE user_id='u' AND balance_units-reserved_units>=7000")
                results.append(cur.rowcount)
            conn.close()
        t1=threading.Thread(target=reserve);t2=threading.Thread(target=reserve)
        t1.start();t2.start();barrier.wait();t1.join();t2.join()
        self.assertEqual(sorted(results),[0,1])
        self.assertEqual(self.db.execute("SELECT reserved_units FROM wallets WHERE user_id='u'").fetchone()[0],7000)
    def test_credit_idempotency_rolls_back_wallet(self):
        def grant(key):
            try:
                with self.db:
                    self.db.execute("UPDATE wallets SET balance_units=balance_units+2000 WHERE user_id='u'")
                    self.db.execute("INSERT INTO credit_ledger(id,user_id,kind,amount_units,reason,idempotency_key,created_at) VALUES(?, 'u','grant',2000,'test',?,1)",(key,key))
                return True
            except sqlite3.IntegrityError:
                return False
        self.assertTrue(grant('key-A'))
        self.assertFalse(grant('key-A'))
        self.assertEqual(self.db.execute("SELECT balance_units FROM wallets WHERE user_id='u'").fetchone()[0],12000)
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM credit_ledger").fetchone()[0],1)
    def test_foreign_key_wallet_rejects_unknown_user(self):
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("INSERT INTO wallets(user_id) VALUES('unknown')")
        self.db.rollback()
    def test_unique_inference_idempotency_scope(self):
        self.db.execute("INSERT INTO models(id,provider_id,display_name,last_seen_at,enabled,provider_caps_verified,max_input_tokens,max_output_tokens) VALUES('m','upstream','Model',1,1,1,100,10)")
        self.db.execute("INSERT INTO model_prices(id,model_id,version,provider_input_rate,provider_output_rate,markup_bps,customer_input_rate,customer_output_rate,actor_user_id,created_at) VALUES('p','m',1,100,200,0,100,200,'u',1)")
        q="INSERT INTO inference_requests(id,user_id,model_id,price_id,input_rate_snapshot,output_rate_snapshot,provider_input_rate_snapshot,provider_output_rate_snapshot,reserved_units,status,created_at,idempotency_scope) VALUES(?, 'u','m','p',100,200,100,200,1000,'reserved',1,'idem-1')"
        self.db.execute(q,('req1',))
        with self.assertRaises(sqlite3.IntegrityError):self.db.execute(q,('req2',))
        self.db.rollback()
if __name__=='__main__':unittest.main()
