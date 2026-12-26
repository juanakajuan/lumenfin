"""Serve a private add-on and synthetic video on a test display."""

import json
import re
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from PyQt6.QtWidgets import QApplication

class Fixture(BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        if self.path == "/stremio/demo/token/manifest.json":
            response = {"id":"test.nightly","name":"AIOStreams Nightly", "resources":["stream","subtitles"], "types":["movie","series"], "idPrefixes":["tt"]}
        elif self.path == "/stremio/demo/token/stream/movie/tt0133093.json":
            response = {"streams":[{"name":"TorBox test", "description":"Synthetic clip", "url":base + "/resolve", "behaviorHints":{"proxyHeaders":{"request":{"X-Fixture":"ok"}}}}]}
            Path(sys.argv[1]).with_suffix(".streams-loaded").touch()
        elif self.path == "/stremio/demo/token/subtitles/movie/tt0133093.json":
            response = {"subtitles":[{"lang":"eng","url":base+"/demo.vtt"}]}
        elif self.path == "/demo.vtt":
            if self.headers.get("X-Fixture"):
                self.send_error(403)
                return
            self.reply(b"WEBVTT\n\n00:00:00.000 --> 00:00:08.000\nLumenfin subtitle check\n","text/vtt")
            Path(sys.argv[1]).with_suffix(".sub-loaded").touch()
            return
        elif self.path == "/resolve" and self.headers.get("X-Fixture")=="ok":
            self.send_response(302)
            self.send_header("Location", base + "/clip.mp4")
            self.end_headers()
            return
        elif self.path == "/clip.mp4":
            data = Path(sys.argv[1]).read_bytes()
            match = re.fullmatch(r"bytes=([0-9]{1,18})-", self.headers.get("Range", ""))
            if match is None:
                self.reply(data, "video/mp4")
                return
            start = int(match[1])
            if start >= len(data):
                self.send_error(416)
                return
            self.send_response(206)
            self.send_header("Content-Range", f"bytes {start}-{len(data)-1}/{len(data)}")
            self.send_header("Content-Type", "video/mp4")
            self.send_header("Content-Length", str(len(data) - start))
            self.end_headers()
            try:
                self.wfile.write(data[start:])
            except (BrokenPipeError, ConnectionResetError):
                return
            return
        else:
            self.send_error(404)
            return
        self.reply(json.dumps(response).encode(),"application/json")

    def reply(self,data:bytes,mime:str) -> None:
        self.send_response(200)
        self.send_header("Content-Type",mime)
        self.send_header("Content-Length",str(len(data)))
        self.end_headers()
        self.wfile.write(data)

server = ThreadingHTTPServer(("127.0.0.1",0),Fixture)
base = f"http://127.0.0.1:{server.server_port}"
threading.Thread(target=server.serve_forever,daemon=True).start()
app = QApplication([])
app.clipboard().setText(base+"/stremio/demo/token/manifest.json")
Path(sys.argv[1]).with_suffix(".ready").touch()
app.exec()
