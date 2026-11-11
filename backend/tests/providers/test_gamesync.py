import pytest
import httpx
from unittest.mock import AsyncMock, patch

from home_player.models import CardStyle
from home_player.providers.gamesync import GameSyncProvider

GAMES_RESPONSE = {
    "vm_hostname": "gaming-01",
    "games": [
        {
            "id": "steam-12345",
            "name": "Elden Ring",
            "source": "steam",
            "cover_url": "/covers/steam-12345.jpg",
            "state": "installed",
            "sunshine_app_name": "Elden Ring",
            "gpu_profile_recommended": "Q-12C",
        },
        {
            "id": "epic-67890",
            "name": "Fortnite",
            "source": "epic",
            "cover_url": "/covers/epic-67890.jpg",
            "state": "not_installed",
            "sunshine_app_name": None,
            "gpu_profile_recommended": "Q-8C",
        },
    ],
}


class TestGameSyncProvider:
    @pytest.fixture
    async def provider(self):
        p = GameSyncProvider()
        await p.setup({"url": "http://gaming-vm:9766"})
        return p

    async def test_produces_games_row(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            assert len(rows) == 1
            assert rows[0].id == "games"
            assert rows[0].card_style == CardStyle.LANDSCAPE_INSET

    async def test_installed_game_launches_moonlight(self, provider):
        from home_player.models import ActionType as _AT
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            elden = next(i for i in rows[0].items if "Elden" in i.title)
            assert elden.actions[0].type == _AT.MOONLIGHT
            assert elden.actions[0].value == "gaming-01\tElden Ring"
            assert "\t" in elden.actions[0].value
            assert "moonlight" not in elden.actions[0].value

    async def test_uninstalled_game_state_is_not_installed(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            await provider.poll()
            fortnite = next(i for i in provider.catalogue() if "Fortnite" in i.title)
            assert fortnite.metadata["state"] == "not_installed"

    async def test_game_metadata_includes_gpu_profile(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            elden = rows[0].items[0]
            assert elden.metadata["gpu_profile"] == "Q-12C"

    async def test_installed_game_has_moonlight_then_details(self, provider):
        from home_player.models import Capability
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            elden = next(i for i in rows[0].items if "Elden" in i.title)
            reqs = [c.requires for c in elden.actions]
            assert reqs == [Capability.MOONLIGHT, Capability.DETAILS]
            assert elden.actions[0].type == "moonlight"
            assert elden.actions[0].value == "gaming-01\tElden Ring"
            assert "\t" in elden.actions[0].value
            assert "moonlight" not in elden.actions[0].value
            assert elden.actions[1].type == "details"
            assert elden.actions[1].value == elden.id
            assert Capability.PLAY_VIDEO not in reqs

    async def test_uninstalled_game_has_details_only(self, provider):
        from home_player.models import Capability
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            await provider.poll()
            fortnite = next(i for i in provider.catalogue() if "Fortnite" in i.title)
            reqs = [c.requires for c in fortnite.actions]
            assert reqs == [Capability.DETAILS]
            assert fortnite.actions[0].type == "details"


GAMES_RESPONSE_ENRICHED = {
    "vm_hostname": "gaming-01",
    "games": [
        {
            "id": "steam-12345",
            "name": "Elden Ring",
            "source": "steam",
            "platform": "windows",
            "cover_url": "/covers/steam-12345.jpg",
            "state": "installed",
            "sunshine_app_name": "Elden Ring",
            "gpu_profile_recommended": "Q-12C",
            "emulator": None,
            "family_shared": False,
            "description": "Rise, Tarnished.",
            "genres": ["RPG", "Adventure"],
            "release_year": 2022,
            "rating": 89.5,
            "backdrop_url": "/backdrops/steam-12345.jpg",
            "logo_url": "/logos/steam-12345.png",
        },
        {
            "id": "epic-67890",
            "name": "Fortnite",
            "source": "epic",
            "platform": "windows",
            "cover_url": "/covers/epic-67890.jpg",
            "state": "not_installed",
            "sunshine_app_name": None,
            "gpu_profile_recommended": "Q-8C",
            "emulator": None,
            "family_shared": False,
            "description": None,
            "genres": [],
            "release_year": None,
            "rating": None,
            "backdrop_url": None,
            "logo_url": None,
        },
    ],
}


class TestGameSyncEnrichment:
    @pytest.fixture
    async def provider(self):
        p = GameSyncProvider()
        await p.setup({"url": "http://gaming-vm:9766"})
        return p

    async def _poll(self, provider, response):
        # The catalogue, not the row: these assert on mapping, and the row is
        # deliberately narrowed to installed games.
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=response):
            await provider.poll()
        return provider.catalogue()

    async def test_art_urls_route_through_backend_proxy(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        elden = next(i for i in items if "Elden" in i.title)
        assert elden.image_url == "/proxy/gamesync/backdrops/steam-12345.jpg"
        assert elden.poster_url == "/proxy/gamesync/covers/steam-12345.jpg"
        assert elden.logo_url == "/proxy/gamesync/logos/steam-12345.png"

    async def test_image_url_falls_back_to_cover_without_backdrop(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        fortnite = next(i for i in items if "Fortnite" in i.title)
        assert fortnite.image_url == "/proxy/gamesync/covers/epic-67890.jpg"
        assert fortnite.logo_url is None
        assert fortnite.metadata["has_backdrop"] is False

    async def test_empty_string_backdrop_is_not_has_backdrop(self, provider):
        # `_proxy_url("")` treats an empty string as absent (falls back to cover),
        # so `has_backdrop` must agree — otherwise the flag would falsely claim
        # a backdrop while the cover is what actually renders (letterboxing).
        response = {
            "vm_hostname": "gaming-01",
            "games": [{
                "id": "steam-2", "name": "Hollow Knight", "source": "steam",
                "cover_url": "/covers/hollow-knight.jpg", "state": "installed",
                "sunshine_app_name": "Hollow Knight", "gpu_profile_recommended": None,
                "backdrop_url": "",
            }],
        }
        items = await self._poll(provider, response)
        assert items[0].metadata["has_backdrop"] is False
        assert items[0].image_url == "/proxy/gamesync/covers/hollow-knight.jpg"

    async def test_enrichment_fields_land_in_metadata(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        elden = next(i for i in items if "Elden" in i.title)
        assert elden.metadata["description"] == "Rise, Tarnished."
        assert elden.metadata["genres"] == ["RPG", "Adventure"]
        assert elden.metadata["year"] == 2022
        assert elden.metadata["rating"] == 89.5
        assert elden.metadata["has_backdrop"] is True

    async def test_unenriched_game_omits_enrichment_keys(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        fortnite = next(i for i in items if "Fortnite" in i.title)
        for key in ("description", "genres", "year", "rating"):
            assert key not in fortnite.metadata

    async def test_thin_fixture_still_maps_with_proxied_cover(self, provider):
        # Degraded case: pre-enrichment payload (no new fields at all).
        items = await self._poll(provider, GAMES_RESPONSE)
        elden = next(i for i in items if "Elden" in i.title)
        assert elden.image_url == "/proxy/gamesync/covers/steam-12345.jpg"
        assert elden.poster_url == "/proxy/gamesync/covers/steam-12345.jpg"
        assert elden.logo_url is None
        assert elden.metadata["has_backdrop"] is False

    async def test_null_cover_yields_no_image(self, provider):
        response = {
            "vm_hostname": "gaming-01",
            "games": [{
                "id": "gog-1", "name": "Cyberpunk 2077", "source": "gog",
                "cover_url": None, "state": "installed",
                "sunshine_app_name": "Cyberpunk 2077",
                "gpu_profile_recommended": None,
            }],
        }
        items = await self._poll(provider, response)
        assert items[0].image_url is None
        assert items[0].poster_url is None

    async def test_absolute_urls_pass_through_unproxied(self, provider):
        response = {
            "vm_hostname": "gaming-01",
            "games": [{
                "id": "steam-1", "name": "Hades", "source": "steam",
                "cover_url": "https://cdn.example/hades.jpg", "state": "installed",
                "sunshine_app_name": "Hades", "gpu_profile_recommended": None,
            }],
        }
        items = await self._poll(provider, response)
        assert items[0].poster_url == "https://cdn.example/hades.jpg"


GAMES_RESPONSE_INSTALLING = {
    "vm_hostname": "gaming-01",
    "games": [
        {
            "id": "steam-12345", "name": "Elden Ring", "source": "steam",
            "state": "installed", "sunshine_app_name": "Elden Ring",
        },
        {
            "id": "epic-67890", "name": "Fortnite", "source": "epic",
            "state": "not_installed", "sunshine_app_name": None,
            "install": {
                "job_id": "j1", "game_id": "epic-67890", "state": "downloading",
                "percent": 42.5, "bytes_done": 1, "bytes_total": 2,
                "eta": "00:02:00", "reason": None,
            },
        },
        {
            "id": "gog-11111", "name": "Witcher 3", "source": "gog",
            "state": "not_installed", "sunshine_app_name": None, "install": None,
        },
    ],
}


class TestCatalogueSplit:
    """The homescreen row and the browse catalogue are different populations.

    Hundreds of owned titles must not land on the homescreen, but they all
    have to be reachable from the browse screen — so poll() narrows and
    catalogue() does not.
    """

    @pytest.fixture
    async def provider(self):
        p = GameSyncProvider()
        await p.setup({"url": "http://gaming-vm:9766"})
        return p

    async def test_games_row_holds_installed_games_only(self, provider):
        # GAMES_RESPONSE has no install in flight, so the row is purely
        # installed games. (The installing case is covered separately.)
        with patch.object(provider, "_get", new_callable=AsyncMock,
                          return_value=GAMES_RESPONSE):
            rows = await provider.poll()
        assert [i.title for i in rows[0].items] == ["Elden Ring"]

    async def test_catalogue_holds_every_game(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock,
                          return_value=GAMES_RESPONSE_INSTALLING):
            await provider.poll()
        titles = {i.title for i in provider.catalogue()}
        assert titles == {"Elden Ring", "Fortnite", "Witcher 3"}

    async def test_catalogue_is_empty_before_the_first_poll(self, provider):
        assert provider.catalogue() == []

    async def test_active_install_is_carried_in_metadata(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock,
                          return_value=GAMES_RESPONSE_INSTALLING):
            await provider.poll()
        fortnite = next(i for i in provider.catalogue() if i.title == "Fortnite")
        assert fortnite.metadata["install"]["state"] == "downloading"
        assert fortnite.metadata["install"]["percent"] == 42.5

    async def test_idle_game_has_no_install_key(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock,
                          return_value=GAMES_RESPONSE_INSTALLING):
            await provider.poll()
        witcher = next(i for i in provider.catalogue() if i.title == "Witcher 3")
        assert "install" not in witcher.metadata

    async def test_installing_game_still_appears_on_the_homescreen_row(self, provider):
        # An install in flight should be watchable without going to browse,
        # so a game with an active job joins the row even though it is not
        # yet installed.
        with patch.object(provider, "_get", new_callable=AsyncMock,
                          return_value=GAMES_RESPONSE_INSTALLING):
            rows = await provider.poll()
        assert {i.title for i in rows[0].items} == {"Elden Ring", "Fortnite"}

    async def test_catalogue_items_keep_their_actions(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock,
                          return_value=GAMES_RESPONSE_INSTALLING):
            await provider.poll()
        witcher = next(i for i in provider.catalogue() if i.title == "Witcher 3")
        assert [a.type for a in witcher.actions] == ["details"]

    async def test_no_installed_games_yields_no_row_but_a_catalogue(self, provider):
        payload = {
            "vm_hostname": "gaming-01",
            "games": [{"id": "gog-1", "name": "Only Owned", "source": "gog",
                       "state": "not_installed", "sunshine_app_name": None}],
        }
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=payload):
            rows = await provider.poll()
        assert rows == []
        assert [i.title for i in provider.catalogue()] == ["Only Owned"]


class TestSnapshot:
    async def _provider(self):
        provider = GameSyncProvider()
        await provider.setup({"url": "http://game-sync:9766"})
        return provider

    async def test_library_survives_the_vm_being_off(self, tmp_path):
        provider = await self._provider()
        provider.use_snapshot(tmp_path / "gamesync.json")
        with patch.object(provider, "_get", AsyncMock(return_value=GAMES_RESPONSE)):
            await provider.poll()

        restarted = await self._provider()
        restarted.use_snapshot(tmp_path / "gamesync.json")
        with patch.object(restarted, "_get", AsyncMock(side_effect=httpx.ConnectError("off"))):
            rows = await restarted.poll()

        assert [i.title for i in rows[0].items] == ["Elden Ring"]

    async def test_a_saved_install_is_not_shown_as_still_running(self, tmp_path):
        provider = await self._provider()
        provider.use_snapshot(tmp_path / "gamesync.json")
        data = {"games": [{"id": "steam-1", "name": "A", "source": "steam", "state": "installed",
                           "sunshine_app_name": "A", "install": {"state": "downloading"}}]}
        with patch.object(provider, "_get", AsyncMock(return_value=data)):
            await provider.poll()
        with patch.object(provider, "_get", AsyncMock(side_effect=httpx.ConnectError("off"))):
            rows = await provider.poll()
        assert "install" not in rows[0].items[0].metadata

    async def test_with_no_snapshot_the_failure_is_still_reported(self):
        provider = await self._provider()
        with patch.object(provider, "_get", AsyncMock(side_effect=httpx.ConnectError("off"))):
            with pytest.raises(httpx.ConnectError):
                await provider.poll()

    async def test_store_apps_and_host_come_from_the_response(self):
        provider = await self._provider()
        data = {"vm_hostname": "gaming", "games": [],
                "store_apps": [{"source": "steam", "sunshine_app_name": "Steam Big Picture"}]}
        with patch.object(provider, "_get", AsyncMock(return_value=data)):
            await provider.poll()
        assert provider.vm_host == "gaming"
        assert provider.store_apps()[0]["source"] == "steam"


class TestGameSyncRecency:
    async def test_recency_reaches_item_metadata(self):
        provider = GameSyncProvider()
        await provider.setup({"url": "http://gaming-vm:9766"})
        response = {"vm_hostname": "vm", "games": [
            {"id": "a", "name": "A", "source": "retroarch", "state": "installed",
             "last_played": 1700000000.5, "first_seen": 1600000000.0},
            {"id": "b", "name": "B", "source": "retroarch", "state": "installed",
             "last_played": None, "first_seen": None},
        ]}
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=response):
            await provider.poll()
        a, b = provider.catalogue()
        assert a.metadata["last_played"] == 1700000000.5
        assert a.metadata["added_at"] == 1600000000.0
        assert "last_played" not in b.metadata and "added_at" not in b.metadata


class TestPlaying:
    async def test_asks_game_sync_what_is_playing_without_waiting_long(self):
        seen = {}

        def handler(request: httpx.Request) -> httpx.Response:
            seen["path"] = request.url.path
            seen["timeout"] = request.extensions.get("timeout")
            return httpx.Response(200, json={"game_id": "steam-1", "phase": "starting", "since": 1.0})

        p = GameSyncProvider()
        await p.setup({"url": "http://gaming-vm:9766"})
        p._client = httpx.AsyncClient(base_url="http://gaming-vm:9766", transport=httpx.MockTransport(handler))
        assert await p.playing() == {"game_id": "steam-1", "phase": "starting", "since": 1.0}
        assert seen["path"] == "/playing"
        # Polled twice a second: a PC that's off must not stall it for long.
        assert seen["timeout"]["connect"] <= 2

    async def test_an_error_is_raised_for_the_caller_to_ignore(self):
        p = GameSyncProvider()
        await p.setup({"url": "http://gaming-vm:9766"})
        p._client = httpx.AsyncClient(
            base_url="http://gaming-vm:9766",
            transport=httpx.MockTransport(lambda r: httpx.Response(404)),
        )
        with pytest.raises(httpx.HTTPStatusError):
            await p.playing()
