#!/usr/bin/env python3
"""DEVELOPMENT ONLY. Not Phala, not TEE, not confidential.
Run: python scripts/mock_phala.py
Set backend PHALA_API_BASE_URL=http://127.0.0.1:8099/v1 for local tests.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json, os

class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        # Never log raw prompts; fixed request metadata only.
        print('mock provider request', self.command, self.path)
    def send_json(self, value, code=200):
        body=json.dumps(value).encode()
        self.send_response(code)
        self.send_header('Content-Type','application/json')
        self.send_header('Content-Length',str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_GET(self):
        if self.path=='/v1/models':
            self.send_json({'object':'list','data':[{'id':'mock/text-chat','object':'model'}]})
        else: self.send_json({'error':'not found'},404)
    def do_POST(self):
        if self.path!='/v1/chat/completions':return self.send_json({'error':'not found'},404)
        length=int(self.headers.get('Content-Length','0'))
        if length>1024*1024:return self.send_json({'error':'too large'},413)
        try:data=json.loads(self.rfile.read(length))
        except (ValueError,UnicodeDecodeError):return self.send_json({'error':'invalid json'},400)
        if data.get('model')!='mock/text-chat':return self.send_json({'error':'unknown model'},404)
        answer='Hello from the **UNTRUSTED development mock**, not a TEE model.'
        usage={'prompt_tokens':12,'completion_tokens':17,'total_tokens':29}
        if not data.get('stream'):
            return self.send_json({'id':'mock-completion','object':'chat.completion','model':data['model'],'choices':[{'index':0,'message':{'role':'assistant','content':answer},'finish_reason':'stop'}],'usage':usage})
        self.send_response(200)
        self.send_header('Content-Type','text/event-stream')
        self.send_header('Cache-Control','no-cache')
        self.end_headers()
        chunks=[
          {'id':'mock-stream','choices':[{'index':0,'delta':{'content':answer},'finish_reason':None}]},
          {'id':'mock-stream','choices':[{'index':0,'delta':{},'finish_reason':'stop'}]},
          {'id':'mock-stream','choices':[],'usage':usage},
        ]
        for chunk in chunks:
            self.wfile.write(('data: '+json.dumps(chunk)+'\n\n').encode());self.wfile.flush()
        self.wfile.write(b'data: [DONE]\n\n');self.wfile.flush()

if __name__=='__main__':
    port=int(os.environ.get('MOCK_PHALA_PORT','8099'))
    print('UNTRUSTED MOCK PROVIDER running on 127.0.0.1:',port,sep='')
    ThreadingHTTPServer(('127.0.0.1',port),Handler).serve_forever()
