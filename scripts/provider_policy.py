#!/usr/bin/env python3
"""Offline validation/signing for exact V3 provider policy bytes. Validation is not evidence review."""
import argparse,json,pathlib,re,subprocess,time

def check(condition,message):
    if not condition: raise ValueError(message)
def hexlen(v,n): return isinstance(v,str) and re.fullmatch('[0-9a-f]{%d}'%n,v) is not None
def integer(v,lo,hi): return type(v) is int and lo<=v<=hi
def unique(pairs):
    obj={}
    for k,v in pairs:
        check(k not in obj,'duplicate JSON key'); obj[k]=v
    return obj
def validate(p):
    check(set(p)=={'protocol','not_before','not_after','compose_hash','app_id','kms_root','session_ids','models'},'unexpected policy fields')
    check(p['protocol']=='3apes-provider-policy-v2','invalid protocol')
    check(integer(p['not_before'],0,2**63-1) and integer(p['not_after'],0,2**63-1) and p['not_before']<=int(time.time())<p['not_after'],'invalid validity')
    check(hexlen(p['compose_hash'],64) and hexlen(p['app_id'],40) and hexlen(p['kms_root'],66),'invalid gateway trust anchors')
    sessions=p['session_ids'];models=p['models']
    check(isinstance(sessions,list) and len(sessions)<=1024 and all(hexlen(x,64) for x in sessions) and len(set(sessions))==len(sessions),'invalid sessions')
    check(isinstance(models,dict) and (not models or sessions),'model policies require sessions')
    for pid,b in models.items():
        check(isinstance(pid,str) and 0<len(pid.encode())<=200,'invalid model id')
        check(set(b)=={'capability','input_ceiling','output_ceiling','provider_input','provider_output','evidence_ref','all_billable_units_covered','catalog_sha256','session_ids'},'unexpected model policy fields')
        check(b['capability']=='chat' and hexlen(b['catalog_sha256'],64),'invalid capability or catalog fingerprint')
        check(integer(b['input_ceiling'],1,2_000_000) and integer(b['output_ceiling'],1,100_000),'invalid ceilings')
        check(all(integer(b[k],0,1_000_000_000_000) for k in ['provider_input','provider_output']),'invalid rates')
        check(b['all_billable_units_covered'] is True and isinstance(b['evidence_ref'],str) and b['evidence_ref'].strip(),'reviewed evidence required')
        check(isinstance(b['session_ids'],list) and bool(b['session_ids']) and all(x in sessions for x in b['session_ids']),'unapproved model session')

def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('action',choices=['validate','sign','verify']);parser.add_argument('policy');parser.add_argument('--key');parser.add_argument('--signature');parser.add_argument('--confirm-reviewed',action='store_true');a=parser.parse_args()
    path=pathlib.Path(a.policy);raw=path.read_bytes();check(len(raw)<=4*1024*1024,'policy too large');validate(json.loads(raw,object_pairs_hook=unique))
    if a.action!='validate':
        check(a.key and a.signature,'key and signature required')
        if a.action=='sign':
            check(a.confirm_reviewed,'offline review confirmation required');check(not pathlib.Path(a.signature).exists(),'refusing to overwrite signature')
            signature=subprocess.run(['openssl','pkeyutl','-sign','-inkey',a.key,'-rawin','-in',str(path)],check=True,capture_output=True).stdout
            check(len(signature)==64,'expected Ed25519 signature');
            with open(a.signature,'xb') as f:f.write(signature)
        else:
            check(pathlib.Path(a.signature).stat().st_size==64,'invalid signature size');subprocess.run(['openssl','pkeyutl','-verify','-pubin','-inkey',a.key,'-rawin','-in',str(path),'-sigfile',a.signature],check=True)
    print('Policy shape accepted; independent evidence review remains mandatory.')
if __name__=='__main__': main()
