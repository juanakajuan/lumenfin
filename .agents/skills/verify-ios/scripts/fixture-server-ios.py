#!/usr/bin/env python3
"""Local HTTP/1.1 Stremio + video/subtitle fixture server for Lumenfin iOS verification.

Binds on 127.0.0.1:<port> (default ephemeral 0) and serves:
- /health, /requests
- /clip.mp4 and /clip.mkv (byte-range 206 Partial Content; optional /clip-hdr10.mkv)
- /subtitles.vtt (deterministic WebVTT cues across 00:00-00:12)
- /stremio/fixture/manifest.json (movie + series catalogs with search & genre extras,
  metadata including dynamic UTC episode air dates for Calendar, streams, and subtitles)
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import signal
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import TypedDict
from urllib.parse import unquote, urlparse

CHUNK_SIZE = 65536
FIXTURE_MOVIE_ID = "lumenfix:movie-1"
FIXTURE_MOVIE_NAME = "Fixture MKV Test"
FIXTURE_SERIES_ID = "lumenfix:series-1"
FIXTURE_SERIES_NAME = "Fixture Series Test"
LEGACY_MOVIE_ID = "tt9999001"

FIXTURE_VTT = """WEBVTT

00:00.200 --> 00:04.000
Fixture subtitle cue one: verification active.

00:04.200 --> 00:08.000
Fixture subtitle cue two: playback advancing.

