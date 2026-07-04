import pytest
from unittest.mock import AsyncMock, patch

from home_player.models import CardStyle
from home_player.providers.jellyfin import JellyfinProvider

RESUME_RESPONSE = {
    "Items": [
        {
            "Id": "abc123",
            "Name": "Farewell",
            "Type": "Episode",
            "SeriesName": "Severance",
            "ParentIndexNumber": 2,
            "IndexNumber": 7,
            "ImageTags": {"Primary": "tag1"},
            "BackdropImageTags": ["bd1"],
            "UserData": {"PlaybackPositionTicks": 15000000000, "PlayedPercentage": 45.0},
            "RunTimeTicks": 33000000000,
        }
    ],
    "TotalRecordCount": 1,
}

NEXTUP_RESPONSE = {
    "Items": [
        {
            "Id": "def456",
            "Name": "Pop",
            "Type": "Episode",
            "SeriesName": "The Bear",
            "ParentIndexNumber": 2,
            "IndexNumber": 5,
            "ImageTags": {"Primary": "tag2"},
            "BackdropImageTags": ["bd2"],
            "UserData": {"PlaybackPositionTicks": 0, "PlayedPercentage": 0},
            "RunTimeTicks": 19200000000,
        }
    ],
    "TotalRecordCount": 1,
}

LATEST_MOVIES_RESPONSE = [
    {
        "Id": "mov1",
        "Name": "Dune: Part Two",
        "Type": "Movie",
        "ProductionYear": 2024,
        "ImageTags": {"Primary": "tag3"},
        "BackdropImageTags": ["bd3"],
        "UserData": {"PlaybackPositionTicks": 0},
        "RunTimeTicks": 99600000000,
    }
]

LATEST_EPISODES_RESPONSE = [
    {
        "Id": "ep1",
        "Name": "Pilot",
        "Type": "Episode",
        "SeriesName": "New Show",
        "ParentIndexNumber": 1,
        "IndexNumber": 1,
        "ImageTags": {"Primary": "tag4"},
        "BackdropImageTags": ["bd4"],
        "UserData": {"PlaybackPositionTicks": 0},
        "RunTimeTicks": 36000000000,
    }
]


class TestJellyfinProvider:
    @pytest.fixture
    async def provider(self):
        p = JellyfinProvider()
        await p.setup({
            "url": "http://jellyfin:8096",
            "api_token": "test-token",
            "user_id": "user1",
            "genre_rows": [],
        })
        return p

    async def test_continue_watching_row(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock) as mock_get:
            mock_get.return_value = RESUME_RESPONSE
            rows = await provider._fetch_continue_watching()
            assert len(rows) == 1
            row = rows[0]
            assert row.id == "continue-watching"
            assert row.card_style == CardStyle.LANDSCAPE_INSET
            assert len(row.items) == 1
            item = row.items[0]
            assert item.title == "Severance"
            assert item.subtitle == "S2 E7 · Farewell"
            assert item.progress == pytest.approx(0.45, abs=0.01)

    async def test_up_next_row(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock) as mock_get:
            mock_get.return_value = NEXTUP_RESPONSE
            rows = await provider._fetch_up_next()
            assert len(rows) == 1
            assert rows[0].id == "up-next"
            assert rows[0].items[0].title == "The Bear"

    async def test_logo_url_only_set_when_logo_exists(self, provider):
        """C3: logo_url should only be set when Logo image tag exists."""
        with patch.object(provider, "_get", new_callable=AsyncMock) as mock_get:
            mock_get.return_value = RESUME_RESPONSE
            rows = await provider._fetch_continue_watching()
            item = rows[0].items[0]
            # RESUME_RESPONSE has no Logo in ImageTags
            assert item.logo_url is None

    async def test_logo_url_set_when_logo_tag_present(self, provider):
        resp = {"Items": [{
            **RESUME_RESPONSE["Items"][0],
            "ImageTags": {"Primary": "tag1", "Logo": "logo1"},
        }], "TotalRecordCount": 1}
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=resp):
            rows = await provider._fetch_continue_watching()
            item = rows[0].items[0]
            assert item.logo_url is not None
            assert "/Images/Logo" in item.logo_url

    async def test_recently_added_splits_movies_and_episodes(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock) as mock_get:
            mock_get.side_effect = [LATEST_MOVIES_RESPONSE, LATEST_EPISODES_RESPONSE]
            rows = await provider._fetch_recently_added()
            ids = {r.id for r in rows}
            assert "recently-added-movies" in ids
            assert "recently-added-episodes" in ids
            movie_row = next(r for r in rows if r.id == "recently-added-movies")
            assert movie_row.card_style == CardStyle.POSTER
            ep_row = next(r for r in rows if r.id == "recently-added-episodes")
            assert ep_row.card_style == CardStyle.LANDSCAPE


def test_map_item_has_real_stream_url_then_details():
    from home_player.providers.jellyfin import JellyfinProvider
    from home_player.models import Capability
    p = JellyfinProvider()
    p._user_id = "u"
    p._token = "secret"
    raw = {"Id": "abc", "Type": "Movie", "Name": "Dune", "ImageTags": {"Primary": "t"}}
    item = p._map_item(raw)
    reqs = [c.requires for c in item.actions]
    assert reqs == [Capability.PLAY_VIDEO, Capability.DETAILS]
    url_c, details_c = item.actions
    assert url_c.type == "url"
    # HLS (browser-decodable + seekable), routed through the streaming proxy.
    assert url_c.value.startswith("/stream/jellyfin/Videos/abc/master.m3u8")
    assert "TranscodingProtocol=hls" in url_c.value
    assert "api_key=secret" in url_c.value
    assert "static=true" not in url_c.value  # no longer direct-play
    assert "jellyfin://" not in url_c.value
    assert details_c.type == "details"
    assert details_c.value == "jellyfin:movie:abc"
    assert item.action.type == "url"


class TestEpisodeSubtitleFallbacks:
    """Episodes with missing/garbage metadata should not surface "S1 E?" or raw
    release filenames as subtitles."""

    def _map(self, **overrides):
        p = JellyfinProvider()
        p._user_id = "u"
        p._token = "t"
        raw = {"Id": "ep1", "Type": "Episode", "SeriesName": "Show", **overrides}
        return p._map_item(raw)

    def test_full_metadata_unchanged(self):
        item = self._map(Name="Killahead, Part One", ParentIndexNumber=1, IndexNumber=6)
        assert item.subtitle == "S1 E6 · Killahead, Part One"

    def test_filename_name_with_missing_episode_number_drops_subtitle(self):
        item = self._map(
            Name="BBC.Planet.Earth.II.3of6.Jungles.1080p.HDTV.x265.AAC",
            ParentIndexNumber=1,
        )
        assert item.subtitle == "S1"

    def test_filename_name_with_full_numbers_keeps_numbers_only(self):
        item = self._map(
            Name="Historieatarna.S01E06.SWEDiSH.REPACK.720p.HDTV.x264-GRUPP",
            ParentIndexNumber=1,
            IndexNumber=6,
        )
        assert item.subtitle == "S1 E6"

    def test_clean_name_with_missing_season_keeps_name(self):
        item = self._map(Name="The Boy in the Iceberg", IndexNumber=1)
        assert item.subtitle == "E1 · The Boy in the Iceberg"

    def test_no_numbers_filename_name_gives_no_subtitle(self):
        item = self._map(Name="Some.Show.S01E01.720p.WEB-DL.x264")
        assert item.subtitle is None
