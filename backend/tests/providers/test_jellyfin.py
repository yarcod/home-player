import pytest
from unittest.mock import AsyncMock, patch

from home_player.models import CardStyle
from home_player.providers.jellyfin import JellyfinProvider, _video_frame_rate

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

    async def test_client_authenticates_with_mediabrowser_header(self, provider):
        # Jellyfin 12 answers 401 to a bare X-Emby-Token, which empties every
        # row this provider serves.
        assert provider._client.headers["Authorization"] == 'MediaBrowser Token="test-token"'
        assert "X-Emby-Token" not in provider._client.headers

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


def test_map_item_action_is_playback_negotiation_url():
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
    # Playback is negotiated at play time (PlaybackInfo + device profile), so
    # the action points at the backend /play endpoint — not a pre-baked
    # transcode URL that would force h264 on the server.
    assert url_c.value == "/play/jellyfin/abc"
    assert details_c.type == "details"
    assert details_c.value == "jellyfin:movie:abc"
    assert item.action.type == "url"
    assert item.action.value == "/play/jellyfin/abc"


def test_map_item_lifts_overview_into_description():
    p = JellyfinProvider()
    p._user_id = "u"
    p._token = "secret"
    raw = {"Id": "abc", "Type": "Movie", "Name": "Dune", "Overview": "Spice must flow."}
    item = p._map_item(raw)
    assert item.metadata["description"] == "Spice must flow."


def test_map_item_omits_description_without_overview():
    p = JellyfinProvider()
    p._user_id = "u"
    p._token = "secret"
    raw = {"Id": "abc", "Type": "Movie", "Name": "Dune"}
    item = p._map_item(raw)
    assert "description" not in item.metadata


class TestVideoFrameRate:
    def test_real_frame_rate_of_the_video_stream(self):
        source = {"MediaStreams": [
            {"Type": "Audio", "RealFrameRate": 48.0},
            {"Type": "Video", "RealFrameRate": 23.976, "AverageFrameRate": 25.0},
        ]}
        assert _video_frame_rate(source) == 23.976

    def test_falls_back_to_average(self):
        source = {"MediaStreams": [{"Type": "Video", "AverageFrameRate": 25.0}]}
        assert _video_frame_rate(source) == 25.0

    def test_none_with_neither(self):
        assert _video_frame_rate({"MediaStreams": [{"Type": "Video"}]}) is None
        assert _video_frame_rate({"MediaStreams": [{"Type": "Audio"}]}) is None
        assert _video_frame_rate({}) is None


