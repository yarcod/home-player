"""Wish notifications to the adults' phones, and their approve/decline taps."""
from __future__ import annotations

import asyncio
import json

import httpx
import pytest
from pydantic import ValidationError

from home_player.home_assistant import HomeAssistantClient, HomeAssistantConfig, HomeAssistantError
from home_player.providers.jellyseerr import JellyseerrProvider
from home_player.wish_notify import WishNotifier
from tests.ha_fake import TOKEN, FakeHA, FakeHASocket, event

SVC = "notify.mobile_app_pixel_8"


def ha_client(ha: FakeHA, connect=None, sessions=None) -> HomeAssistantClient:
    config = HomeAssistantConfig(url="http://ha.local:8123", token=TOKEN)
    return HomeAssistantClient(
        config, client=httpx.AsyncClient(transport=httpx.MockTransport(ha)),
        connect=connect, retry_delay=0, max_sessions=sessions,
    )


class FakeSeerr:
    def __init__(self, detail=None):
        self.detail = detail
        self.calls: list[tuple] = []

    async def _detail(self, media_type, tmdb_id):
        self.calls.append(("detail", media_type, tmdb_id))
        return self.detail

    async def approve(self, request_id):
        self.calls.append(("approve", request_id))

    async def decline(self, request_id):
        self.calls.append(("decline", request_id))

    def request_url(self, request_id):
        return f"http://seerr/requests?id={request_id}"


DETAIL = {"title": "Dune", "releaseDate": "2021-09-15", "posterPath": "/p.jpg"}


def notifier(ha, seerr=None, services=(SVC,), repolled=None, connect=None, sessions=1):
    async def repoll(ids):
        if repolled is not None:
            repolled.append(ids)
    return WishNotifier(ha_client(ha, connect, sessions), seerr or FakeSeerr(DETAIL), list(services), repoll)


async def test_wished_sends_actionable_notification_to_each_service():
    ha = FakeHA([])
    n = notifier(ha, services=[SVC, "notify.mobile_app_iphone"])
    await n.wished(7, "movie", 438631)
    calls = dict(ha.service_calls)
    assert set(calls) == {"notify/mobile_app_pixel_8", "notify/mobile_app_iphone"}
    body = calls["notify/mobile_app_pixel_8"]
    assert body["title"] == "Ny önskan"
    assert body["message"] == "Dune (2021) önskades på TV:n"
    data = body["data"]
    assert data["tag"] == "hp-wish-7"
    assert data["image"] == "https://image.tmdb.org/t/p/w342/p.jpg"
    assert data["clickAction"] == data["url"] == "http://seerr/requests?id=7"
    assert data["actions"] == [{"action": "HP_WISH_APPROVE_7", "title": "Godkänn"},
                               {"action": "HP_WISH_DECLINE_7", "title": "Neka"}]


async def test_wished_without_detail_still_notifies():
    ha = FakeHA([])
    n = notifier(ha, seerr=FakeSeerr(None))
    await n.wished(7, "tv", 1)
    body = dict(ha.service_calls)["notify/mobile_app_pixel_8"]
    assert "en titel" in body["message"]
    assert "image" not in body["data"]


async def test_approve_action_approves_and_replaces_notification():
    ha = FakeHA([])
    seerr, repolled = FakeSeerr(DETAIL), []
    sock = FakeHASocket([event("HP_WISH_APPROVE_7")])
    n = notifier(ha, seerr, repolled=repolled, connect=lambda url: sock)
    await n.wished(7, "movie", 1)
    await n.run()
    assert ("approve", 7) in seerr.calls
    assert {"jellyseerr"} in repolled
    body = dict(ha.service_calls)["notify/mobile_app_pixel_8"]
    assert body["message"].startswith("Godkänd: Dune")
    assert body["data"]["tag"] == "hp-wish-7"
    assert "actions" not in body["data"]
    assert sock.sent[0] == {"type": "auth", "access_token": TOKEN}
    assert sock.sent[1]["type"] == "subscribe_events"
    assert sock.sent[1]["event_type"] == "mobile_app_notification_action"


async def test_decline_action_declines():
    ha = FakeHA([])
    seerr = FakeSeerr(DETAIL)
    n = notifier(ha, seerr, connect=lambda url: FakeHASocket([event("HP_WISH_DECLINE_9")]))
    await n.run()
    assert ("decline", 9) in seerr.calls
    assert dict(ha.service_calls)["notify/mobile_app_pixel_8"]["message"].startswith("Nekad: ")