00:08.200 --> 00:11.800
Fixture subtitle cue three: end of test clip.
""".encode("utf-8")


class RequestRecord(TypedDict):
    method: str
    path: str
    status: int
    range: str | None


def _content_type_for_clip(path: Path) -> str:
    return "video/x-matroska" if path.suffix.lower() == ".mkv" else "video/mp4"


def _local_iso_days_offset(days: int) -> str:
    day = dt.date.today() + dt.timedelta(days=days)
    return f"{day.isoformat()}T12:00:00Z"


class FixtureServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(
        self,
        server_address: tuple[str, int],
        clip_path: Path,
        hdr_mkv_path: Path | None = None,
    ) -> None:
        self.clip_path = clip_path
        self.clip_size = clip_path.stat().st_size
        self.clip_content_type = _content_type_for_clip(clip_path)
        self.hdr_mkv_path = hdr_mkv_path
        self.hdr_mkv_size = hdr_mkv_path.stat().st_size if hdr_mkv_path is not None else 0
        self._media_routes: dict[str, tuple[Path, int, str]] = {
            "/clip.mkv": (self.clip_path, self.clip_size, self.clip_content_type),
            "/clip.mp4": (self.clip_path, self.clip_size, self.clip_content_type),
        }
        if hdr_mkv_path is not None:
            self._media_routes["/clip-hdr10.mkv"] = (
                hdr_mkv_path,
                self.hdr_mkv_size,
                _content_type_for_clip(hdr_mkv_path),
            )
        self._lock = threading.Lock()
        self._requests: list[RequestRecord] = []
        super().__init__(server_address, FixtureRequestHandler)

    def resolve_media(self, path: str) -> tuple[Path, int, str] | None:
        return self._media_routes.get(path)

    def primary_clip_route(self) -> str:
        return "/clip.mkv" if self.clip_path.suffix.lower() == ".mkv" else "/clip.mp4"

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

    def snapshot_requests(self) -> list[RequestRecord]:
        with self._lock:
            return list(self._requests)


def parse_byte_range(range_header: str, file_size: int) -> tuple[int, int] | None:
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


def parse_catalog_extras(path: str, prefix: str) -> dict[str, str]:
    if not path.startswith(prefix):
        return {}
    tail = path[len(prefix) :]
    if tail.endswith(".json"):
        tail = tail[:-5]
    extras: dict[str, str] = {}
    for pair in tail.split("&"):
        if "=" in pair:
            key, value = pair.split("=", 1)
            extras[unquote(key)] = unquote(value)
    return extras


class FixtureRequestHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server: FixtureServer

    def log_message(self, format: str, *args: object) -> None:
        return

    def _send_bytes(
        self,
        status: int,
        content_type: str,
        body: bytes,
        *,
        record: bool = True,
        head_only: bool = False,
    ) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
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

    def _send_json(
        self,
        status: int,
        payload: object,
        *,
        record: bool = True,
        head_only: bool = False,
    ) -> None:
        body = json.dumps(payload, separators=(",", ":")).encode("utf-8")
        self._send_bytes(
            status,
            "application/json; charset=utf-8",
            body,
            record=record,
            head_only=head_only,
        )

    def _send_media(
        self,
        media_path: Path,
        file_size: int,
        content_type: str,
        *,
        head_only: bool,
    ) -> None:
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
            self.send_header("Content-Type", content_type)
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
            self.send_header("Content-Type", content_type)
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("Content-Length", str(length))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.server.record_request(self.command, path, 200, None)

        if head_only:
            return

        remaining = length
        try:
            with media_path.open("rb") as fh:
                fh.seek(start)
                while remaining > 0:
                    chunk = fh.read(min(CHUNK_SIZE, remaining))
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    remaining -= len(chunk)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def _manifest_payload(self) -> dict[str, object]:
        return {
            "id": "org.lumenfin.ios.fixture",
            "version": "1.1.0",
            "name": "Lumenfin iOS Fixture",
            "description": "Deterministic local Stremio fixture add-on for Lumenfin iOS verification",
            "resources": ["catalog", "meta", "stream", "subtitles"],
            "types": ["movie", "series"],
            "idPrefixes": ["lumenfix:", LEGACY_MOVIE_ID],
            "catalogs": [
                {
                    "type": "movie",
                    "id": "fixture-movies",
                    "name": "Fixture Movies",
                    "extra": [
                        {"name": "search", "isRequired": False},
                        {
                            "name": "genre",
                            "options": ["Action", "Sci-Fi"],
                            "isRequired": False,
                        },
                    ],
                },
                {
                    "type": "series",
                    "id": "fixture-series",
                    "name": "Fixture Series",
                    "extra": [
                        {"name": "search", "isRequired": False},
                        {
                            "name": "genre",
                            "options": ["Drama", "Sci-Fi"],
                            "isRequired": False,
                        },
                    ],
                },
            ],
        }

    def _movie_meta_preview(self) -> dict[str, object]:
        return {
            "id": FIXTURE_MOVIE_ID,
            "type": "movie",
            "name": FIXTURE_MOVIE_NAME,
            "releaseInfo": "2026",
            "genres": ["Action", "Sci-Fi"],
            "imdbRating": "9.1",
            "description": "Deterministic local verification movie clip.",
        }

    def _movie_meta_full(self) -> dict[str, object]:
        return {
            **self._movie_meta_preview(),
            "runtime": "12s",
            "status": "Released",
            "director": ["Ada Lovelace"],
            "writer": ["Grace Hopper"],
            "cast": ["Fixture Lead", "Fixture Co-Star"],
            "description": (
                "Deterministic H.264 + AAC verification clip served by the "
                "local Lumenfin iOS fixture server with byte-range seeking and WebVTT subtitles."
            ),
        }

    def _series_meta_preview(self) -> dict[str, object]:
        return {
            "id": FIXTURE_SERIES_ID,
            "type": "series",
            "name": FIXTURE_SERIES_NAME,
            "releaseInfo": "2026–",
            "genres": ["Drama", "Sci-Fi"],
            "imdbRating": "8.8",
            "description": "Deterministic local verification series with recent, today, and upcoming episodes.",
        }

    def _series_meta_full(self) -> dict[str, object]:
        return {
            **self._series_meta_preview(),
            "status": "Continuing",
            "runtime": "12s",
            "cast": ["Fixture Captain", "Fixture Engineer"],
            "videos": [
                {
                    "id": f"{FIXTURE_SERIES_ID}:1:1",
                    "title": "Pilot Signal",
                    "season": 1,
                    "episode": 1,
                    "released": _local_iso_days_offset(-2),
                    "overview": "First deterministic episode aired two days ago.",
                },
                {
                    "id": f"{FIXTURE_SERIES_ID}:1:2",
                    "title": "Today Broadcast",
                    "season": 1,
                    "episode": 2,
                    "released": _local_iso_days_offset(0),
                    "overview": "Second deterministic episode airing today.",
                },
                {
                    "id": f"{FIXTURE_SERIES_ID}:1:3",
                    "title": "Upcoming Horizon",
                    "season": 1,
                    "episode": 3,
                    "released": _local_iso_days_offset(2),
                    "overview": "Third deterministic episode scheduled two days from today.",
                },
            ],
        }

    def _streams_payload(self) -> dict[str, object]:
        port = self.server.server_address[1]
        clip_route = self.server.primary_clip_route()
        sub_url = f"http://127.0.0.1:{port}/subtitles.vtt"
        streams: list[dict[str, object]] = [
            {
                "name": "TorBox · 1080p Fixture",
                "description": "1280x720 24fps H.264 + AAC deterministic verification clip",
                "url": f"http://127.0.0.1:{port}{clip_route}",
                "subtitles": [
                    {
                        "id": "fixture-eng",
                        "lang": "eng",
                        "url": sub_url,
                    }
                ],
            }
        ]
        if self.server.hdr_mkv_path is not None:
            streams.append(
                {
                    "name": "TorBox · 4K HDR10 MKV",
                    "description": "Matroska 10-bit HEVC HDR10 PQ + AAC verification clip",
                    "url": f"http://127.0.0.1:{port}/clip-hdr10.mkv",
                    "subtitles": [
                        {
                            "id": "fixture-eng",
                            "lang": "eng",
                            "url": sub_url,
                        }
                    ],
                }
            )
        return {"streams": streams}

    def _subtitles_payload(self) -> dict[str, object]:
        port = self.server.server_address[1]
        return {
            "subtitles": [
                {
                    "id": "fixture-eng",
                    "lang": "eng",
                    "url": f"http://127.0.0.1:{port}/subtitles.vtt",
                }
            ]
        }

    def _filter_metas(self, metas: list[dict[str, object]], extras: dict[str, str]) -> list[dict[str, object]]:
        result = list(metas)
        genre = extras.get("genre", "").strip().lower()
        if genre:
            result = [
                m
                for m in result
                if isinstance(genres := m.get("genres"), list)
                and any(str(g).lower() == genre for g in genres)
            ]
        query = extras.get("search", "").strip().lower()
        if query:
            result = [
                m
                for m in result
                if query in str(m.get("name", "")).lower()
                or query in str(m.get("description", "")).lower()
                or query in str(m.get("id", "")).lower()
            ]
        return result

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

        if path == "/subtitles.vtt":
            self._send_bytes(
                200,
                "text/vtt; charset=utf-8",
                FIXTURE_VTT,
                head_only=head_only,
            )
            return

        media_target = self.server.resolve_media(path)
        if media_target is not None:
            media_path, media_size, content_type = media_target
            self._send_media(media_path, media_size, content_type, head_only=head_only)
            return

        if path == "/stremio/fixture/manifest.json":
            self._send_json(200, self._manifest_payload(), head_only=head_only)
            return

        movie_cat_prefix = "/stremio/fixture/catalog/movie/fixture-movies"
        if path == f"{movie_cat_prefix}.json" or path.startswith(f"{movie_cat_prefix}/"):
            extras = parse_catalog_extras(path, f"{movie_cat_prefix}/")
            metas = self._filter_metas([self._movie_meta_preview()], extras)
            self._send_json(200, {"metas": metas}, head_only=head_only)
            return

        series_cat_prefix = "/stremio/fixture/catalog/series/fixture-series"
        if path == f"{series_cat_prefix}.json" or path.startswith(f"{series_cat_prefix}/"):
            extras = parse_catalog_extras(path, f"{series_cat_prefix}/")
            metas = self._filter_metas([self._series_meta_preview()], extras)
            self._send_json(200, {"metas": metas}, head_only=head_only)
            return

        decoded_path = unquote(path)

        if decoded_path in (
            f"/stremio/fixture/meta/movie/{FIXTURE_MOVIE_ID}.json",
            f"/stremio/fixture/meta/movie/{LEGACY_MOVIE_ID}.json",
        ):
            self._send_json(200, {"meta": self._movie_meta_full()}, head_only=head_only)
            return

        if decoded_path == f"/stremio/fixture/meta/series/{FIXTURE_SERIES_ID}.json":
            self._send_json(200, {"meta": self._series_meta_full()}, head_only=head_only)
            return

        if decoded_path in (
            f"/stremio/fixture/stream/movie/{FIXTURE_MOVIE_ID}.json",
            f"/stremio/fixture/stream/movie/{LEGACY_MOVIE_ID}.json",
        ) or decoded_path.startswith(
            f"/stremio/fixture/stream/series/{FIXTURE_SERIES_ID}"
        ):
            self._send_json(200, self._streams_payload(), head_only=head_only)
            return

        if path.startswith("/stremio/fixture/subtitles/"):
            self._send_json(200, self._subtitles_payload(), head_only=head_only)
            return

        self._send_json(404, {"error": "not_found", "path": path}, head_only=head_only)

    def do_GET(self) -> None:
        self._handle(head_only=False)

    def do_HEAD(self) -> None:
        self._handle(head_only=True)


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="HTTP/1.1 Stremio + video/subtitle fixture server for Lumenfin iOS verification."
    )
    parser.add_argument(
        "--mkv-path",
        required=True,
        type=Path,
        help="Path to the SDR clip (.mp4 or .mkv) served at /clip.mp4 and /clip.mkv",
    )
    parser.add_argument(
        "--hdr-mkv-path",
        type=Path,
        default=None,
        help="Optional path to an HDR10 Matroska (.mkv) clip served at /clip-hdr10.mkv",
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
    clip_path: Path = args.mkv_path.resolve()
    if not clip_path.is_file():
        print(f"error: clip file not found: {clip_path}", file=sys.stderr)
        return 2

    hdr_mkv_path: Path | None = None
    if args.hdr_mkv_path is not None:
        hdr_mkv_path = args.hdr_mkv_path.resolve()
        if not hdr_mkv_path.is_file():
            print(f"error: hdr mkv file not found: {hdr_mkv_path}", file=sys.stderr)
            return 2

    server = FixtureServer((args.host, args.port), clip_path, hdr_mkv_path=hdr_mkv_path)
    bound_port = server.server_address[1]

    if args.port_file is not None:
        args.port_file.parent.mkdir(parents=True, exist_ok=True)
        tmp_path = args.port_file.with_suffix(args.port_file.suffix + ".tmp")
        tmp_path.write_text(f"{bound_port}\n", encoding="utf-8")
        os.replace(tmp_path, args.port_file)

    def _shutdown_handler(signum: int, _frame: object) -> None:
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
