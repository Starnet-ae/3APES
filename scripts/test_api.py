#!/usr/bin/env python3
"""Starts the compiled Rust backend against a temporary DB and tests mock mode."""
import concurrent.futures, json, os, pathlib, socket, subprocess, tempfile, time, urllib.request, urllib.error, uuid
ROOT=pathlib.Path(__file__).resolve().parents[1]
with socket.socket() as sock:
    sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
base=f'http://127.0.0.1:{port}'
def req(path,body=None,token=None,method=None,expected=200,idem=None,raw=False):
    headers={'Content-Type':'application/json'}
    if token:headers['Authorization']='Bearer '+token
    if idem:headers['Idempotency-Key']=idem
    r=urllib.request.Request(base+path, json.dumps(body).encode() if body is not None else None, headers, method=method)
    try:
        with urllib.request.urlopen(r,timeout=20) as response: status=response.status; data=response.read().decode()
    except urllib.error.HTTPError as e:status=e.code;data=e.read().decode()
    assert status==expected,(path,status,expected,data[:200])
    return data if raw else json.loads(data)
with tempfile.TemporaryDirectory() as tmp:
    env={**os.environ,'APP_MODE':'development','BIND_ADDRESS':f'127.0.0.1:{port}','PUBLIC_ORIGIN':'http://localhost:5173','SQLITE_PATH':tmp+'/test.db','SIGNUP_ENABLED':'true','LIVE_PROVIDER_DEV':'false','BOOTSTRAP_ADMIN_EMAIL':'admin@example.test','BOOTSTRAP_ADMIN_PASSWORD':'long-test-admin-password'}
    subprocess.run(['cargo','build','--locked','--manifest-path',str(ROOT/'backend/Cargo.toml')],check=True)
    p=subprocess.Popen([str(ROOT/'backend/target/debug/threeapes')],env=env,cwd=tmp)
    try:
        for _ in range(100):
            try:req('/healthz');break
            except (OSError,urllib.error.URLError):time.sleep(.1)
        else:raise RuntimeError('Backend failed to start')
        assert req('/api/security/status')['production_ready'] is False
        admin=req('/api/login',{'email':'admin@example.test','password':'long-test-admin-password'})['token']
        user=req('/api/register',{'email':'user@example.test','password':'long-test-user-password'})['token']
        other=req('/api/register',{'email':'other@example.test','password':'long-test-other-password'})['token']
        uid=req('/api/session',token=user)['id']
        k=req('/api/keys',{'name':'test'},user);key=k['key']
        for path in ['/api/chats','/api/keys','/api/admin/users','/api/session']:
            req(path,token=key,expected=401)
        req('/v1/models',token=user,expected=401)
        req('/api/admin/users',token=user,expected=403)
        req('/api/admin/catalog',token=user,expected=403)
        req('/api/admin/catalog',token=key,expected=401)
        catalog=req('/api/admin/catalog',token=admin);assert len(catalog)==1 and catalog[0]['present']
        req('/api/admin/catalog/activate',{'markup_bps':2000,'confirmation':'activate-new-approved-chat-models'},admin,expected=400)
        alias=req('/v1/models',token=key)['data'][0]['id']
        body={'model':alias,'messages':[{'role':'user','content':'test prompt never persisted'}],'max_tokens':128}
        req('/v1/chat/completions',body,key,expected=402)
        grant={'user_id':uid,'amount':1000000000,'reason':'test grant','reference':'test-1'}
        req('/api/admin/grants',grant,admin);req('/api/admin/grants',grant,admin,expected=409)
        chat=req('/api/chats',{'title':'Test'},user)['id']
        req(f'/api/chats/{chat}/messages',token=other,expected=404)
        out=req('/v1/chat/completions',body,key,idem='once');assert out['usage']['total_tokens']>0
        req('/v1/chat/completions',body,key,idem='once',expected=409)
        events=req(f'/api/chats/{chat}/messages',{'model':alias,'content':'chat test'},user,raw=True);assert '[DONE]' in events
        msgs=req(f'/api/chats/{chat}/messages',token=user);assert len(msgs)==2 and all(m['status']=='complete' for m in msgs)
        events=req('/v1/chat/completions',{**body,'stream':True},key,raw=True);assert '[DONE]' in events
        usage=req('/api/usage',token=user);assert usage['reserved']==0 and usage['balance']<1000000000
        assert len(usage['requests'])==3 and all(r['status']=='settled' for r in usage['requests'])
        import sqlite3
        db=sqlite3.connect(tmp+'/test.db');assert not db.execute("SELECT content FROM messages WHERE content LIKE '%test prompt never persisted%'").fetchall();assert db.execute("SELECT COUNT(*) FROM ledger WHERE kind='charge'").fetchone()[0]==3;db.close()
        req('/api/playground',body,user)
        attributed=req('/api/usage',token=user)
        assert {r['source'] for r in attributed['requests']}=={'api','chat','playground'}
        assert sum(r['requests'] for r in attributed['daily_attribution'])==4
        assert sum(r['charge'] for r in attributed['daily_attribution'])==sum(r['charge'] for r in attributed['requests'])
        scoped=req('/v1/usage',token=key)
        assert len(scoped['requests'])==2 and all(r['key_id']==k['id'] and r['source']=='api' for r in scoped['requests'])
        assert sum(r['requests'] for r in scoped['daily_attribution'])==2
        assert not req('/api/usage',token=other)['daily_attribution']
        req(f'/api/chats/{chat}',token=user,method='DELETE')
        assert any(r['source']=='chat' for r in req('/api/usage',token=user)['requests'])
        print('PASS: usage attribution, key isolation, chat deletion and shared charges')
        req('/api/keys/'+k['id'],token=user,method='DELETE');req('/v1/models',token=key,expected=401)
        req('/api/logout',{},user);req('/api/session',token=user,expected=401)
        print('PASS: auth separation, ownership, strict credit, grant and inference idempotency, stream and nonstream, usage, no API prompt persistence, revocation')
    finally:p.terminate();p.wait(timeout=10)
    prod=subprocess.run([str(ROOT/'backend/target/debug/threeapes')],env={**env,'APP_MODE':'production'},cwd=tmp,capture_output=True,timeout=5)
    assert prod.returncode!=0,'Production must fail closed'
    print('PASS: production release gate')