class TestResolveStream:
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

    def _playback_info(self, media_source):
        return {"MediaSources": [media_source], "PlaySessionId": "ps1"}

    def _mock_client(self, provider, payload, user_data=None, get_side_effect=None):
        """Patch post (PlaybackInfo) and get (UserData resume fetch) together."""
        post_resp = AsyncMock()
        post_resp.json = lambda: payload
        post_resp.raise_for_status = lambda: None
        mock_post = AsyncMock(return_value=post_resp)
        get_resp = AsyncMock()
        get_resp.json = lambda: user_data or {}
        get_resp.raise_for_status = lambda: None
        if get_side_effect is not None:
            mock_get = AsyncMock(side_effect=get_side_effect)
        else:
            mock_get = AsyncMock(return_value=get_resp)
        ctx_post = patch.object(provider._client, "post", mock_post)
        ctx_get = patch.object(provider._client, "get", mock_get)
        return ctx_post, ctx_get, mock_post, mock_get

    async def test_transcoding_url_routed_through_stream_proxy(self, provider):
        payload = self._playback_info({
            "Id": "abc",
            "SupportsDirectPlay": False,
            "TranscodingUrl": "/videos/abc/master.m3u8?DeviceId=d&api_key=test-token&VideoCodec=hevc,h264",
        })
        cp, cg, _, _ = self._mock_client(provider, payload)
        with cp, cg:
            result = await provider.resolve_stream("abc", ["hevc", "h264"], ["aac"])
        assert result["play_method"] == "hls"
        assert result["url"] == (
            "/stream/jellyfin/videos/abc/master.m3u8?DeviceId=d&api_key=test-token&VideoCodec=hevc,h264"
        )

    async def test_direct_play_returns_static_stream_url(self, provider):
        payload = self._playback_info({
            "Id": "abc",
            "SupportsDirectPlay": True,
            "Container": "mp4",
        })
        cp, cg, _, _ = self._mock_client(provider, payload)
        with cp, cg:
            result = await provider.resolve_stream("abc", ["hevc", "h264"], ["aac"])
        assert result["play_method"] == "direct"
        assert result["url"].startswith("/stream/jellyfin/Videos/abc/stream")
        assert "static=true" in result["url"]
        assert "api_key=test-token" in result["url"]
        assert "MediaSourceId=abc" in result["url"]

    async def test_session_context_included_in_resolution(self, provider):
        for source, method in (
            ({"Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4", "RunTimeTicks": 33000000000}, "direct"),
            ({"Id": "ms9", "SupportsDirectPlay": False, "TranscodingUrl": "/videos/abc/master.m3u8?x=1",
              "RunTimeTicks": 33000000000}, "hls"),
        ):
            cp, cg, _, _ = self._mock_client(provider, self._playback_info(source))
            with cp, cg:
                result = await provider.resolve_stream("abc", ["h264"], ["aac"])
            assert result["play_method"] == method
            session = result["session"]
            assert session["play_session_id"] == "ps1"
            assert session["media_source_id"] == "ms9"
            assert session["runtime_ticks"] == 33000000000
            assert session["resume_ticks"] == 0

    async def test_resume_position_fetched_from_user_data(self, provider):
        payload = self._playback_info({"Id": "abc", "SupportsDirectPlay": True, "Container": "mp4"})
        cp, cg, _, mock_get = self._mock_client(
            provider, payload, user_data={"PlaybackPositionTicks": 1230000000}
        )
        with cp, cg:
            result = await provider.resolve_stream("abc", ["h264"], ["aac"])
        assert result["session"]["resume_ticks"] == 1230000000
        args, kwargs = mock_get.call_args
        assert args[0] == "/UserItems/abc/UserData"
        assert kwargs["params"]["userId"] == "user1"

    async def test_resume_fetch_failure_yields_zero_resume(self, provider):
        import httpx
        payload = self._playback_info({"Id": "abc", "SupportsDirectPlay": True, "Container": "mp4"})
        cp, cg, _, _ = self._mock_client(
            provider, payload, get_side_effect=httpx.ConnectError("boom")
        )
        with cp, cg:
            result = await provider.resolve_stream("abc", ["h264"], ["aac"])
        assert result["session"]["resume_ticks"] == 0

    async def test_device_profile_advertises_client_codecs(self, provider):
        payload = self._playback_info({
            "Id": "abc",
            "SupportsDirectPlay": False,
            "TranscodingUrl": "/videos/abc/master.m3u8?api_key=test-token",
        })
        cp, cg, mock_post, _ = self._mock_client(provider, payload)
        with cp, cg:
            await provider.resolve_stream("abc", ["hevc", "h264"], ["aac", "mp3"])
        args, kwargs = mock_post.call_args
        assert args[0] == "/Items/abc/PlaybackInfo"
        assert kwargs["params"]["userId"] == "user1"
        body = kwargs["json"]
        # High LAN bitrate ceiling — never let Jellyfin fall back to its tiny
        # default (which produced 416x234 @ 256kbps).
        assert body["MaxStreamingBitrate"] >= 100_000_000
        profile = body["DeviceProfile"]
        ts = [t for t in profile["TranscodingProfiles"] if t["Type"] == "Video"]
        assert len(ts) == 1
        # fMP4 HLS with the client's codec list => hevc sources stream-copy
        # instead of transcoding to h264 on the server.
        assert ts[0]["Protocol"] == "hls"
        assert ts[0]["Container"] == "mp4"
        assert ts[0]["VideoCodec"] == "hevc,h264"
        assert ts[0]["AudioCodec"] == "aac,mp3"
        dp = [d for d in profile["DirectPlayProfiles"] if d["Type"] == "Video"]
        assert dp and dp[0]["VideoCodec"] == "hevc,h264"
        # Text subtitles must be declared deliverable out-of-band; otherwise
        # Jellyfin burns them into the video, which forces a full re-encode
        # (observed: TranscodeReasons=SubtitleCodecNotSupported).
        sub_formats = {s["Format"] for s in profile["SubtitleProfiles"]}
        assert {"vtt", "srt", "subrip", "ass", "ssa"} <= sub_formats
        assert all(s["Method"] == "External" for s in profile["SubtitleProfiles"])

    async def test_burnin_subtitle_params_stripped_from_transcoding_url(self, provider):
        # Jellyfin auto-selects a subtitle track from user prefs and ignores
        # SubtitleStreamIndex=-1; a bitmap pick (DVDSUB/PGS) means burn-in =
        # full video re-encode on the server. The player renders no subs yet,
        # so drop the subtitle params from the transcode job entirely.
        # (Verified live: with params 260KB re-encoded segment [x264 v164],
        # without 5.6MB stream-copied segment [source x264 v140].)
        payload = self._playback_info({
            "Id": "abc",
            "SupportsDirectPlay": False,
            "TranscodingUrl": (
                "/videos/abc/master.m3u8?DeviceId=d&VideoCodec=h264"
                "&SubtitleStreamIndex=0&SubtitleMethod=Encode"
                "&TranscodeReasons=SubtitleCodecNotSupported"
            ),
        })
        cp, cg, _, _ = self._mock_client(provider, payload)
        with cp, cg:
            result = await provider.resolve_stream("abc", ["h264"], ["aac"])
        assert "SubtitleStreamIndex" not in result["url"]
        assert "SubtitleMethod" not in result["url"]
        assert "DeviceId=d" in result["url"]
        assert "VideoCodec=h264" in result["url"]

    async def test_no_media_sources_raises(self, provider):
        cp, cg, _, _ = self._mock_client(provider, {"MediaSources": []})
        with cp, cg:
            with pytest.raises(ValueError):
                await provider.resolve_stream("abc", ["h264"], ["aac"])

    _MEDIA_STREAMS = [
        {"Type": "Video", "Index": 0, "Codec": "h264"},
        {"Type": "Audio", "Index": 1, "Codec": "aac", "Language": "eng"},
        {"Type": "Subtitle", "Index": 2, "Codec": "subrip", "Language": "eng",
         "DisplayTitle": "English"},
        {"Type": "Subtitle", "Index": 3, "Codec": "dvdsub", "Language": "swe",
         "DisplayTitle": "Swedish (DVDSUB)"},
    ]

    async def test_subtitle_streams_listed_for_both_play_methods(self, provider):
        for source in (
            {"Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4",
             "MediaStreams": self._MEDIA_STREAMS},
            {"Id": "ms9", "SupportsDirectPlay": False,
             "TranscodingUrl": "/videos/abc/master.m3u8?x=1",
             "MediaStreams": self._MEDIA_STREAMS},
        ):
            cp, cg, _, _ = self._mock_client(provider, self._playback_info(source))
            with cp, cg:
                result = await provider.resolve_stream("abc", ["h264"], ["aac"])
            assert result["subtitles"] == [
                {"index": 2, "language": "eng", "title": "English", "codec": "subrip",
                 "is_text": True,
                 "url": "/stream/jellyfin/Videos/abc/ms9/Subtitles/2/Stream.vtt"},
                {"index": 3, "language": "swe", "title": "Swedish (DVDSUB)",
                 "codec": "dvdsub", "is_text": False, "url": None},
            ]

    async def test_frame_rate_reported_for_both_play_methods(self, provider):
        streams = [{"Type": "Video", "Index": 0, "RealFrameRate": 23.976023}]
        for source in (
            {"Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4",
             "MediaStreams": streams},
            {"Id": "ms9", "SupportsDirectPlay": False,
             "TranscodingUrl": "/videos/abc/master.m3u8?x=1",
             "MediaStreams": streams},
        ):
            cp, cg, _, _ = self._mock_client(provider, self._playback_info(source))
            with cp, cg:
                result = await provider.resolve_stream("abc", ["h264"], ["aac"])
            assert result["frame_rate"] == 23.976023

    async def test_no_subtitle_streams_yields_empty_list(self, provider):
        payload = self._playback_info(
            {"Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4"}
        )
        cp, cg, _, _ = self._mock_client(provider, payload)
        with cp, cg:
            result = await provider.resolve_stream("abc", ["h264"], ["aac"])
        assert result["subtitles"] == []

    async def test_explicit_subtitle_index_forces_burnin_transcode(self, provider):
        # Explicit bitmap-subtitle opt-in: the index goes into the
        # PlaybackInfo body, direct play is disabled (burn-in only exists in
        # a transcode), and the subtitle params survive in the TranscodingUrl.
        payload = self._playback_info({
            "Id": "ms9",
            "SupportsDirectPlay": False,
            "TranscodingUrl": (
                "/videos/abc/master.m3u8?DeviceId=d&VideoCodec=h264"
                "&SubtitleStreamIndex=3&SubtitleMethod=Encode"
            ),
        })
        cp, cg, mock_post, _ = self._mock_client(provider, payload)
        with cp, cg:
            result = await provider.resolve_stream(
                "abc", ["h264"], ["aac"], subtitle_stream_index=3
            )
        body = mock_post.call_args.kwargs["json"]
        assert body["SubtitleStreamIndex"] == 3
        assert body["EnableDirectPlay"] is False
        assert "SubtitleStreamIndex=3" in result["url"]
        assert "SubtitleMethod=Encode" in result["url"]

    async def test_no_subtitle_index_omits_field_and_keeps_direct_play(self, provider):
        payload = self._playback_info(
            {"Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4"}
        )
        cp, cg, mock_post, _ = self._mock_client(provider, payload)
        with cp, cg:
            await provider.resolve_stream("abc", ["h264"], ["aac"])
        body = mock_post.call_args.kwargs["json"]
        assert "SubtitleStreamIndex" not in body
        assert body["EnableDirectPlay"] is True

    _AUDIO_STREAMS = [
        {"Type": "Video", "Index": 0, "Codec": "h264"},
        {"Type": "Audio", "Index": 1, "Codec": "eac3", "Language": "eng",
         "DisplayTitle": "English - Dolby Digital+ - 5.1", "Channels": 6},
        {"Type": "Audio", "Index": 2, "Codec": "eac3", "Language": "spa",
         "DisplayTitle": "Español - Dolby Digital+ - 5.1", "Channels": 6},
        {"Type": "Subtitle", "Index": 3, "Codec": "subrip", "Language": "eng"},
    ]

    async def test_audio_streams_listed_for_both_play_methods(self, provider):
        for source in (
            {"Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4",
             "MediaStreams": self._AUDIO_STREAMS},
            {"Id": "ms9", "SupportsDirectPlay": False,
             "TranscodingUrl": "/videos/abc/master.m3u8?x=1",
             "MediaStreams": self._AUDIO_STREAMS},
        ):
            cp, cg, _, _ = self._mock_client(provider, self._playback_info(source))
            with cp, cg:
                result = await provider.resolve_stream("abc", ["h264"], ["aac"])
            assert result["audio_tracks"] == [
                {"index": 1, "language": "eng", "title": "English - Dolby Digital+ - 5.1",
                 "channels": 6, "codec": "eac3"},
                {"index": 2, "language": "spa", "title": "Español - Dolby Digital+ - 5.1",
                 "channels": 6, "codec": "eac3"},
            ]

    async def test_no_audio_streams_yields_empty_list(self, provider):
        payload = self._playback_info(
            {"Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4"}
        )
        cp, cg, _, _ = self._mock_client(provider, payload)
        with cp, cg:
            result = await provider.resolve_stream("abc", ["h264"], ["aac"])
        assert result["audio_tracks"] == []

    async def test_default_audio_index_reported_for_active_track_marking(self, provider):
        payload = self._playback_info({
            "Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4",
            "MediaStreams": self._AUDIO_STREAMS,
            "DefaultAudioStreamIndex": 2,
        })
        cp, cg, _, _ = self._mock_client(provider, payload)
        with cp, cg:
            result = await provider.resolve_stream("abc", ["h264"], ["aac"])
        assert result["audio_stream_index"] == 2

    async def test_missing_default_audio_index_yields_none(self, provider):
        payload = self._playback_info(
            {"Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4"}
        )
        cp, cg, _, _ = self._mock_client(provider, payload)
        with cp, cg:
            result = await provider.resolve_stream("abc", ["h264"], ["aac"])
        assert result["audio_stream_index"] is None

    async def test_explicit_audio_index_selects_track_and_disables_direct_play(self, provider):
        # A non-default audio track only exists in a remux/transcode: with
        # direct play left on, Jellyfin serves the original file and the
        # selection is silently dropped.
        payload = self._playback_info({
            "Id": "ms9",
            "SupportsDirectPlay": False,
            "TranscodingUrl": "/videos/abc/master.m3u8?AudioStreamIndex=2&VideoCodec=h264",
        })
        cp, cg, mock_post, _ = self._mock_client(provider, payload)
        with cp, cg:
            result = await provider.resolve_stream(
                "abc", ["h264"], ["aac"], audio_stream_index=2
            )
        body = mock_post.call_args.kwargs["json"]
        assert body["AudioStreamIndex"] == 2
        assert body["EnableDirectPlay"] is False
        assert "AudioStreamIndex=2" in result["url"]

    async def test_media_source_id_included_in_playback_info_body(self, provider):
        # Verified live (Jellyfin 10.11.8): AudioStreamIndex in the
        # PlaybackInfo body (or query) is silently ignored unless the request
        # also names a matching MediaSourceId. The client carries the id from
        # its session, so re-negotiation passes it back.
        payload = self._playback_info({
            "Id": "ms9",
            "SupportsDirectPlay": False,
            "TranscodingUrl": "/videos/abc/master.m3u8?AudioStreamIndex=2",
        })
        cp, cg, mock_post, _ = self._mock_client(provider, payload)
        with cp, cg:
            await provider.resolve_stream(
                "abc", ["h264"], ["aac"], audio_stream_index=2, media_source_id="ms9"
            )
        body = mock_post.call_args.kwargs["json"]
        assert body["MediaSourceId"] == "ms9"
        assert body["AudioStreamIndex"] == 2

    async def test_no_media_source_id_omits_field(self, provider):
        payload = self._playback_info(
            {"Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4"}
        )
        cp, cg, mock_post, _ = self._mock_client(provider, payload)
        with cp, cg:
            await provider.resolve_stream("abc", ["h264"], ["aac"])
        body = mock_post.call_args.kwargs["json"]
        assert "MediaSourceId" not in body

    async def test_no_audio_index_omits_field_and_keeps_direct_play(self, provider):
        payload = self._playback_info(
            {"Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4"}
        )
        cp, cg, mock_post, _ = self._mock_client(provider, payload)
        with cp, cg:
            await provider.resolve_stream("abc", ["h264"], ["aac"])
        body = mock_post.call_args.kwargs["json"]
        assert "AudioStreamIndex" not in body
        assert body["EnableDirectPlay"] is True

    async def test_subtitle_without_display_title_or_language_still_listed(self, provider):
        payload = self._playback_info({
            "Id": "ms9", "SupportsDirectPlay": True, "Container": "mp4",
            "MediaStreams": [{"Type": "Subtitle", "Index": 4, "Codec": "ass"}],
        })
        cp, cg, _, _ = self._mock_client(provider, payload)
        with cp, cg:
            result = await provider.resolve_stream("abc", ["h264"], ["aac"])
        assert result["subtitles"] == [
            {"index": 4, "language": None, "title": None, "codec": "ass",
             "is_text": True,
             "url": "/stream/jellyfin/Videos/abc/ms9/Subtitles/4/Stream.vtt"},
        ]


