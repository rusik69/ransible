#!/usr/bin/env python3
"""Tiny OIDC provider for tests: discovery + token endpoint. The auth code is "c-<nonce>"."""
import base64, json, sys, time
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs

PORT = int(sys.argv[1])
ISS = f"http://127.0.0.1:{PORT}"

def b64(d):
    return base64.urlsafe_b64encode(json.dumps(d).encode()).rstrip(b"=").decode()

class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def _json(self, code, d):
        b = json.dumps(d).encode()
        self.send_response(code); self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b)
    def do_GET(self):
        if self.path == "/.well-known/openid-configuration":
            self._json(200, {"issuer": ISS, "authorization_endpoint": ISS + "/authorize", "token_endpoint": ISS + "/token"})
        else:
            self._json(404, {})
    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        f = {k: v[0] for k, v in parse_qs(self.rfile.read(n).decode()).items()}
        if self.path != "/token" or not f.get("code", "").startswith("c-") or not f.get("code_verifier"):
            return self._json(400, {"error": "invalid_grant"})
        claims = {"iss": ISS, "aud": f.get("client_id"), "exp": int(time.time()) + 300,
                  "nonce": f["code"][2:], "preferred_username": "sso-user", "groups": ["admins"]}
        self._json(200, {"id_token": b64({"alg": "none"}) + "." + b64(claims) + ".sig", "access_token": "x"})

HTTPServer(("127.0.0.1", PORT), H).serve_forever()
