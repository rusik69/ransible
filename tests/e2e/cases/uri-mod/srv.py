import http.server, json
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self,*a): pass
    def _send(self, code, body, ctype="application/json", extra=None):
        b = body.encode()
        self.send_response(code); self.send_header("Content-Type", ctype); self.send_header("Content-Length", str(len(b)))
        for k,v in (extra or {}).items(): self.send_header(k,v)
        self.end_headers()
        if self.command != "HEAD": self.wfile.write(b)
    def do_GET(self):
        if self.path == "/json": self._send(200, json.dumps({"a": 1, "b": [1,2]}))
        elif self.path == "/text": self._send(200, "hello text\n", "text/plain")
        elif self.path == "/redir": self._send(302, "", "text/plain", {"Location": "/json"})
        elif self.path == "/auth":
            ok = self.headers.get("Authorization", "").startswith("Basic ")
            self._send(200 if ok else 401, "{}", extra=None if ok else {"WWW-Authenticate": 'Basic realm="x"'})
        elif self.path == "/file.txt": self._send(200, "file body\n", "text/plain", {"ETag": '"abc"'})
        else: self._send(404, json.dumps({"err": "nf"}))
    do_HEAD = do_GET
    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0)); body = self.rfile.read(n).decode()
        self._send(201, json.dumps({"ctype": self.headers.get("Content-Type"), "body": body, "x": self.headers.get("X-Test")}))
    do_PUT = do_POST
http.server.HTTPServer(("127.0.0.1", 8099), H).serve_forever()