class TestReportPlayback:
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

    def _mock_post(self, provider):
        resp = AsyncMock()
        resp.json = lambda: {}
        resp.raise_for_status = lambda: None
        mock_post = AsyncMock(return_value=resp)
        return patch.object(provider._client, "post", mock_post), mock_post

    async def _report(self, provider, mock_post, **overrides):
        kwargs = dict(
            item_id="abc",
            event="progress",
            position_ticks=3000000000,
            play_session_id="ps1",
            media_source_id="ms9",
            play_method="hls",
            is_paused=False,
            runtime_ticks=33000000000,
        )
        kwargs.update(overrides)
        await provider.report_playback(**kwargs)
        return mock_post.call_args_list

    async def test_started_maps_to_sessions_playing(self, provider):
        ctx, mock_post = self._mock_post(provider)
        with ctx:
            calls = await self._report(
                provider, mock_post, event="started", play_method="direct", position_ticks=0
            )
        # Started: session report only, no UserData dual-write yet.
        assert len(calls) == 1
        args, kwargs = calls[0]
        assert args[0] == "/Sessions/Playing"
        body = kwargs["json"]
        assert body["ItemId"] == "abc"
        assert body["MediaSourceId"] == "ms9"
        assert body["PlaySessionId"] == "ps1"
        assert body["PlayMethod"] == "DirectPlay"
        assert body["IsPaused"] is False
        assert body["CanSeek"] is True

    async def test_progress_carries_position_pause_and_transcode_playmethod(self, provider):
        ctx, mock_post = self._mock_post(provider)
        with ctx:
            calls = await self._report(provider, mock_post, is_paused=True)
        args, kwargs = calls[0]
        assert args[0] == "/Sessions/Playing/Progress"
        assert kwargs["json"]["PlayMethod"] == "Transcode"
        assert kwargs["json"]["IsPaused"] is True
        assert kwargs["json"]["PositionTicks"] == 3000000000
        # H1 fallback: API-key sessions aren't user-attributed, so the position
        # must be dual-written to UserData or Continue Watching never updates.
        args2, kwargs2 = calls[1]
        assert args2[0] == "/UserItems/abc/UserData"
        assert kwargs2["params"]["userId"] == "user1"
        body2 = kwargs2["json"]
        assert body2["PlaybackPositionTicks"] == 3000000000
        # Verified live: without LastPlayedDate the item never shows up in
        # Jellyfin's Resume (Continue Watching) list, position alone is not
        # enough.
        assert body2["LastPlayedDate"].endswith("Z") or "+" in body2["LastPlayedDate"]

    async def test_stopped_posts_stopped_without_playstate_fields(self, provider):
        ctx, mock_post = self._mock_post(provider)
        with ctx:
            calls = await self._report(provider, mock_post, event="stopped")
        args, kwargs = calls[0]
        assert args[0] == "/Sessions/Playing/Stopped"
        body = kwargs["json"]
        assert body["Failed"] is False
        assert "IsPaused" not in body
        assert "PlayMethod" not in body

    async def test_stopped_past_90pct_marks_played(self, provider):
        ctx, mock_post = self._mock_post(provider)
        with ctx:
            calls = await self._report(
                provider, mock_post, event="stopped",
                position_ticks=31000000000, runtime_ticks=33000000000,
            )
        _, kwargs2 = calls[1]
        body2 = kwargs2["json"]
        assert body2["Played"] is True
        assert body2["PlaybackPositionTicks"] == 0
        assert "LastPlayedDate" in body2

    async def test_position_below_min_resets_to_zero(self, provider):
        ctx, mock_post = self._mock_post(provider)
        with ctx:
            calls = await self._report(provider, mock_post, position_ticks=600000000)
        _, kwargs2 = calls[1]
        assert kwargs2["json"] == {"PlaybackPositionTicks": 0}

    async def test_reports_use_mediabrowser_auth_header(self, provider):
        # Bare X-Emby-Token hangs /Sessions/Playing* on the live server; the
        # MediaBrowser Authorization header (with a device identity) is required.
        ctx, mock_post = self._mock_post(provider)
        with ctx:
            calls = await self._report(provider, mock_post)
        _, kwargs = calls[0]
        auth = kwargs["headers"]["Authorization"]
        assert auth.startswith("MediaBrowser ")
        assert 'Token="test-token"' in auth
        assert "DeviceId=" in auth

    async def test_reports_use_per_playback_device_identity(self, provider):
        # One shared DeviceId coalesces every playback into a single Jellyfin
        # session, and Jellyfin's own delayed session flush then overwrites
        # item UserData with stale positions from the *previous* item —
        # clobbering the explicit dual-write (verified live: a movie's resume
        # point set to 600s was rewritten seconds after an episode's stopped
        # report). A DeviceId per play session keeps Jellyfin's bookkeeping
        # scoped to the item it actually belongs to.
        ctx, mock_post = self._mock_post(provider)
        with ctx:
            calls_a = await self._report(provider, mock_post, play_session_id="ps1")
            calls_b = await self._report(provider, mock_post, play_session_id="ps2")
        auth_a = calls_a[0].kwargs["headers"]["Authorization"]
        auth_b = calls_b[-2].kwargs["headers"]["Authorization"]
        assert 'DeviceId="homeplayer-backend-ps1"' in auth_a
        assert 'DeviceId="homeplayer-backend-ps2"' in auth_b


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


