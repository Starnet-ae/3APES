#!/usr/bin/env python3
"""Cross-runtime AES-GCM frame format check (not full HPKE or TDX integration)."""
import json,subprocess
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
key=bytes([7])*32; aad=b'3apes/response/v2/ch/req/0/1'; nonce=bytes(12)
ct=AESGCM(key).encrypt(nonce,b'hi',aad)
js=r'''const v=JSON.parse(process.argv[1]);(async()=>{const k=await crypto.subtle.importKey('raw',Buffer.from(v.key,'hex'),'AES-GCM',false,['decrypt']);const args={name:'AES-GCM',iv:new Uint8Array(12),additionalData:Buffer.from('3apes/response/v2/ch/req/0/1')};const ct=Buffer.from(v.ct,'hex');if(Buffer.from(await crypto.subtle.decrypt(args,k,ct)).toString()!=='hi')throw Error('frame mismatch');for(const label of ['3apes/response/v2/ch/req/0/2','3apes/response/v2/ch/req/1/1','3apes/response/v2/ch/other/0/1']){let rejected=false;try{await crypto.subtle.decrypt({...args,additionalData:Buffer.from(label)},k,ct)}catch{rejected=true}if(!rejected)throw Error('tamper accepted')}console.log('PASS: Python AES-GCM to Node WebCrypto, wrong kind/sequence/request rejected')})().catch(e=>{console.error(e);process.exit(1)})'''
subprocess.run(['node','-e',js,json.dumps({'key':key.hex(),'ct':ct.hex()})],check=True)
