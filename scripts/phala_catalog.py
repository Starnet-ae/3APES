#!/usr/bin/env python3
"""Read the filtered catalog through an already running, approved PAP inside the CVM.
The key stays in a local file. This does not independently approve any model.
"""
import argparse,json,pathlib,urllib.request
p=argparse.ArgumentParser();p.add_argument('--key-file',required=True);p.add_argument('--output',required=True);a=p.parse_args()
key=pathlib.Path(a.key_file).read_text().strip()
if not key or len(key)>8192: raise SystemExit('invalid credential file')
class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self,*args,**kwargs): return None
opener=urllib.request.build_opener(urllib.request.ProxyHandler({}),NoRedirect())
req=urllib.request.Request('http://127.0.0.1:4180/v1/models?tee=true&zdr=true',headers={'Authorization':'Bearer '+key})
with opener.open(req,timeout=30) as r:
    raw=r.read(16*1024*1024+1)
    if len(raw)>16*1024*1024: raise SystemExit('catalog too large')
    body=json.loads(raw)
if not isinstance(body.get('data'),list): raise SystemExit('invalid catalog schema')
with open(a.output,'x') as out: json.dump(body,out,indent=2)
print(f"Observed {len(body['data'])} catalog entries; review in the 3apes admin page for exact fingerprints.")
