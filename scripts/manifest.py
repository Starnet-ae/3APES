#!/usr/bin/env python3
"""Offline Ed25519 manifest tooling. Signature covers exact file bytes, not reserialized JSON."""
import argparse,json,subprocess,re,time,pathlib
p=argparse.ArgumentParser();p.add_argument('action',choices=['sign','verify']);p.add_argument('manifest');p.add_argument('key');p.add_argument('signature');a=p.parse_args()
m=json.loads(pathlib.Path(a.manifest).read_bytes())
assert m['protocol']=='3apes-release-v1'
assert re.fullmatch(r'sha256:[0-9a-f]{64}',m['image_digest'])
assert all(re.fullmatch(r'[0-9a-f]{96}',m[k]) for k in ['mrtd','rtmr0','rtmr1','rtmr2','rtmr3'])
assert m['debug_allowed'] is False and m['tcb_status']=='UpToDate'
assert m['not_before']<=int(time.time())<m['not_after']
if a.action=='sign':subprocess.run(['openssl','pkeyutl','-sign','-inkey',a.key,'-rawin','-in',a.manifest,'-out',a.signature],check=True)
else:subprocess.run(['openssl','pkeyutl','-verify','-pubin','-inkey',a.key,'-rawin','-in',a.manifest,'-sigfile',a.signature],check=True)
