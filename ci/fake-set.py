"""A stand-in for the studio's Artifact Keeper generic set, for ci/publish-test.sh.

GET /download/<path> reads anonymously; PUT /artifacts/<path> writes once (409 when the path is
held), DELETE /artifacts/<path> takes it back; both need `Authorization: Bearer <token>`.
`<dir>/fail` names `METHOD path status` lines answered once each instead (a 503 to retry, a 401).
Usage: python3 fake-set.py <dir> <token> <port-file>
"""

import http.server
import os
import sys

ROOT, TOKEN, PORT_FILE = sys.argv[1], sys.argv[2], sys.argv[3]
FILES = os.path.join(ROOT, "files")
os.makedirs(FILES, exist_ok=True)


def scripted(method, path):
    """A status scripted for this request, consumed once."""
    fail = os.path.join(ROOT, "fail")
    if not os.path.exists(fail):
        return None
    with open(fail) as f:
        lines = f.read().splitlines()
    for i, line in enumerate(lines):
        m, p, status = line.split()
        if m == method and p == path:
            del lines[i]
            with open(fail, "w") as f:
                f.write("\n".join(lines) + ("\n" if lines else ""))
            return int(status)
    return None


class Set(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        with open(os.path.join(ROOT, "requests.log"), "a") as f:
            f.write("%s %s\n" % (self.command, self.path))

    def answer(self, status, body=b""):
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def held(self, prefix):
        if not self.path.startswith(prefix):
            return None
        rel = self.path[len(prefix):]
        if ".." in rel.split("/") or not rel:
            return None
        return rel, os.path.join(FILES, rel)

    def authorized(self):
        return self.headers.get("Authorization") == "Bearer " + TOKEN

    def do_GET(self):
        found = self.held("/download/")
        if not found:
            return self.answer(404)
        status = scripted("GET", found[0])
        if status:
            return self.answer(status)
        if not os.path.isfile(found[1]):
            return self.answer(404)
        with open(found[1], "rb") as f:
            self.answer(200, f.read())

    def do_PUT(self):
        found = self.held("/artifacts/")
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if not found:
            return self.answer(404)
        status = scripted("PUT", found[0])
        if status:
            return self.answer(status)
        if not self.authorized():
            return self.answer(401)
        if os.path.exists(found[1]):
            return self.answer(409)
        os.makedirs(os.path.dirname(found[1]), exist_ok=True)
        with open(found[1], "wb") as f:
            f.write(body)
        self.answer(201)

    def do_DELETE(self):
        found = self.held("/artifacts/")
        if not found:
            return self.answer(404)
        if not self.authorized():
            return self.answer(401)
        if not os.path.exists(found[1]):
            return self.answer(404)
        os.remove(found[1])
        self.answer(204)


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Set)
with open(PORT_FILE, "w") as f:
    f.write(str(server.server_address[1]))
server.serve_forever()
