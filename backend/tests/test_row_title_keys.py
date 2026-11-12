"""Rows the backend titles itself carry a key, so the UI can say them in its
own language. The English `title` stays as the fallback."""
from unittest.mock import AsyncMock, patch

import pytest

from home_player.cache import RowCache
from home_player.genres import genre_key
from home_player.models import Action, ActionType, CardStyle, Item, ItemType, Row
from home_player.providers.desktop import DesktopProvider
from home_player.providers.favorites import FavoritesProvider
from home_player.providers.gamesync import GameSyncProvider
from home_player.providers.jellyfin import JellyfinProvider
from home_player.providers.radarr import RadarrProvider
from home_player.providers.sonarr import SonarrProvider
from home_player.providers.waydroid import WaydroidProvider
from tests.providers import test_gamesync, test_jellyfin, test_radarr, test_sonarr
from tests.providers.test_jellyseerr import _poll, _request


def _keys(rows: list[Row]) -> dict[str, str | None]:
    return {r.id: r.title_key for r in rows}


async def _jellyfin() -> JellyfinProvider:
    p = JellyfinProvider()
    await p.setup({"url": "http://jellyfin:8096", "api_token": "t", "user_id": "u", "genre_rows": []})
    return p


async def test_fixed_rows_carry_title_keys(tmp_path):
    keys: dict[str, str | None] = {}

    jf = await _jellyfin()
    with patch.object(jf, "_get", new_callable=AsyncMock) as get:
        get.return_value = test_jellyfin.RESUME_RESPONSE
        keys.update(_keys(await jf._fetch_continue_watching()))
        get.return_value = test_jellyfin.NEXTUP_RESPONSE
        keys.update(_keys(await jf._fetch_up_next()))
        get.side_effect = [test_jellyfin.LATEST_MOVIES_RESPONSE, test_jellyfin.LATEST_EPISODES_RESPONSE]
        keys.update(_keys(await jf._fetch_recently_added()))

    games = GameSyncProvider()
    await games.setup({"url": "http://gaming-vm:9766"})
    with patch.object(games, "_get", new_callable=AsyncMock, return_value=test_gamesync.GAMES_RESPONSE):
        keys.update(_keys(await games.poll()))

    radarr = RadarrProvider()
    await radarr.setup({"url": "http://radarr:7878", "api_token": "t"})
    with patch.object(radarr, "_get", new_callable=AsyncMock, return_value=test_radarr.CALENDAR_RESPONSE):
        keys.update(_keys(await radarr.poll()))

    sonarr = SonarrProvider()
    await sonarr.setup({"url": "http://sonarr:8989", "api_token": "t"})
    with patch.object(sonarr, "_get", new_callable=AsyncMock, return_value=test_sonarr.CALENDAR_RESPONSE):
        keys.update(_keys(await sonarr.poll()))

    seerr = await _poll([_request(), _request(media_type="tv", tvdb=1, tmdb=2)])
    keys.update(_keys(seerr))

    (tmp_path / "ff.desktop").write_text("[Desktop Entry]\nType=Application\nName=Firefox\nExec=firefox\n")
    desktop = DesktopProvider()
    await desktop.setup({"apps": ["ff"], "_scan_dirs": [str(tmp_path)]})
    keys.update(_keys(await desktop.poll()))

    way = WaydroidProvider()
    await way.setup({"apps": [{"name": "Netflix", "package": "com.netflix.mediaclient"}]})
    keys.update(_keys(await way.poll()))

    cache = RowCache()
    cache.update("jellyfin", [Row(id="x", title="x", card_style=CardStyle.POSTER, priority=1, items=[
        Item(id="jellyfin:movie:abc", title="Dune", type=ItemType.MOVIE,
             action=Action(type=ActionType.URL, value="t"))])])
    fav = FavoritesProvider(cache=cache)
    await fav.setup({"items": ["jellyfin:movie:abc"]})
    keys.update(_keys(await fav.poll()))

    assert keys == {
        "continue-watching": "row-continue-watching",
        "up-next": "row-up-next",
        "recently-added-movies": "row-recently-added-movies",
        "recently-added-episodes": "row-recently-added-episodes",
        "games": "row-games",
        "apps": "row-apps",
        "favorites": "row-favorites",
        "upcoming-movies": "row-upcoming-movies",
        "upcoming-episodes": "row-upcoming-episodes",
    }


@pytest.mark.parametrize("name, key", [
    ("Science Fiction", "genre-science-fiction"),
    ("Action & Adventure", "genre-action-adventure"),
    ("Sci-Fi & Fantasy", "genre-sci-fi-fantasy"),
    ("TV Movie", "genre-tv-movie"),
    ("Comedy", "genre-comedy"),
])
def test_genre_key_is_slug(name, key):
    assert genre_key(name) == key


async def test_genre_row_key_is_slug():
    jf = await _jellyfin()
    with patch.object(jf, "_get", new_callable=AsyncMock, return_value=test_jellyfin.RESUME_RESPONSE):
        rows = await jf._fetch_genre("Science Fiction")
    assert rows[0].title == "Science Fiction"
    assert rows[0].title_key == "genre-science-fiction"


def test_merged_row_keeps_title_key():
    def row(items):
        return Row(id="apps", title="Apps", title_key="row-apps", card_style=CardStyle.POSTER,
                   priority=80, items=items)
    item = lambda i: Item(id=i, title=i, type=ItemType.APP, action=Action(type=ActionType.EXEC, value="t"))
    cache = RowCache()
    cache.update("desktop", [row([item("a")])])
    cache.update("waydroid", [row([item("b")])])
    assert [r.title_key for r in cache.get_all()] == ["row-apps"]
    assert cache.get("apps").title_key == "row-apps"
