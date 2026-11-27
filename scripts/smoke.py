#!/usr/bin/env python3
"""Conservative HTTP smoke test; never logs credentials.
Usage: THREEAPES_API_URL=http://localhost:8080 python scripts/smoke.py
Optionally set THREEAPES_SESSION_TOKEN (never commit). Tests only read endpoints.
"""
import json,os,sys,urllib.request,urllib.error
base=os.getenv('THREEAPES_API_URL','http://localhost:8080').rstrip('/')
token=os.getenv('THREEAPES_SESSION_TOKEN','')
def get(path,authorized=False):
    headers={'Accept':'application/json'}
    if authorized:
        if not token: print('SKIP',path,'(no session token)');return None
        headers['Authorization']='Bearer '+token
    req=urllib.request.Request(base+path,headers=headers)
    try:
        with urllib.request.urlopen(req,timeout=10) as x:
            body=json.load(x)
            print('OK',path,'HTTP',x.status)
            return body
    except urllib.error.HTTPError as ex:
        print('FAIL',path,'HTTP',ex.code)
        return None
health=get('/healthz')
security=get('/api/security/status')
if not health or not security:sys.exit(1)
if security.get('attestation_verified') is not False:raise SystemExit('Unsafe verification claim')
get('/api/auth/me',authorized=True)
get('/api/wallet',authorized=True)
get('/api/models',authorized=True)
print('Smoke test complete. No inference or credits modified.')
