#!/usr/bin/env python3
"""Local HTTP/1.1 Stremio + Matroska (.mkv) fixture server for Lumenfin iOS verification.

Runs on the macOS build/simulator host (`apple`) on 127.0.0.1:<port> (default ephemeral 0).
Supports HTTP/1.1 `Accept-Ranges: bytes` and `206 Partial Content` on `/clip.mkv` (SDR)
and optional `/clip-hdr10.mkv` (HDR10 10-bit PQ).
"""

from __future__ import annotations

import argparse
import json
import os
import signal
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

CHUNK_SIZE = 65536
FIXTURE_MOVIE_ID = "tt9999001"
FIXTURE_MOVIE_NAME = "Fixture MKV Test"


class FixtureServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(
        self,
        server_address: tuple[str, int],
        mkv_path: Path,
        hdr_mkv_path: Path | None = None,
    ) -> None:
        self.mkv_path = mkv_path
        self.mkv_size = mkv_path.stat().st_size
        self.hdr_mkv_path = hdr_mkv_path
        self.hdr_mkv_size = hdr_mkv_path.stat().st_size if hdr_mkv_path is not None else 0
        self._mkv_routes: dict[str, tuple[Path, int]] = {
            "/clip.mkv": (self.mkv_path, self.mkv_size),
        }
        if hdr_mkv_path is not None:
            self._mkv_routes["/clip-hdr10.mkv"] = (hdr_mkv_path, self.hdr_mkv_size)
        self._lock = threading.Lock()
        self._requests: list[dict[str, Any]] = []
        super().__init__(server_address, FixtureRequestHandler)

    def resolve_mkv(self, path: str) -> tuple[Path, int] | None:
        return self._mkv_routes.get(path)

    def record_request(
        self,
        method: str,
        path: str,
        status: int,
        range_header: str | None,
    ) -> None:
        with self._lock:
            self._requests.append(
                {
                    "method": method,
                    "path": path,
                    "status": status,
                    "range": range_header,
                }
            )

    def snapshot_requests(self) -> list[dict[str, Any]]:
        with self._lock:
            return list(self._requests)


def parse_byte_range(range_header: str, file_size: int) -> tuple[int, int] | None:
    """Parse a single HTTP byte range header against file_size.

    Returns (start, end) inclusive, or None if the range is invalid or unsatisfiable.
    """
    if file_size <= 0:
        return None
    header = range_header.strip()
    if not header.lower().startswith("bytes="):
        return None
    spec = header[6:].split(",", 1)[0].strip()
    if "-" not in spec:
        return None
    start_str, end_str = spec.split("-", 1)
    start_str = start_str.strip()
    end_str = end_str.strip()

    try:
        if start_str == "":
            suffix = int(end_str)
            if suffix <= 0:
                return None
            start = max(0, file_size - suffix)
            end = file_size - 1
        else:
            start = int(start_str)
            if start < 0 or start >= file_size:
                return None
            if end_str == "":
                end = file_size - 1
            else:
                end = int(end_str)
                if end < start:
                    return None
                end = min(end, file_size - 1)
    except ValueError:
        return None

    return (start, end)


class FixtureRequestHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server: FixtureServer

    def log_message(self, format: str, *args: Any) -> None:
        return

    def _send_json(
        self,
        status: int,
        payload: Any,
        *,
        record: bool = True,
        head_only: bool = False,
    ) -> None:
        body = json.dumps(payload, separators=(",", ":")).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if not head_only:
            try:
                self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                pass
        if record:
            self.server.record_request(
                self.command,
                urlparse(self.path).path,
                status,
                self.headers.get("Range"),
            )

    def _send_mkv(self, mkv_path: Path, file_size: int, *, head_only: bool) -> None:
        range_header = self.headers.get("Range")
        path = urlparse(self.path).path

        if range_header is not None:
            parsed = parse_byte_range(range_header, file_size)
            if parsed is None:
                self.send_response(416)
                self.send_header("Content-Range", f"bytes */{file_size}")
                self.send_header("Content-Length", "0")
                self.send_header("Accept-Ranges", "bytes")
                self.end_headers()
                self.server.record_request(self.command, path, 416, range_header)
                return

            start, end = parsed
            length = end - start + 1
            self.send_response(206)
            self.send_header("Content-Type", "video/x-matroska")
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("Content-Range", f"bytes {start}-{end}/{file_size}")
            self.send_header("Content-Length", str(length))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.server.record_request(self.command, path, 206, range_header)
        else:
            start = 0
            length = file_size
            self.send_response(200)
            self.send_header("Content-Type", "video/x-matroska")
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("Content-Length", str(length))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.server.record_request(self.command, path, 200, None)

        if head_only:
            return

        remaining = length
        try:
            with mkv_path.open("rb") as fh:
                fh.seek(start)
                while remaining > 0:
                    chunk = fh.read(min(CHUNK_SIZE, remaining))
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    remaining -= len(chunk)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def _manifest_payload(self) -> dict[str, Any]:
        return {
            "id": "org.lumenfin.ios.fixture",
            "version": "1.0.0",
            "name": "Lumenfin iOS Fixture",
            "description": "Deterministic local Stremio fixture add-on for Lumenfin iOS verification",
            "resources": ["catalog", "meta", "stream"],
            "types": ["movie", "series"],
            "idPrefixes": ["tt"],
            "catalogs": [
                {
                    "type": "movie",
                    "id": "fixture-movies",
                    "name": "Fixture Movies",
                },
                {
                    "type": "series",
                    "id": "fixture-series",
                    "name": "Fixture Series",
                },
            ],
        }

    def _movie_meta_preview(self) -> dict[str, Any]:
        return {
            "id": FIXTURE_MOVIE_ID,
            "type": "movie",
            "name": FIXTURE_MOVIE_NAME,
            "releaseInfo": "2026",
            "description": "Matroska H.264 + AAC verification clip",
        }

    def _movie_meta_full(self) -> dict[str, Any]:
        return {
            "id": FIXTURE_MOVIE_ID,
            "type": "movie",
            "name": FIXTURE_MOVIE_NAME,
            "releaseInfo": "2026",
            "runtime": "12s",
            "genres": ["Verification", "Test"],
            "imdbRating": "9.9",
            "description": "Deterministic Matroska (H.264 + AAC) clip served by the Lumenfin iOS fixture server.",
        }

    def _movie_streams(self) -> dict[str, Any]:
        port = self.server.server_address[1]
        streams: list[dict[str, Any]] = [
            {
                "name": "TorBox · 1080p MKV",
                "description": "Matroska H.264 BT.709 SDR + AAC verification clip",
                "url": f"http://127.0.0.1:{port}/clip.mkv",
            }
        ]
        if self.server.hdr_mkv_path is not None:
            streams.append(
                {
                    "name": "TorBox · 4K HDR10 MKV",
                    "description": "Matroska 10-bit HEVC HDR10 PQ + AAC verification clip",
                    "url": f"http://127.0.0.1:{port}/clip-hdr10.mkv",
                }
            )
        return {"streams": streams}

    def _handle(self, *, head_only: bool) -> None:
        path = urlparse(self.path).path

        if path == "/health":
            self._send_json(200, {"ok": True}, record=False, head_only=head_only)
            return

        if path == "/requests":
            self._send_json(
                200,
                self.server.snapshot_requests(),
                record=False,
                head_only=head_only,
            )
            return

        mkv_target = self.server.resolve_mkv(path)
        if mkv_target is not None:
            mkv_path, mkv_size = mkv_target
            self._send_mkv(mkv_path, mkv_size, head_only=head_only)
            return

        if path == "/stremio/fixture/manifest.json":
            self._send_json(200, self._manifest_payload(), head_only=head_only)
            return

        if path == "/stremio/fixture/catalog/movie/fixture-movies.json" or path.startswith(
            "/stremio/fixture/catalog/movie/fixture-movies/"
        ):
            self._send_json(
                200,
                {"metas": [self._movie_meta_preview()]},
                head_only=head_only,
            )
            return

        if path == "/stremio/fixture/catalog/series/fixture-series.json" or path.startswith(
            "/stremio/fixture/catalog/series/fixture-series/"
        ):
            self._send_json(200, {"metas": []}, head_only=head_only)
            return

        if path == f"/stremio/fixture/meta/movie/{FIXTURE_MOVIE_ID}.json":
            self._send_json(
                200,
                {"meta": self._movie_meta_full()},
                head_only=head_only,
            )
            return

        if path == f"/stremio/fixture/stream/movie/{FIXTURE_MOVIE_ID}.json":
            self._send_json(200, self._movie_streams(), head_only=head_only)
            return

        self._send_json(404, {"error": "not_found", "path": path}, head_only=head_only)

    def do_GET(self) -> None:
        self._handle(head_only=False)

    def do_HEAD(self) -> None:
        self._handle(head_only=True)


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="HTTP/1.1 Stremio + MKV fixture server for Lumenfin iOS verification."
    )
    parser.add_argument(
        "--mkv-path",
        required=True,
        type=Path,
        help="Path to the SDR Matroska (.mkv) clip served at /clip.mkv",
    )
    parser.add_argument(
        "--hdr-mkv-path",
        type=Path,
        default=None,
        help="Optional path to the HDR10 Matroska (.mkv) clip served at /clip-hdr10.mkv",
    )
    parser.add_argument(
        "--host",
        default="127.0.0.1",
        help="Bind host (default: 127.0.0.1)",
    )
    parser.add_argument(
        "--port",
        type=int,
        default=0,
        help="Bind port (default: 0 for ephemeral)",
    )
    parser.add_argument(
        "--port-file",
        type=Path,
        default=None,
        help="Optional path to write the bound port number",
    )
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    mkv_path: Path = args.mkv_path.resolve()
    if not mkv_path.is_file():
        print(f"error: mkv file not found: {mkv_path}", file=sys.stderr)
        return 2

    hdr_mkv_path: Path | None = None
    if args.hdr_mkv_path is not None:
        hdr_mkv_path = args.hdr_mkv_path.resolve()
        if not hdr_mkv_path.is_file():
            print(f"error: hdr mkv file not found: {hdr_mkv_path}", file=sys.stderr)
            return 2

    server = FixtureServer((args.host, args.port), mkv_path, hdr_mkv_path=hdr_mkv_path)
    bound_port = server.server_address[1]

    if args.port_file is not None:
        args.port_file.parent.mkdir(parents=True, exist_ok=True)
        tmp_path = args.port_file.with_suffix(args.port_file.suffix + ".tmp")
        tmp_path.write_text(f"{bound_port}\n", encoding="utf-8")
        os.replace(tmp_path, args.port_file)

    def _shutdown_handler(signum: int, _frame: Any) -> None:
        threading.Thread(target=server.shutdown, daemon=True).start()

    signal.signal(signal.SIGTERM, _shutdown_handler)
    signal.signal(signal.SIGINT, _shutdown_handler)

    try:
        server.serve_forever(poll_interval=0.25)
    finally:
        server.server_close()

    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
