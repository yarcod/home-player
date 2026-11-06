"""Tests for the /play/{provider_id}/{item_id} playback negotiation endpoint."""
from unittest.mock import AsyncMock, MagicMock

import httpx
from httpx import ASGITransport, AsyncClient

from home_player.config import AppConfig
from home_player.main import create_app
from home_player.providers import ProviderRegistry

JF_ID = "0123456789abcdef0123456789abcdef"


def _registry_with(provider) -> ProviderRegistry:
    reg = ProviderRegistry()
    reg._providers[provider.id] = provider
    return reg


def _fake_jellyfin(resolve_result=None):
    provider = MagicMock()
    provider.id = "jellyfin"
    provider.resolve_stream = AsyncMock(
        return_value=resolve_result or {"url": "/stream/jellyfin/videos/abc/master.m3u8?x=1", "play_method": "hls"}
    )
    return provider


async def _client(app):
    transport = ASGITransport(app=app)
    return AsyncClient(transport=transport, base_url="http://test")


class TestPlayEndpoint:
    async def test_negotiates_and_returns_stream_url(self):
        provider = _fake_jellyfin()
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.get("/play/jellyfin/abc?video_codecs=hevc,h264&audio_codecs=aac,mp3")
        assert resp.status_code == 200
        data = resp.json()
        assert data["url"] == "/stream/jellyfin/videos/abc/master.m3u8?x=1"
        assert data["play_method"] == "hls"
        provider.resolve_stream.assert_awaited_once_with(
            "abc", ["hevc", "h264"], ["aac", "mp3"],
            subtitle_stream_index=None, audio_stream_index=None, media_source_id=None
        )

    async def test_defaults_to_safe_codecs_when_unspecified(self):
        provider = _fake_jellyfin()
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.get("/play/jellyfin/abc")
        assert resp.status_code == 200
        provider.resolve_stream.assert_awaited_once_with(
            "abc", ["h264"], ["aac"], subtitle_stream_index=None, audio_stream_index=None, media_source_id=None
        )

    async def test_subtitle_stream_index_forwarded(self):
        provider = _fake_jellyfin()
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.get("/play/jellyfin/abc?subtitle_stream_index=3")
        assert resp.status_code == 200
        provider.resolve_stream.assert_awaited_once_with(
            "abc", ["h264"], ["aac"], subtitle_stream_index=3, audio_stream_index=None, media_source_id=None
        )

    async def test_audio_stream_index_forwarded(self):
        provider = _fake_jellyfin()
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.get("/play/jellyfin/abc?audio_stream_index=2")
        assert resp.status_code == 200
        provider.resolve_stream.assert_awaited_once_with(
            "abc", ["h264"], ["aac"],
            subtitle_stream_index=None, audio_stream_index=2, media_source_id=None
        )

    async def test_media_source_id_forwarded(self):
        provider = _fake_jellyfin()
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.get("/play/jellyfin/abc?audio_stream_index=2&media_source_id=ms9")
        assert resp.status_code == 200
        provider.resolve_stream.assert_awaited_once_with(
            "abc", ["h264"], ["aac"],
            subtitle_stream_index=None, audio_stream_index=2, media_source_id="ms9"
        )

    async def test_unknown_provider_404(self):
        app = create_app(config=AppConfig(), registry=ProviderRegistry())
        client = await _client(app)
        resp = await client.get("/play/nope/abc")
        assert resp.status_code == 404

    async def test_provider_without_negotiation_404(self):
        provider = MagicMock(spec=["id"])  # no resolve_stream attribute
        provider.id = "desktop"
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.get("/play/desktop/abc")
        assert resp.status_code == 404

    async def test_upstream_failure_502(self):
        provider = _fake_jellyfin()
        provider.resolve_stream = AsyncMock(side_effect=httpx.ConnectError("boom"))
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.get("/play/jellyfin/abc")
        assert resp.status_code == 502

    async def test_no_registry_404(self):
        app = create_app(config=AppConfig())
        client = await _client(app)
        resp = await client.get("/play/jellyfin/abc")
        assert resp.status_code == 404

    async def test_play_response_injects_report_url_into_session(self):
        provider = _fake_jellyfin(resolve_result={
            "url": "/stream/jellyfin/x.m3u8",
            "play_method": "hls",
            "session": {"play_session_id": "ps1", "media_source_id": "ms9",
                        "runtime_ticks": 100, "resume_ticks": 0},
        })
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.get("/play/jellyfin/abc")
        session = resp.json()["session"]
        assert session["report_url"] == "/play/jellyfin/abc/report"

    async def test_play_response_without_session_passes_through(self):
        provider = _fake_jellyfin(resolve_result={"url": "/stream/x", "play_method": "direct"})
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.get("/play/jellyfin/abc")
        assert resp.status_code == 200
        assert "session" not in resp.json() or resp.json().get("session") is None


REPORT_BODY = {
    "event": "progress",
    "position_ticks": 3000000000,
    "play_session_id": "ps1",
    "media_source_id": "ms9",
    "play_method": "hls",
    "is_paused": False,
    "runtime_ticks": 33000000000,
}


class TestReportEndpoint:
    def _provider_with_report(self):
        provider = MagicMock(spec=["id", "report_playback"])
        provider.id = "jellyfin"
        provider.report_playback = AsyncMock(return_value=None)
        return provider

    async def test_report_forwarded_returns_204(self):
        provider = self._provider_with_report()
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.post(f"/play/jellyfin/{JF_ID}/report", json=REPORT_BODY)
        assert resp.status_code == 204
        provider.report_playback.assert_awaited_once_with(
            item_id=JF_ID,
            event="progress",
            position_ticks=3000000000,
            play_session_id="ps1",
            media_source_id="ms9",
            play_method="hls",
            is_paused=False,
            runtime_ticks=33000000000,
        )

    async def test_report_unknown_provider_404(self):
        app = create_app(config=AppConfig(), registry=ProviderRegistry())
        client = await _client(app)
        resp = await client.post("/play/nope/abc/report", json=REPORT_BODY)
        assert resp.status_code == 404

    async def test_report_provider_without_support_404(self):
        provider = MagicMock(spec=["id"])
        provider.id = "desktop"
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.post("/play/desktop/abc/report", json=REPORT_BODY)
        assert resp.status_code == 404

    async def test_report_upstream_failure_502(self):
        provider = self._provider_with_report()
        provider.report_playback = AsyncMock(side_effect=httpx.ConnectError("boom"))
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.post(f"/play/jellyfin/{JF_ID}/report", json=REPORT_BODY)
        assert resp.status_code == 502

    async def test_report_invalid_event_422(self):
        provider = self._provider_with_report()
        app = create_app(config=AppConfig(), registry=_registry_with(provider))
        client = await _client(app)
        resp = await client.post(f"/play/jellyfin/{JF_ID}/report", json={**REPORT_BODY, "event": "bogus"})
        assert resp.status_code == 422


async def test_report_with_an_id_that_is_not_jellyfins_is_404():
    provider = MagicMock(spec=["id", "report_playback"])
    provider.id = "jellyfin"
    provider.report_playback = AsyncMock(return_value=None)
    registry = ProviderRegistry()
    registry._providers["jellyfin"] = provider
    app = create_app(config=AppConfig(), registry=registry)
    async with httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test") as client:
        resp = await client.post("/play/jellyfin/..%2FUsers/report", json=REPORT_BODY)
        assert resp.status_code == 404
        resp = await client.post("/play/jellyfin/abc/report", json=REPORT_BODY)
        assert resp.status_code == 404
    provider.report_playback.assert_not_awaited()
