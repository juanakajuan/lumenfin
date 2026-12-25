#!/usr/bin/env python3

from __future__ import annotations

import argparse
import datetime as dt
import json
import struct
import threading
import urllib.parse
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import TypedDict, override


class RequestRecord(TypedDict):
    ts: str
    method: str
    path: str
    status: int
    range: str | None
    x_fixture: str | None


def _png_chunk(tag: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(tag + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)


def make_striped_png(width: int, height: int, colors: list[tuple[int, int, int]]) -> bytes:
    rows = bytearray()
    band = max(1, height // max(1, len(colors)))
    for y in range(height):
        r, g, b = colors[min(len(colors) - 1, y // band)]
        rows.append(0)
        rows.extend(bytes((r, g, b)) * width)
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    idat = zlib.compress(bytes(rows), level=6)
    return (
        b"\x89PNG\r\n\x1a\n"
        + _png_chunk(b"IHDR", ihdr)
        + _png_chunk(b"IDAT", idat)
        + _png_chunk(b"IEND", b"")
    )


def parse_byte_range(header: str, total: int) -> tuple[int, int] | None:
    raw = header.strip()
    if not raw.startswith("bytes="):
        return None
    spec = raw[len("bytes=") :].split(",", 1)[0].strip()
    if "-" not in spec or total <= 0:
        return None
    start_s, end_s = spec.split("-", 1)
    start_s = start_s.strip()
    end_s = end_s.strip()
    try:
        if not start_s:
            suffix = int(end_s)
            if suffix <= 0:
                return None
            start = max(0, total - suffix)
            return (start, total - 1)
        start = int(start_s)
        if start < 0 or start >= total:
            return None
        if not end_s:
            return (start, total - 1)
        end = int(end_s)
        if end < start:
            return None
        return (start, min(end, total - 1))
    except ValueError:
        return None


def parse_catalog_extras(extra_segment: str) -> dict[str, str]:
    decoded = urllib.parse.unquote(extra_segment)
    return {k: v for k, v in urllib.parse.parse_qsl(decoded, keep_blank_values=False)}


class FixtureContext:
    def __init__(self, clip_path: Path, log_path: Path) -> None:
        self.clip_bytes = clip_path.read_bytes()
        self.log_path = log_path
        self.log_lock = threading.Lock()
        self.base_url = ""
        self.art: dict[str, bytes] = {
            "/art/matrix-poster.png": make_striped_png(
                180, 260, [(16, 48, 32), (24, 96, 54), (14, 34, 24)]
            ),
            "/art/matrix-bg.png": make_striped_png(
                640, 360, [(10, 26, 18), (18, 52, 34), (8, 16, 12)]
            ),
            "/art/interstellar-poster.png": make_striped_png(
                180, 260, [(18, 28, 56), (42, 68, 112), (18, 22, 36)]
            ),
            "/art/interstellar-bg.png": make_striped_png(
                640, 360, [(12, 18, 38), (28, 42, 74), (10, 12, 22)]
            ),
            "/art/breakingbad-poster.png": make_striped_png(
                180, 260, [(44, 58, 22), (82, 108, 36), (30, 38, 18)]
            ),
            "/art/breakingbad-bg.png": make_striped_png(
                640, 360, [(26, 34, 16), (48, 64, 24), (16, 20, 12)]
            ),
        }

    def record(
        self,
        method: str,
        path: str,
        status: int,
        range_hdr: str | None,
        x_fixture: str | None,
    ) -> None:
        entry: RequestRecord = {
            "ts": dt.datetime.now(dt.timezone.utc).isoformat(),
            "method": method,
            "path": path,
            "status": status,
            "range": range_hdr,
            "x_fixture": x_fixture,
        }
        line = json.dumps(entry, separators=(",", ":")) + "\n"
        with self.log_lock:
            with self.log_path.open("a", encoding="utf-8") as fh:
                fh.write(line)

    def movies(self) -> list[dict[str, object]]:
        base = self.base_url
        return [
            {
                "id": "tt0133093",
                "type": "movie",
                "name": "The Matrix",
                "poster": f"{base}/art/matrix-poster.png",
                "background": f"{base}/art/matrix-bg.png",
                "description": (
                    "A computer hacker learns about the true nature of reality and "
                    "his role in the war against its controllers."
                ),
                "releaseInfo": "1999",
                "imdbRating": "8.7",
                "runtime": "136 min",
                "genres": ["Action", "Sci-Fi"],
                "cast": ["Keanu Reeves", "Laurence Fishburne", "Carrie-Anne Moss"],
                "director": ["Lana Wachowski", "Lilly Wachowski"],
                "awards": "Won 4 Oscars",
            },
            {
                "id": "tt0816692",
                "type": "movie",
                "name": "Interstellar",
                "poster": f"{base}/art/interstellar-poster.png",
                "background": f"{base}/art/interstellar-bg.png",
                "description": (
                    "A team of explorers travels through a wormhole in space in an "
                    "attempt to ensure humanity's survival."
                ),
                "releaseInfo": "2014",
                "imdbRating": "8.7",
                "runtime": "169 min",
                "genres": ["Sci-Fi", "Drama"],
                "cast": ["Matthew McConaughey", "Anne Hathaway", "Jessica Chastain"],
                "director": ["Christopher Nolan"],
                "awards": "Won 1 Oscar",
            },
        ]

    def series(self) -> list[dict[str, object]]:
        base = self.base_url
        today = dt.date.today()
        tomorrow = today + dt.timedelta(days=1)
        return [
            {
                "id": "tt0903747",
                "type": "series",
                "name": "Breaking Bad",
                "poster": f"{base}/art/breakingbad-poster.png",
                "background": f"{base}/art/breakingbad-bg.png",
                "description": (
                    "A chemistry teacher partners with a former student to build an empire."
                ),
                "releaseInfo": "2008-2013",
                "imdbRating": "9.5",
                "runtime": "49 min",
                "genres": ["Crime", "Drama"],
                "cast": ["Bryan Cranston", "Aaron Paul", "Anna Gunn"],
                "director": ["Vince Gilligan"],
                "videos": [
                    {
                        "id": "tt0903747:1:1",
                        "title": "Pilot",
                        "season": 1,
                        "episode": 1,
                        "released": f"{today.isoformat()}T20:00:00.000Z",
                        "description": "Diagnosed with terminal cancer, Walter White takes action.",
                        "thumbnail": f"{base}/art/breakingbad-bg.png",
                    },
                    {
                        "id": "tt0903747:1:2",
                        "title": "Cat's in the Bag...",
                        "season": 1,
                        "episode": 2,
                        "released": f"{tomorrow.isoformat()}T20:00:00.000Z",
                        "description": "Walter and Jesse deal with the aftermath of their first cook.",
                        "thumbnail": f"{base}/art/breakingbad-bg.png",
                    },
                ],
            },
            {
                "id": "lf-cal-01",
                "type": "series",
                "name": "Fixture Chronicles",
                "poster": f"{base}/art/breakingbad-poster.png",
                "background": f"{base}/art/breakingbad-bg.png",
                "description": (
                    "Deterministic calendar verification series using the lf- prefix so "
                    "live Cinemeta never intercepts its air dates."
                ),
                "releaseInfo": str(today.year),
                "imdbRating": "8.8",
                "runtime": "45 min",
                "genres": ["Drama", "Crime"],
                "cast": ["Fixture Lead"],
                "director": ["Fixture Director"],
                "videos": [
                    {
                        "id": "lf-cal-01:1:1",
                        "title": "Day One",
                        "season": 1,
                        "episode": 1,
                        "released": f"{today.isoformat()}T20:00:00.000Z",
                        "description": "Episode airing today for Calendar verification.",
                        "thumbnail": f"{base}/art/breakingbad-bg.png",
                    },
                    {
                        "id": "lf-cal-01:1:2",
                        "title": "Day Two",
                        "season": 1,
                        "episode": 2,
                        "released": f"{tomorrow.isoformat()}T20:00:00.000Z",
                        "description": "Episode airing tomorrow for Upcoming verification.",
                        "thumbnail": f"{base}/art/breakingbad-bg.png",
                    },
                ],
            },
        ]

    def filter_catalog(
        self, items: list[dict[str, object]], extras: dict[str, str]
    ) -> list[dict[str, object]]:
        out = items
        query = extras.get("search", "").strip().lower()
        if query:
            out = [m for m in out if query in str(m.get("name", "")).lower()]
        genre = extras.get("genre", "").strip().lower()
        if genre:
            filtered: list[dict[str, object]] = []
            for m in out:
                genres_obj = m.get("genres", [])
                if isinstance(genres_obj, list) and any(
                    str(g).lower() == genre for g in genres_obj
                ):
                    filtered.append(m)
            out = filtered
        return out


def make_handler(ctx: FixtureContext) -> type[BaseHTTPRequestHandler]:
    class FixtureHandler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        @override
        def log_message(self, format: str, *args: object) -> None:
            return

        def _send_bytes(
            self,
            status: int,
            body: bytes,
            mime: str,
            extra_headers: dict[str, str] | None = None,
            head_only: bool = False,
        ) -> None:
            self.send_response(status)
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Connection", "close")
            if extra_headers:
                for k, v in extra_headers.items():
                    self.send_header(k, v)
            self.end_headers()
            if not head_only and body:
                self.wfile.write(body)
            ctx.record(
                self.command,
                self.path,
                status,
                self.headers.get("Range"),
                self.headers.get("X-Fixture"),
            )

        def _send_json(self, payload: dict[str, object], head_only: bool = False) -> None:
            body = json.dumps(payload).encode("utf-8")
            self._send_bytes(200, body, "application/json", head_only=head_only)

        def _send_error(self, status: int, message: str, head_only: bool = False) -> None:
            self._send_bytes(status, message.encode("utf-8"), "text/plain", head_only=head_only)

        def _serve_clip(self, head_only: bool) -> None:
            data = ctx.clip_bytes
            total = len(data)
            range_hdr = self.headers.get("Range")
            if range_hdr:
                parsed = parse_byte_range(range_hdr, total)
                if parsed is None:
                    self._send_bytes(
                        416,
                        b"",
                        "video/mp4",
                        extra_headers={
                            "Accept-Ranges": "bytes",
                            "Content-Range": f"bytes */{total}",
                        },
                        head_only=head_only,
                    )
                    return
                start, end = parsed
                chunk = data[start : end + 1]
                self._send_bytes(
                    206,
                    chunk,
                    "video/mp4",
                    extra_headers={
                        "Accept-Ranges": "bytes",
                        "Content-Range": f"bytes {start}-{end}/{total}",
                    },
                    head_only=head_only,
                )
                return
            self._send_bytes(
                200,
                data,
                "video/mp4",
                extra_headers={"Accept-Ranges": "bytes"},
                head_only=head_only,
            )

        def _dispatch(self, head_only: bool) -> None:
            parsed_url = urllib.parse.urlsplit(self.path)
            path = urllib.parse.unquote(parsed_url.path)
            query = urllib.parse.parse_qs(parsed_url.query)
            base = ctx.base_url

            if path == "/health":
                self._send_json({"ok": True}, head_only=head_only)
                return

            if path == "/segments":
                imdb_id = query.get("imdb_id", [""])[0]
                season = query.get("season", [""])[0]
                episode = query.get("episode", [""])[0]
                if imdb_id == "tt0903747" and season == "1" and episode == "1":
                    self._send_json(
                        {"intro": {"start_sec": 0.5, "end_sec": 5.5}},
                        head_only=head_only,
                    )
                else:
                    self._send_json({}, head_only=head_only)
                return

            if (
                path == "/v2/media"
                or path.startswith("/v2/skip-times/")
                or path == "/api/v2/single"
            ):
                self._send_json({}, head_only=head_only)
                return

            if path in ctx.art:
                self._send_bytes(200, ctx.art[path], "image/png", head_only=head_only)
                return

            if path == "/clip.mp4":
                self._serve_clip(head_only)
                return

            if path == "/resolve":
                if self.headers.get("X-Fixture") != "ok":
                    self._send_error(403, "Missing X-Fixture header", head_only=head_only)
                    return
                self._send_bytes(
                    302,
                    b"",
                    "text/plain",
                    extra_headers={"Location": f"{base}/clip.mp4"},
                    head_only=head_only,
                )
                return

            if path == "/demo.vtt":
                if self.headers.get("X-Fixture") is not None:
                    self._send_error(
                        403, "Stream proxy header leaked to subtitle request", head_only=head_only
                    )
                    return
                vtt = b"WEBVTT\n\n00:00:00.000 --> 00:00:08.000\nLumenfin subtitle check\n"
                self._send_bytes(200, vtt, "text/vtt", head_only=head_only)
                return

            if path == "/stremio/fixture/manifest.json":
                self._send_json(
                    {
                        "id": "lumenfin.verify.fixture",
                        "version": "1.0.0",
                        "name": "Lumenfin Fixture",
                        "description": "Local deterministic catalog, metadata, stream, and subtitle add-on",
                        "types": ["movie", "series"],
                        "idPrefixes": ["tt", "lf-"],
                        "resources": ["catalog", "meta", "stream", "subtitles"],
                        "catalogs": [
                            {
                                "type": "movie",
                                "id": "verify-top",
                                "name": "Verify Movies",
                                "extra": [
                                    {"name": "search", "isRequired": False},
                                    {
                                        "name": "genre",
                                        "options": ["Action", "Sci-Fi", "Drama"],
                                        "isRequired": False,
                                    },
                                ],
                            },
                            {
                                "type": "series",
                                "id": "verify-series",
                                "name": "Verify Series",
                                "extra": [
                                    {"name": "search", "isRequired": False},
                                    {
                                        "name": "genre",
                                        "options": ["Crime", "Drama"],
                                        "isRequired": False,
                                    },
                                ],
                            },
                        ],
                    },
                    head_only=head_only,
                )
                return

            if path == "/stremio/extra/manifest.json":
                self._send_json(
                    {
                        "id": "lumenfin.verify.nightly",
                        "version": "1.0.0",
                        "name": "Fixture Nightly",
                        "description": "Secondary stream and subtitle add-on for install and CLI checks",
                        "types": ["movie", "series"],
                        "idPrefixes": ["tt"],
                        "resources": ["stream", "subtitles"],
                        "catalogs": [],
                    },
                    head_only=head_only,
                )
                return

            if path.startswith("/stremio/fixture/catalog/"):
                rest = path[len("/stremio/fixture/catalog/") :]
                if not rest.endswith(".json"):
                    self._send_error(404, "Not found", head_only=head_only)
                    return
                parts = rest[: -len(".json")].split("/")
                if len(parts) not in (2, 3):
                    self._send_error(404, "Not found", head_only=head_only)
                    return
                kind, cat_id = parts[0], parts[1]
                extras = parse_catalog_extras(parts[2]) if len(parts) == 3 else {}
                if kind == "movie" and cat_id == "verify-top":
                    self._send_json(
                        {"metas": ctx.filter_catalog(ctx.movies(), extras)}, head_only=head_only
                    )
                    return
                if kind == "series" and cat_id == "verify-series":
                    self._send_json(
                        {"metas": ctx.filter_catalog(ctx.series(), extras)}, head_only=head_only
                    )
                    return
                self._send_error(404, "Unknown catalog", head_only=head_only)
                return

            if path.startswith("/stremio/fixture/meta/"):
                rest = path[len("/stremio/fixture/meta/") :]
                if not rest.endswith(".json"):
                    self._send_error(404, "Not found", head_only=head_only)
                    return
                parts = rest[: -len(".json")].split("/")
                if len(parts) != 2:
                    self._send_error(404, "Not found", head_only=head_only)
                    return
                kind, item_id = parts
                pool = ctx.movies() if kind == "movie" else ctx.series() if kind == "series" else []
                for item in pool:
                    if item["id"] == item_id:
                        self._send_json({"meta": item}, head_only=head_only)
                        return
                self._send_error(404, "Unknown meta", head_only=head_only)
                return

            if path == "/stremio/fixture/stream/movie/tt0133093.json":
                self._send_json(
                    {
                        "streams": [
                            {
                                "name": "TorBox test",
                                "description": "1080p Synthetic clip",
                                "url": f"{base}/resolve",
                                "behaviorHints": {
                                    "bingeGroup": "verify-tb",
                                    "proxyHeaders": {"request": {"X-Fixture": "ok"}},
                                },
                            },
                            {
                                "name": "Direct 1080p",
                                "description": "Fallback synthetic clip",
                                "url": f"{base}/clip.mp4",
                            },
                        ]
                    },
                    head_only=head_only,
                )
                return

            if path == "/stremio/fixture/stream/movie/tt0816692.json":
                self._send_json(
                    {
                        "streams": [
                            {
                                "name": "Direct 1080p",
                                "description": "Interstellar synthetic clip",
                                "url": f"{base}/clip.mp4",
                            }
                        ]
                    },
                    head_only=head_only,
                )
                return

            if path in (
                "/stremio/fixture/stream/series/tt0903747:1:1.json",
                "/stremio/fixture/stream/series/tt0903747:1:2.json",
                "/stremio/fixture/stream/series/lf-cal-01:1:1.json",
                "/stremio/fixture/stream/series/lf-cal-01:1:2.json",
            ):
                ep = path.rsplit(":", 1)[1].removesuffix(".json")
                self._send_json(
                    {
                        "streams": [
                            {
                                "name": f"TorBox S01E0{ep}",
                                "description": "Series synthetic clip",
                                "url": f"{base}/resolve",
                                "behaviorHints": {
                                    "bingeGroup": "verify-series-tb",
                                    "proxyHeaders": {"request": {"X-Fixture": "ok"}},
                                },
                            }
                        ]
                    },
                    head_only=head_only,
                )
                return

            if path == "/stremio/extra/stream/movie/tt0133093.json":
                self._send_json(
                    {
                        "streams": [
                            {
                                "name": "TorBox Nightly",
                                "description": "Secondary add-on synthetic clip",
                                "url": f"{base}/resolve",
                                "behaviorHints": {
                                    "bingeGroup": "verify-nightly",
                                    "proxyHeaders": {"request": {"X-Fixture": "ok"}},
                                },
                            }
                        ]
                    },
                    head_only=head_only,
                )
                return

            if path in (
                "/stremio/fixture/subtitles/movie/tt0133093.json",
                "/stremio/extra/subtitles/movie/tt0133093.json",
            ):
                self._send_json(
                    {"subtitles": [{"lang": "eng", "url": f"{base}/demo.vtt"}]},
                    head_only=head_only,
                )
                return

            if path.startswith("/stremio/fixture/subtitles/") or path.startswith(
                "/stremio/extra/subtitles/"
            ):
                self._send_json({"subtitles": []}, head_only=head_only)
                return

            self._send_error(404, "Not found", head_only=head_only)

        def do_GET(self) -> None:
            self._dispatch(head_only=False)

        def do_HEAD(self) -> None:
            self._dispatch(head_only=True)

    return FixtureHandler


def main() -> int:
    parser = argparse.ArgumentParser(description="Run local Lumenfin verification fixture server.")
    parser.add_argument("--clip", required=True, type=Path)
    parser.add_argument("--log", required=True, type=Path)
    parser.add_argument("--state", required=True, type=Path)
    args = parser.parse_args()

    ctx = FixtureContext(args.clip, args.log)
    server = ThreadingHTTPServer(("127.0.0.1", 0), make_handler(ctx))
    port = server.server_port
    ctx.base_url = f"http://127.0.0.1:{port}"

    state = {
        "port": port,
        "base_url": ctx.base_url,
        "fixture_manifest": f"{ctx.base_url}/stremio/fixture/manifest.json",
        "extra_manifest": f"{ctx.base_url}/stremio/extra/manifest.json",
        "direct_clip_url": f"{ctx.base_url}/clip.mp4",
    }
    tmp_state = args.state.with_suffix(".tmp")
    tmp_state.write_text(json.dumps(state, indent=2) + "\n", encoding="utf-8")
    tmp_state.replace(args.state)

    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
