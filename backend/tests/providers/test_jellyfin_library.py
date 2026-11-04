"""Jellyfin item mapping for the Movies and TV sections."""
import pytest

from home_player.models import ActionType, Capability, ItemType
from home_player.providers.jellyfin import JellyfinProvider


def _mapper() -> JellyfinProvider:
    p = JellyfinProvider()
    p._user_id = "u"
    p._token = "t"
    return p


def _map(**raw):
    return _mapper()._map_item({"Id": "x1", "Name": "Name", **raw})


class TestSeriesMapping:
    def test_series_is_its_own_type(self):
        item = _map(Type="Series")
        assert item.type == ItemType.SERIES
        assert item.id == "jellyfin:series:x1"

    def test_series_only_opens_details(self):
        item = _map(Type="Series")
        assert [(c.type, c.value, c.requires) for c in item.actions] == [
            (ActionType.DETAILS, "jellyfin:series:x1", Capability.DETAILS),
        ]
        assert item.action.type == ActionType.DETAILS
        assert item.action.value == "jellyfin:series:x1"

    @pytest.mark.parametrize("kind", ["Movie", "Episode"])
    def test_movies_and_episodes_stay_playable(self, kind):
        item = _map(Type=kind)
        assert [c.type for c in item.actions] == [ActionType.URL, ActionType.DETAILS]
        assert item.actions[0].value == "/play/jellyfin/x1"
        assert item.action.type == ActionType.URL


class TestSharedMetadata:
    @pytest.mark.parametrize("kind", ["Movie", "Series", "Episode"])
    def test_lifted_when_upstream_has_it(self, kind):
        item = _map(Type=kind, CommunityRating=7.3, Genres=["Action", "Comedy"], OfficialRating="PG-13")
        assert item.metadata["rating"] == 73.0
        assert item.metadata["genres"] == ["Action", "Comedy"]
        assert item.metadata["certificate"] == "PG-13"

    @pytest.mark.parametrize("kind", ["Movie", "Series", "Episode"])
    def test_absent_rather_than_null(self, kind):
        item = _map(Type=kind, CommunityRating=None, Genres=[], OfficialRating=None)
        for key in ("rating", "genres", "certificate"):
            assert key not in item.metadata

    @pytest.mark.parametrize("raw, scaled", [(6.538, 65.4), (10, 100), (0.07, 0.7), (0, 0)])
    def test_rating_is_scaled_to_a_hundred(self, raw, scaled):
        assert _map(Type="Movie", CommunityRating=raw).metadata["rating"] == scaled


class TestEpisodeMetadata:
    def test_full_episode(self):
        item = _map(
            Type="Episode", Name="Pilot", SeriesName="Show", SeriesId="s1",
            ParentIndexNumber=2, IndexNumber=5, UserData={"Played": True},
        )
        assert item.metadata["series_id"] == "s1"
        assert item.metadata["season_number"] == 2
        assert item.metadata["episode_number"] == 5
        assert item.metadata["episode_title"] == "Pilot"
        assert item.metadata["played"] is True

    def test_season_and_episode_zero_are_real_numbers(self):
        item = _map(Type="Episode", ParentIndexNumber=0, IndexNumber=0)
        assert item.metadata["season_number"] == 0
        assert item.metadata["episode_number"] == 0

    def test_missing_fields_are_absent(self):
        item = _map(Type="Episode", UserData={"Played": False})
        for key in ("series_id", "season_number", "episode_number", "played"):
            assert key not in item.metadata

    def test_a_filename_is_not_an_episode_title(self):
        item = _map(Type="Episode", Name="Some.Show.S01E01.720p.WEB-DL.x264")
        assert "episode_title" not in item.metadata

    def test_a_movie_carries_no_episode_fields(self):
        item = _map(Type="Movie", SeriesId="s1", ParentIndexNumber=1, IndexNumber=1)
        for key in ("series_id", "season_number", "episode_number", "episode_title"):
            assert key not in item.metadata


class TestPlayed:
    def test_played_movie(self):
        assert _map(Type="Movie", UserData={"Played": True}).metadata["played"] is True

    def test_unplayed_movie_has_no_key(self):
        assert "played" not in _map(Type="Movie", UserData={"Played": False}).metadata
        assert "played" not in _map(Type="Movie").metadata