class TestEpisodeArtFallsBackToTheSeries:
    """An episode's own Primary is a screenshot; the hero needs series fanart."""

    @pytest.fixture
    async def mapper(self):
        p = JellyfinProvider()
        await p.setup({"url": "http://jf:8096", "api_token": "t", "user_id": "u"})
        return p._map_item

    async def test_episode_uses_the_series_backdrop(self, mapper):
        item = mapper({
            "Id": "ep1", "Name": "Path of the Jedi", "Type": "Episode",
            "SeriesName": "Star Wars Rebels",
            "BackdropImageTags": [],
            "ParentBackdropImageTags": ["tag"],
            "ParentBackdropItemId": "series1",
            "ImageTags": {"Primary": "p"},
        })
        assert item.image_url == "/proxy/jellyfin/Items/series1/Images/Backdrop?maxWidth=1920"

    async def test_episode_uses_the_series_logo(self, mapper):
        item = mapper({
            "Id": "ep1", "Name": "E", "Type": "Episode",
            "ParentLogoImageTags": ["tag"], "ParentLogoItemId": "series1",
            "ImageTags": {},
        })
        assert item.logo_url == "/proxy/jellyfin/Items/series1/Images/Logo?maxWidth=800"

    async def test_an_items_own_backdrop_still_wins(self, mapper):
        item = mapper({
            "Id": "m1", "Name": "Dune", "Type": "Movie",
            "BackdropImageTags": ["tag"],
            "ParentBackdropImageTags": ["other"], "ParentBackdropItemId": "nope",
            "ImageTags": {},
        })
        assert item.image_url == "/proxy/jellyfin/Items/m1/Images/Backdrop?maxWidth=1920"

    async def test_poster_is_screen_sized(self, mapper):
        # Originals run to 2000x3000 for a card a few hundred pixels wide; on
        # an 8 GB iGPU box the decoded originals starved the whole system.
        item = mapper({"Id": "m1", "Name": "Dune", "Type": "Movie", "ImageTags": {"Primary": "p"}})
        assert item.poster_url == "/proxy/jellyfin/Items/m1/Images/Primary?maxWidth=600"

    async def test_no_art_anywhere_leaves_it_none(self, mapper):
        item = mapper({"Id": "x", "Name": "N", "Type": "Movie", "ImageTags": {}})
        assert item.image_url is None
        assert item.logo_url is None


