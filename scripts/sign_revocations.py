#!/usr/bin/env python3
"""Offline signature over exact revocation payload; private key never enters build or deployment."""
import json, pathlib, re, subprocess, tempfile, time, sys
if len(sys.argv)!=4:raise SystemExit('usage: sign_revocations.py payload.json offline-ed25519.pem revocations.json')
payload,key,out=map(pathlib.Path,sys.argv[1:]);raw=payload.read_bytes();v=json.loads(raw);now=int(time.time())
assert v['protocol']=='3apes-revocations-v1' and type(v['epoch']) is int and v['epoch']>=0
assert v['not_before']<=now<v['not_after'] and 0<v['not_after']-v['not_before']<=86400
assert all(re.fullmatch(r'sha256:[0-9a-f]{64}',x) for x in v['revoked_image_digests'])
with tempfile.TemporaryDirectory() as d:
    sig=pathlib.Path(d)/'signature';subprocess.run(['openssl','pkeyutl','-sign','-inkey',str(key),'-rawin','-in',str(payload),'-out',str(sig)],check=True)
    assert len(sig.read_bytes())==64
    out.write_text(json.dumps({'payload_hex':raw.hex(),'signature_hex':sig.read_bytes().hex()},separators=(',',':'))+'\n')
