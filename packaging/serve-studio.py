"""Serve the static Studio build on a stable, local browser origin."""
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from functools import partial
import argparse
import mimetypes

class StudioHandler(SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header("Cross-Origin-Opener-Policy", "same-origin")
        self.send_header("Cross-Origin-Embedder-Policy", "require-corp")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Cache-Control", "no-cache")
        super().end_headers()

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=8765)
    args = parser.parse_args()
    mimetypes.add_type("application/wasm", ".wasm")
    mimetypes.add_type("text/javascript", ".js")
    root = Path(__file__).resolve().parents[1] / "web-built" / "editor"
    if not (root / "studio-sw.js").is_file():
        parser.error("Missing browser Studio build")
    with ThreadingHTTPServer(("127.0.0.1", args.port),
                             partial(StudioHandler, directory=str(root))) as server:
        print(f"Open http://localhost:{args.port} in your browser.", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
