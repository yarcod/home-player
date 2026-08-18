"""Watched state for the upcoming composer.

Only Jellyfin knows whether something has been watched — Radarr and Seerr
both know a file exists, neither knows more.
"""
import httpx
import pytest
from unittest.mock import AsyncMock, patch

from home_player.providers.jellyfin import JellyfinProvider


@pytest.fixture
async def provider():
    p = JellyfinProvider()
    await p.setup({"url": "http://jf:8096", "api_token": "t", "user_id": "u1"})
    return p


async def test_watched_ids_are_namespaced_by_source(provider):
    # Namespaced so a movie's TMDB id can never collide with a series' TVDB id.
    payload = {"Items": [
        {"Name": "Dune", "Type": "Movie", "ProviderIds": {"Tmdb": "438631"}},
        {"Name": "Bosch", "Type": "Series", "ProviderIds": {"Tvdb": "121361"}},
    ]}
    with patch.object(provider, "_get", new_callable=AsyncMock, return_value=payload):
        assert await provider.watched_ids() == {"tmdb:438631", "tvdb:121361"}


async def test_an_item_with_both_ids_contributes_both(provider):
    payload = {"Items": [
        {"Name": "Bosch", "Type": "Series", "ProviderIds": {"Tvdb": "1", "Tmdb": "2"}},
    ]}
    with patch.object(provider, "_get", new_callable=AsyncMock, return_value=payload):
        assert await provider.watched_ids() == {"tvdb:1", "tmdb:2"}


async def test_items_without_provider_ids_are_skipped(provider):
    payload = {"Items": [{"Name": "Home video", "Type": "Movie", "ProviderIds": {}}]}
    with patch.object(provider, "_get", new_callable=AsyncMock, return_value=payload):
        assert await provider.watched_ids() == set()


async def test_provider_id_casing_is_tolerated(provider):
    # Jellyfin has shipped both "Tmdb" and "TMDB" over the years.
    payload = {"Items": [{"Name": "Dune", "Type": "Movie", "ProviderIds": {"TMDB": "7"}}]}
    with patch.object(provider, "_get", new_callable=AsyncMock, return_value=payload):
        assert await provider.watched_ids() == {"tmdb:7"}


async def test_unreachable_jellyfin_yields_an_empty_set(provider):
    # Degrades to showing an arrived title one poll longer, never to hiding
    # something that is genuinely still coming.
    err = httpx.ConnectError("down", request=httpx.Request("GET", "http://jf:8096/x"))
    with patch.object(provider, "_get", new_callable=AsyncMock, side_effect=err):
        assert await provider.watched_ids() == set()


async def test_unexpected_shape_yields_an_empty_set(provider):
    with patch.object(provider, "_get", new_callable=AsyncMock, return_value={"nope": 1}):
        assert await provider.watched_ids() == set()


async def test_query_asks_only_for_played_items(provider):
    seen = {}

    async def capture(path, **params):
        seen["path"], seen["params"] = path, params
        return {"Items": []}

    with patch.object(provider, "_get", new=capture):
        await provider.watched_ids()

    assert seen["params"].get("Filters") == "IsPlayed"
    assert "ProviderIds" in seen["params"].get("Fields", "")
    assert seen["params"].get("Recursive") in (True, "true")
