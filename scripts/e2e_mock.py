#!/usr/bin/env python3
"""End-to-end test with local untrusted mock (requires running Rust server and mock).
Env: THREEAPES_API_URL, THREEAPES_ADMIN_EMAIL, THREEAPES_ADMIN_PASSWORD.
Uses demo user (admin) and grants only to itself. Never point at production.
"""
import os, json, urllib.request, urllib.error, urllib.parse, uuid
BASE=os.getenv('THREEAPES_API_URL','http://127.0.0.1:8080').rstrip('/')
EMAIL=os.environ['THREEAPES_ADMIN_EMAIL']
PASSWORD=os.environ['THREEAPES_ADMIN_PASSWORD']
assert BASE.startswith('http://127.0.0.1:') or BASE.startswith('http://localhost:'), 'test only for localhost'
def call(path, method='GET', payload=None, token='',headers=None):
    h={'Content-Type':'application/json',**(headers or {})}
    if token:h['Authorization']='Bearer '+token
    data=json.dumps(payload).encode() if payload is not None else None
    r=urllib.request.Request(BASE+path,data=data,method=method,headers=h)
    try:
        with urllib.request.urlopen(r,timeout=15) as resp:return resp.status,json.load(resp)
    except urllib.error.HTTPError as e:
        return e.code,json.loads(e.read())
status, login=call('/api/auth/login','POST',{'email':EMAIL,'password':PASSWORD});assert status==200,(status,login)
sess=login['token']; print('Login OK')
status,catalog=call('/api/admin/models/refresh','POST',{},sess);assert status==200,(status,catalog)
status,models=call('/api/admin/models',token=sess);assert status==200 and models['models'],(status,models)
id=next(m['id'] for m in models['models'] if m['provider_id']=='mock/text-chat')
status,_=call('/api/admin/models/'+urllib.parse.quote(id,safe=''),'PUT',{'display_name':'3apes Demo Chat','capability':'chat','enabled':True,'max_input_tokens':1000,'max_output_tokens':100,'provider_caps_verified':True},sess);assert status==200,status
status,pr=call('/api/admin/models/'+urllib.parse.quote(id,safe='')+'/price','POST',{'provider_input_rate':500000000,'provider_output_rate':1500000000,'markup_bps':2000},sess);assert status==200,(status,pr)
status,u=call('/api/auth/me',token=sess);assert status==200
status,g=call('/api/admin/credits/grant','POST',{'user_id':u['id'],'amount_units':10000000000,'reason':'DEVELOPMENT MOCK','idempotency_key':str(uuid.uuid4())},sess);assert status==200,(status,g)
status,k=call('/api/keys','POST',{'label':'mock test'},sess);assert status==200,(status,k)
status,res=call('/v1/chat/completions','POST',{'model':id,'messages':[{'role':'user','content':'hi'}],'stream':False,'max_tokens':32},k['key']);assert status==200,(status,res)
assert res.get('usage',{}).get('completion_tokens')==17
status,bal=call('/api/wallet',token=sess);assert status==200,(status,bal)
assert bal['reserved_units']==0 and bal['balance_units']<10000000000
status,illegal=call('/api/keys',token=k['key']);assert status==401,(status,illegal)
print('Mock E2E passed: account, catalog, price, grant, key, inference, charge, key isolation.')
