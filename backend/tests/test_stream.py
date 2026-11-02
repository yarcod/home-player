from contextlib import asynccontextmanager
from unittest.mock import MagicMock
import httpx

from httpx import ASGITransport, AsyncClient

from home_player.config import AppConfig
from home_player.main import create_app


def _make_stream_response(status_code=200, content=b"", headers=None):
    resp = MagicMock()
    resp.status_code = status_code
    resp.headers = headers or {}

    async def aiter_bytes():
        chunk_size = 8192
        for i in range(0, len(content), chunk_size):
            yield content[i:i + chunk_size]

    resp.aiter_bytes = aiter_bytes
    return resp


def _app_with_mock(stream_response, captured):
    config = AppConfig(providers={
        "jellyfin": {"url": "http://jellyfin.local:8096", "api_token": "secret"},
    })
    mock_client = MagicMock()

    @asynccontextmanager
    async def mock_stream(method, url, headers=None, **kwargs):
        captured["method"] = method
        captured["url"] = url
        captured["headers"] = headers or {}
        yield stream_response

    mock_client.stream = mock_stream
    return create_app(config=config, proxy_client=mock_client)


async def _client(app):
    transport = ASGITransport(app=app)
    return AsyncClient(transport=transport, base_url="http://test")


class TestStream:
    async def test_range_request_returns_206_with_content_range(self):
        captured = {}
        resp_obj = _make_stream_response(
            status_code=206,
            content=b"x" * 1024,
            headers={
                "content-range": "bytes 0-1023/4096",
                "accept-ranges": "bytes",
                "content-type": "video/mp4",
            },
        )
        app = _app_with_mock(resp_obj, captured)
        async with await _client(app) as client:
            resp = await client.get(
                "/stream/jellyfin/Videos/abc/stream.mp4",
                headers={"Range": "bytes=0-1023"},
            )
        assert resp.status_code == 206
        assert resp.headers["content-range"] == "bytes 0-1023/4096"
        assert resp.headers["accept-ranges"] == "bytes"
        assert resp.headers["content-type"] == "video/mp4"
        # Range header forwarded upstream with provider auth token.
        assert captured["headers"]["Range"] == "bytes=0-1023"
        assert captured["headers"]["Authorization"] == 'MediaBrowser Token="secret"'
        assert captured["headers"]["X-Api-Key"] == "secret"

    async def test_forwards_query_string_for_hls(self):
        # HLS master.m3u8 / playlists / segments carry required query params
        # (api_key, MediaSourceId, codecs); the proxy must forward them or the
        # upstream returns 400.
        captured = {}
        app = _app_with_mock(_make_stream_response(content=b"#EXTM3U"), captured)
        async with await _client(app) as client:
            resp = await client.get(
                "/stream/jellyfin/Videos/abc/master.m3u8"
                "?api_key=secret&MediaSourceId=abc&VideoCodec=h264"
            )
        assert resp.status_code == 200
        assert captured["url"] == (
            "http://jellyfin.local:8096/Videos/abc/master.m3u8"
            "?api_key=secret&MediaSourceId=abc&VideoCodec=h264"
        )

    async def test_full_request_streams_200(self):
        captured = {}
        resp_obj = _make_stream_response(
            status_code=200,
            content=b"y" * 50000,  # larger than the 20MB-free image cap path; no cap here
            headers={"content-type": "video/mp4", "accept-ranges": "bytes"},
        )
        app = _app_with_mock(resp_obj, captured)
        async with await _client(app) as client:
            resp = await client.get("/stream/jellyfin/Videos/abc/stream.mp4")
        assert resp.status_code == 200
        assert resp.headers["content-type"] == "video/mp4"
        assert resp.content == b"y" * 50000

    async def test_rejects_path_traversal(self):
        captured = {}
        app = _app_with_mock(_make_stream_response(), captured)
        async with await _client(app) as client:
            # httpx normalizes bare `..` in URLs before sending; use percent-encoded
            # %2F so the `..` reaches the ASGI app (same constraint as /proxy tests).
            resp = await client.get("/stream/jellyfin/..%2Fetc%2Fpasswd")
        assert resp.status_code == 400

    async def test_unknown_provider_404(self):
        captured = {}
        app = _app_with_mock(_make_stream_response(), captured)
        async with await _client(app) as client:
            resp = await client.get("/stream/nope/x.mp4")
        assert resp.status_code == 404

    async def test_upstream_connection_failure_returns_502(self):
        captured = {}
        config = AppConfig(providers={
            "jellyfin": {"url": "http://jellyfin.local:8096", "api_token": "secret"},
        })
        mock_client = MagicMock()

        @asynccontextmanager
        async def mock_stream_error(method, url, headers=None, **kwargs):
            captured["method"] = method
            captured["url"] = url
            raise httpx.ConnectError("Connection refused")
            yield  # Never reached but needed for async context manager signature

        mock_client.stream = mock_stream_error
        app = create_app(config=config, proxy_client=mock_client)

        async with await _client(app) as client:
            resp = await client.get("/stream/jellyfin/Videos/abc/stream.mp4")
        assert resp.status_code == 502
        assert resp.content == b"Upstream unavailable"
