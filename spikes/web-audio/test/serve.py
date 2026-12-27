"""Serves out/ on localhost, never from a cache: python3 test/serve.py 8091"""
import functools, http.server, pathlib, sys

class Fresh(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header("Cache-Control", "no-store")
        super().end_headers()
    def log_message(self, *a):
        pass

out = pathlib.Path(__file__).parent.parent / "out"
http.server.ThreadingHTTPServer(("0.0.0.0", int(sys.argv[1])), functools.partial(Fresh, directory=out)).serve_forever()