async def test_foreign_and_malformed_actions_ignored():
    ha = FakeHA([])
    seerr = FakeSeerr(DETAIL)
    sock = FakeHASocket([event("SOMETHING_ELSE"), event("HP_WISH_APPROVE_x"),
                         {"event_type": "x"}, {"data": None}, event(None)])
    n = notifier(ha, seerr, connect=lambda url: sock)
    await n.run()
    assert not [c for c in seerr.calls if c[0] in ("approve", "decline")]
    assert ha.service_calls == []


async def test_ha_down_does_not_fail_the_wish():
    ha = FakeHA([])
    ha.online = False
    await notifier(ha).wished(7, "movie", 1)  # must not raise


async def test_seerr_failure_on_action_is_survived():
    ha = FakeHA([])
    seerr = FakeSeerr(DETAIL)

    async def boom(_):
        raise httpx.ConnectError("down")
    seerr.approve = boom
    n = notifier(ha, seerr, connect=lambda url: FakeHASocket([event("HP_WISH_APPROVE_7")]))
    await n.run()


async def test_events_reconnects_after_drop_and_repolls_each_time():
    ha = FakeHA([])
    sessions = [FakeHASocket([event("HP_WISH_APPROVE_1")]), FakeHASocket([event("HP_WISH_APPROVE_2")])]
    seerr, repolled = FakeSeerr(DETAIL), []
    n = notifier(ha, seerr, repolled=repolled, connect=lambda url: sessions.pop(0), sessions=2)
    await n.run()
    assert [c for c in seerr.calls if c[0] == "approve"] == [("approve", 1), ("approve", 2)]
    # one repoll per connect, plus one per approval
    assert repolled.count({"jellyseerr"}) == 4


def test_wish_notify_config_validates():
    HomeAssistantConfig(url="http://x", token="t", wish_notify=[SVC])
    with pytest.raises(ValidationError):
        HomeAssistantConfig(url="http://x", token="t", wish_notify=["light.kitchen"])


async def test_notify_posts_to_service():
    ha = FakeHA([])
    await ha_client(ha).notify(SVC, "T", "M", {"tag": "x"})
    assert ha.service_calls == [("notify/mobile_app_pixel_8", {"title": "T", "message": "M", "data": {"tag": "x"}})]


async def test_notify_rejects_bad_service():
    with pytest.raises(HomeAssistantError):
        await ha_client(FakeHA([])).notify("light.kitchen", "T", "M", {})


async def test_jellyseerr_approve_decline_use_admin_key():
    seen = []

    def handler(req: httpx.Request):
        seen.append((req.method, req.url.path, req.headers.get("x-api-key")))
        return httpx.Response(200, json={})
    p = JellyseerrProvider()
    await p.setup({"url": "http://seerr", "api_token": "k"})
    p._client = httpx.AsyncClient(base_url="http://seerr", headers={"X-Api-Key": "k"},
                                  transport=httpx.MockTransport(handler))
    await p.approve(5)
    await p.decline(6)
    assert seen == [("POST", "/api/v1/request/5/approve", "k"), ("POST", "/api/v1/request/6/decline", "k")]
    assert p.request_url(5).startswith("http://seerr/requests")


async def test_lifespan_starts_notifier_only_when_configured():
    from home_player.config import AppConfig
    from home_player.main import create_app

    class Registry:
        def __init__(self, seerr):
            self._s = seerr
        def get(self, pid):
            return self._s if pid == "jellyseerr" else None
        def all(self):
            return []
        async def setup_all(self, _):
            pass
        async def teardown_all(self):
            pass

    async def run_app(wish_notify):
        ha = ha_client(FakeHA([]), connect=lambda url: FakeHASocket([]), sessions=1)
        cfg = AppConfig(home_assistant=HomeAssistantConfig(
            url="http://ha.local:8123", token=TOKEN, wish_notify=wish_notify))
        app = create_app(config=cfg, registry=Registry(FakeSeerr(DETAIL)), home_assistant=ha)
        async with app.router.lifespan_context(app):
            return getattr(app.state, "wish_notifier", None)

    assert await run_app([]) is None
    assert await run_app([SVC]) is not None
