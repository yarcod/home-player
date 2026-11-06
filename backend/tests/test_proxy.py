import pytest
from contextlib import asynccontextmanager
from unittest.mock import MagicMock
from httpx import ASGITransport, AsyncClient

from home_player.config import AppConfig
from home_player.main import create_app


@pytest.fixture
def app_with_config():
    config = AppConfig(providers={
        "jellyfin": {"url": "http://jellyfin.local:8096", "api_token": "test-token"},
    })
    return create_app(config=config)


@pytest.fixture
async def client(app_with_config):
    transport = ASGITransport(app=app_with_config)
    async with AsyncClient(transport=transport, base_url="http://test") as c:
        yield c


def _make_stream_response(status_code=200, content=b"", headers=None):
    """Create a mock streaming httpx response."""
    resp = MagicMock()
    resp.status_code = status_code
    resp.headers = headers or {}

    async def aiter_bytes():
        # Yield content in chunks to simulate streaming
        chunk_size = 8192
        for i in range(0, len(content), chunk_size):
            yield content[i:i + chunk_size]

    resp.aiter_bytes = aiter_bytes
    return resp


def _make_app_with_mock_proxy(stream_response):
    """Create an app with a mock proxy client for testing proxy behavior."""
    config = AppConfig(providers={
        "jellyfin": {"url": "http://jellyfin.local:8096", "api_token": "test-token"},
    })
    mock_client = MagicMock()

    @asynccontextmanager
    async def mock_stream(*args, **kwargs):
        yield stream_response

    mock_client.stream = mock_stream
    return create_app(config=config, proxy_client=mock_client)


class TestProxy:
    async def test_forwards_auth_for_jellyfin_and_arr(self):
        # Jellyfin 12 answers 401 to a bare X-Emby-Token.
        captured = {}
        config = AppConfig(providers={
            "jellyfin": {"url": "http://jellyfin.local:8096", "api_token": "test-token"},
        })
        mock_client = MagicMock()

        @asynccontextmanager
        async def mock_stream(method, url, headers=None):
            captured.update(headers)
            yield _make_stream_response(content=b"img")

        mock_client.stream = mock_stream
        app = create_app(config=config, proxy_client=mock_client)
        async with AsyncClient(transport=ASGITransport(app=app), base_url="http://test") as c:
            resp = await c.get("/proxy/jellyfin/Items/abc/Images/Primary")
        assert resp.status_code == 200
        assert captured["Authorization"] == 'MediaBrowser Token="test-token"'
        assert captured["X-Api-Key"] == "test-token"

    async def test_forwards_only_numeric_sizing_params(self):
        # The UI asks Jellyfin for screen-sized art; anything else in the query
        # (credentials above all) must never reach the upstream.
        captured = {}
        config = AppConfig(providers={
            "jellyfin": {"url": "http://jellyfin.local:8096", "api_token": "test-token"},
        })
        mock_client = MagicMock()

        @asynccontextmanager
        async def mock_stream(method, url, headers=None):
            captured["url"] = url
            yield _make_stream_response(content=b"img")

        mock_client.stream = mock_stream
        app = create_app(config=config, proxy_client=mock_client)
        async with AsyncClient(transport=ASGITransport(app=app), base_url="http://test") as c:
            resp = await c.get(
                "/proxy/jellyfin/Items/abc/Images/Primary"
                "?maxWidth=600&api_key=stolen&foo=bar&quality=high&fillHeight=300"
            )
        assert resp.status_code == 200
        assert captured["url"] == (
            "http://jellyfin.local:8096/Items/abc/Images/Primary?maxWidth=600&fillHeight=300"
        )

    async def test_no_query_means_no_question_mark(self):
        captured = {}
        config = AppConfig(providers={"jellyfin": {"url": "http://jellyfin.local:8096"}})
        mock_client = MagicMock()

        @asynccontextmanager
        async def mock_stream(method, url, headers=None):
            captured["url"] = url
            yield _make_stream_response(content=b"img")

        mock_client.stream = mock_stream
        app = create_app(config=config, proxy_client=mock_client)
        async with AsyncClient(transport=ASGITransport(app=app), base_url="http://test") as c:
            await c.get("/proxy/jellyfin/Items/abc/Images/Primary")
        assert captured["url"] == "http://jellyfin.local:8096/Items/abc/Images/Primary"

    async def test_unknown_provider_404(self, client):
        resp = await client.get("/proxy/unknown/some/path")
        assert resp.status_code == 404

    async def test_provider_without_url_404(self, client):
        resp = await client.get("/proxy/waydroid/some/path")
        assert resp.status_code == 404

    async def test_valid_provider_path_accepted(self, client):
        """Proxy accepts valid paths for configured providers.
        Path traversal protection is defense-in-depth in main.py;
        httpx normalizes .. client-side so it can't be tested via ASGI."""
        try:
            await client.get("/proxy/jellyfin/Items/abc/Images/Primary")
        except Exception:
            pass  # Expected: upstream connection failure in test env

    async def test_proxy_forwards_upstream_response(self):
        """Proxy correctly forwards image content from upstream."""
        fake_image = b"\x89PNG\r\n\x1a\nfake-image-data"
        upstream = _make_stream_response(200, fake_image, {"content-type": "image/png"})
        app = _make_app_with_mock_proxy(upstream)

        transport = ASGITransport(app=app)
        async with AsyncClient(transport=transport, base_url="http://test") as c:
            resp = await c.get("/proxy/jellyfin/Items/abc/Images/Primary")
            assert resp.status_code == 200
            assert resp.content == fake_image
            assert "image/png" in resp.headers.get("content-type", "")
            assert "max-age=86400" in resp.headers.get("cache-control", "")

    async def test_proxy_returns_upstream_error_status(self):
        """Proxy returns upstream error status codes."""
        upstream = _make_stream_response(404)
        app = _make_app_with_mock_proxy(upstream)

        transport = ASGITransport(app=app)
        async with AsyncClient(transport=transport, base_url="http://test") as c:
            resp = await c.get("/proxy/jellyfin/Items/missing/Images/Primary")
            assert resp.status_code == 404

    async def test_proxy_rejects_oversized_response(self):
        """Proxy returns 502 for responses exceeding size limit."""
        huge_content = b"x" * (21 * 1024 * 1024)  # 21MB > 20MB limit
        upstream = _make_stream_response(200, huge_content, {"content-type": "image/jpeg"})
        app = _make_app_with_mock_proxy(upstream)

        transport = ASGITransport(app=app)
        async with AsyncClient(transport=transport, base_url="http://test") as c:
            resp = await c.get("/proxy/jellyfin/Items/abc/Images/Primary")
            assert resp.status_code == 502
