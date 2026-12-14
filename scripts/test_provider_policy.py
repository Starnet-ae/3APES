#!/usr/bin/env python3
"""Synthetic offline signer tests. No fake policy artifacts are retained."""
import copy, json, pathlib, tempfile, time, subprocess, sys
from provider_policy import validate
now=int(time.time()); session='a'*64
p={'protocol':'3apes-provider-policy-v2','not_before':now-60,'not_after':now+3600,'compose_hash':'b'*64,'app_id':'c'*40,'kms_root':'d'*66,'session_ids':[session],'models':{'fixture/chat':{'capability':'chat','input_ceiling':8192,'output_ceiling':2048,'provider_input':1,'provider_output':2,'evidence_ref':'synthetic-only','all_billable_units_covered':True,'catalog_sha256':'e'*64,'session_ids':[session]}}}
validate(p); discovery=copy.deepcopy(p);discovery['models']={};discovery['session_ids']=[];validate(discovery)
for field,value in [('session_ids',['f'*64]),('all_billable_units_covered',False),('catalog_sha256','bad'),('capability','audio'),('input_ceiling',True),('provider_input',-1),('evidence_ref','')]:
    bad=copy.deepcopy(p);bad['models']['fixture/chat'][field]=value
    try:validate(bad)
    except ValueError:continue
    raise AssertionError(field)
with tempfile.TemporaryDirectory() as d:
    d=pathlib.Path(d);priv=d/'signer.pem';pub=d/'public.pem';policy=d/'policy.json';sig=d/'sig';policy.write_text(json.dumps(p))
    subprocess.run(['openssl','genpkey','-algorithm','ED25519','-out',str(priv)],check=True,capture_output=True)
    subprocess.run(['openssl','pkey','-in',str(priv),'-pubout','-out',str(pub)],check=True,capture_output=True)
    cmd=[sys.executable,str(pathlib.Path(__file__).with_name('provider_policy.py'))]
    subprocess.run(cmd+['sign',str(policy),'--key',str(priv),'--signature',str(sig),'--confirm-reviewed'],check=True,capture_output=True)
    subprocess.run(cmd+['verify',str(policy),'--key',str(pub),'--signature',str(sig)],check=True,capture_output=True)
    policy.write_text(policy.read_text()+'\n')
    assert subprocess.run(cmd+['verify',str(policy),'--key',str(pub),'--signature',str(sig)],capture_output=True).returncode!=0
print('PASS: discovery-only policy, invalid model policies rejected, offline Ed25519 signature, modified policy rejected')