class TestUserDataWrites:
    """Marking watched and clearing a resume point from the TV."""

    @pytest.fixture
    async def provider(self):
        p = JellyfinProvider()
        await p.setup({"url": "http://jf:8096", "api_token": "t", "user_id": "user1"})
        return p

    async def _post(self, provider, call):
        resp = AsyncMock()
        resp.raise_for_status = lambda: None
        mock_post = AsyncMock(return_value=resp)
        with patch.object(provider._client, "post", mock_post):
            await call
        return mock_post.call_args_list

    async def test_set_played_posts_user_data(self, provider):
        calls = await self._post(provider, provider.set_played("abc", True))
        assert len(calls) == 1
        args, kwargs = calls[0]
        assert args[0] == "/UserItems/abc/UserData"
        assert kwargs["params"] == {"userId": "user1"}
        assert kwargs["json"] == {"Played": True}
        calls = await self._post(provider, provider.set_played("abc", False))
        assert calls[0][1]["json"] == {"Played": False}

    async def test_reset_position_posts_zero(self, provider):
        calls = await self._post(provider, provider.reset_position("abc"))
        args, kwargs = calls[0]
        assert args[0] == "/UserItems/abc/UserData"
        assert kwargs["params"] == {"userId": "user1"}
        assert kwargs["json"] == {"PlaybackPositionTicks": 0}
