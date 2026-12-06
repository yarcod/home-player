"""Download progress from Radarr/Sonarr queues, and the watchers that push it.

The queue is the only place that knows a film is half-way down, or stuck
waiting for someone to import it by hand. Without it the TV shows the same
"Downloading" for ten minutes and for ten days.
"""
import pytest

from home_player.downloads import (
    DownloadWatcher,
    WakeWatcher,
    parse_timeleft,
    progress_by_identity,
    record_progress,
)


def _record(**kw):
    base = {"status": "downloading", "trackedDownloadStatus": "ok",
            "trackedDownloadState": "downloading", "size": 1000, "sizeleft": 250,
            "timeleft": "00:05:00"}
    base.update(kw)
    return base


class TestRecordProgress:
    def test_percent_is_what_has_arrived(self):
        assert record_progress(_record())["percent"] == 75.0

    def test_seconds_left_come_from_timeleft(self):
        assert record_progress(_record())["seconds_left"] == 300

    def test_a_record_with_no_size_has_no_percent(self):
        assert record_progress(_record(size=0, sizeleft=0))["percent"] is None

    def test_downloading(self):
        assert record_progress(_record())["state"] == "downloading"

    @pytest.mark.parametrize("status", ["queued", "delay", "paused"])
    def test_waiting_in_the_client_is_queued(self, status):
        assert record_progress(_record(status=status))["state"] == "queued"

    def test_a_warning_while_downloading_is_stalled(self):
        assert record_progress(_record(trackedDownloadStatus="warning"))["state"] == "stalled"

    @pytest.mark.parametrize("tracked", ["importPending", "importing"])
    def test_importing(self, tracked):
        r = _record(status="completed", trackedDownloadState=tracked, sizeleft=0)
        assert record_progress(r)["state"] == "importing"

    @pytest.mark.parametrize("tracked", ["importBlocked", "failedPending", "failed"])
    def test_needing_a_person_is_blocked(self, tracked):
        r = _record(status="completed", trackedDownloadState=tracked,
                    trackedDownloadStatus="warning", sizeleft=0)
        assert record_progress(r)["state"] == "blocked"

    def test_blocked_carries_the_reason(self):
        r = _record(trackedDownloadState="importBlocked", statusMessages=[
            {"title": "x", "messages": ["Manual Import required."]}])
        assert record_progress(r)["reason"] == "Manual Import required."


class TestParseTimeleft:
    @pytest.mark.parametrize("text,seconds", [
        ("00:05:00", 300), ("01:00:01", 3601), ("1.02:00:00", 93600), ("00:05:00.1234", 300), (None, None), ("junk", None),
    ])
    def test_parses(self, text, seconds):
        assert parse_timeleft(text) == seconds


class TestProgressByIdentity:
    def test_a_series_sums_its_episodes(self):
        records = [
            ("tvdb:5", _record(size=1000, sizeleft=1000)),
            ("tvdb:5", _record(size=1000, sizeleft=0)),
        ]
        assert progress_by_identity(records)["tvdb:5"]["percent"] == 50.0

    def test_the_most_urgent_state_wins(self):
        records = [
            ("tvdb:5", _record()),
            ("tvdb:5", _record(trackedDownloadState="importBlocked")),
        ]
        assert progress_by_identity(records)["tvdb:5"]["state"] == "blocked"

    def test_seconds_left_is_the_longest(self):
        records = [("tmdb:1", _record(timeleft="00:01:00")), ("tmdb:1", _record(timeleft="00:09:00"))]
        assert progress_by_identity(records)["tmdb:1"]["seconds_left"] == 540

    def test_records_without_identity_are_dropped(self):
        assert progress_by_identity([(None, _record())]) == {}


class FakeSource:
    def __init__(self, id, snapshots):
        self.id = id
        self._snapshots = list(snapshots)

    async def queue_progress(self):
        item = self._snapshots.pop(0) if len(self._snapshots) > 1 else self._snapshots[0]
        if isinstance(item, Exception):
            raise item
        return item


class TestDownloadWatcher:
    async def test_broadcasts_the_snapshot_on_change(self):
        sent = []
        source = FakeSource("radarr", [{"tmdb:1": {"percent": 10.0}}, {"tmdb:1": {"percent": 20.0}}])
        w = DownloadWatcher([source], _collect(sent))
        await w.tick()
        await w.tick()
        assert [m["items"]["tmdb:1"]["percent"] for m in sent] == [10.0, 20.0]
        assert sent[0]["type"] == "downloads"

    async def test_an_unchanged_queue_stays_silent(self):
        sent = []
        w = DownloadWatcher([FakeSource("radarr", [{"tmdb:1": {"percent": 10.0}}])], _collect(sent))
        await w.tick()
        await w.tick()
        assert len(sent) == 1

    async def test_a_title_arriving_or_leaving_refreshes_its_source(self):
        changed = []
        source = FakeSource("radarr", [{}, {"tmdb:1": {"percent": 1.0}}, {"tmdb:1": {"percent": 2.0}}, {}])

        async def on_change(ids):
            changed.append(set(ids))

        w = DownloadWatcher([source], _collect([]), on_change=on_change)
        for _ in range(4):
            await w.tick()
        # Grabbed, then finished: progress alone is not a change of membership.
        assert changed == [{"radarr"}, {"radarr"}]

    async def test_a_failing_source_keeps_its_last_snapshot(self):
        sent = []
        source = FakeSource("radarr", [{"tmdb:1": {"percent": 10.0}}, RuntimeError("down")])
        w = DownloadWatcher([source], _collect(sent))
        await w.tick()
        await w.tick()
        assert w.snapshot == {"tmdb:1": {"percent": 10.0}}
        assert len(sent) == 1

    async def test_sources_are_merged(self):
        w = DownloadWatcher([FakeSource("radarr", [{"tmdb:1": {}}]),
                             FakeSource("sonarr", [{"tvdb:2": {}}])], _collect([]))
        await w.tick()
        assert set(w.snapshot) == {"tmdb:1", "tvdb:2"}


class TestPace:
    async def test_quick_while_something_is_moving(self):
        w = DownloadWatcher([FakeSource("radarr", [{"tmdb:1": {"state": "downloading"}}])],
                            _collect([]), interval=15, active_interval=3)
        await w.tick()
        assert w.next_interval() == 3

    async def test_slow_when_only_blocked_or_idle(self):
        w = DownloadWatcher([FakeSource("radarr", [{"tmdb:1": {"state": "blocked"}}])],
                            _collect([]), interval=15, active_interval=3)
        await w.tick()
        assert w.next_interval() == 15


class TestWakeWatcher:
    async def test_a_jump_in_wall_time_is_a_wake(self):
        wall = iter([0.0, 10.0, 3600.0])
        mono = iter([0.0, 10.0, 20.0])
        woke = []

        async def on_wake():
            woke.append(True)

        w = WakeWatcher(on_wake, wall=lambda: next(wall), mono=lambda: next(mono))
        await w.tick()
        await w.tick()
        assert woke == [True]

    async def test_steady_time_is_not(self):
        wall = iter([0.0, 10.0, 20.0])
        mono = iter([0.0, 10.0, 20.0])
        woke = []

        async def on_wake():
            woke.append(True)

        w = WakeWatcher(on_wake, wall=lambda: next(wall), mono=lambda: next(mono))
        await w.tick()
        await w.tick()
        assert woke == []


def _collect(sent):
    async def broadcast(message):
        sent.append(message)
    return broadcast
