"""InstallRelay — pushes game-sync install progress to clients over /ws.

Shaped deliberately like `launch_session` so the web client keeps a single
message-handling pattern rather than two that drift apart.
"""
import asyncio

import httpx
import pytest

from home_player.installs import InstallRelay


class StubProvider:
    id = "gamesync"

    def __init__(self, pages):
        # Each page is one poll's worth of jobs; the last repeats forever.
        self._pages = list(pages)
        self.polls = 0

    async def list_jobs(self):
        self.polls += 1
        if not self._pages:
            return []
        page = self._pages[0]
        if len(self._pages) > 1:
            self._pages.pop(0)
        if isinstance(page, Exception):
            raise page
        return page


class Recorder:
    def __init__(self):
        self.messages = []

    async def __call__(self, data):
        self.messages.append(data)


def _job(state="downloading", percent=10.0, job_id="j1", game_id="steam-400"):
    return {"job_id": job_id, "game_id": game_id, "state": state,
            "percent": percent, "bytes_done": 1, "bytes_total": 2,
            "eta": None, "reason": None}


async def _run_ticks(relay, n):
    """Drive exactly n poll cycles without waiting on wall-clock time."""
    for _ in range(n):
        await relay.tick()


async def test_running_job_is_broadcast():
    recorder = Recorder()
    relay = InstallRelay(StubProvider([[_job()]]), recorder)
    await _run_ticks(relay, 1)

    assert len(recorder.messages) == 1
    msg = recorder.messages[0]
    assert msg["type"] == "install_job"
    assert msg["state"] == "downloading"


async def test_message_carries_the_prefixed_item_id():
    # Clients key on home-player item ids, not game-sync's bare ids.
    recorder = Recorder()
    relay = InstallRelay(StubProvider([[_job()]]), recorder)
    await _run_ticks(relay, 1)
    assert recorder.messages[0]["item_id"] == "gamesync:steam-400"


async def test_unchanged_job_is_not_rebroadcast():
    recorder = Recorder()
    relay = InstallRelay(StubProvider([[_job()]]), recorder)
    await _run_ticks(relay, 3)
    assert len(recorder.messages) == 1


async def test_progress_change_is_rebroadcast():
    provider = StubProvider([[_job(percent=10.0)], [_job(percent=20.0)]])
    recorder = Recorder()
    relay = InstallRelay(provider, recorder)
    await _run_ticks(relay, 2)
    assert [m["percent"] for m in recorder.messages] == [10.0, 20.0]


async def test_terminal_state_is_broadcast_then_forgotten():
    provider = StubProvider([[_job(state="downloading")], [_job(state="done")]])
    recorder = Recorder()
    relay = InstallRelay(provider, recorder)
    await _run_ticks(relay, 3)

    states = [m["state"] for m in recorder.messages]
    assert states == ["downloading", "done"]


async def test_no_jobs_means_no_messages():
    recorder = Recorder()
    relay = InstallRelay(StubProvider([[]]), recorder)
    await _run_ticks(relay, 3)
    assert recorder.messages == []


async def test_provider_error_does_not_end_the_relay():
    err = httpx.ConnectError("down", request=httpx.Request("GET", "http://gs/x"))
    provider = StubProvider([err, [_job()]])
    recorder = Recorder()
    relay = InstallRelay(provider, recorder)

    await _run_ticks(relay, 2)
    # The failed poll is survived and the next one still reports.
    assert len(recorder.messages) == 1


async def test_repeated_failure_is_logged_once(caplog):
    # This polls every two seconds: a worker that stays broken must not bury
    # the rest of the log.
    error = httpx.ConnectError("down")
    provider = StubProvider([error, error, error, [], error])
    relay = InstallRelay(provider, Recorder())

    for _ in range(3):
        await relay.tick()
    assert len(caplog.records) == 1

    # Recovering re-arms it, so a later outage is still reported.
    await relay.tick()
    await relay.tick()
    assert len(caplog.records) == 2


async def test_run_stops_cleanly_when_cancelled():
    relay = InstallRelay(StubProvider([[_job()]]), Recorder(), interval=0.001)
    task = asyncio.create_task(relay.run())
    await asyncio.sleep(0.01)
    task.cancel()
    with pytest.raises(asyncio.CancelledError):
        await task


async def test_run_polls_repeatedly():
    provider = StubProvider([[_job()]])
    relay = InstallRelay(provider, Recorder(), interval=0.001)
    task = asyncio.create_task(relay.run())
    await asyncio.sleep(0.02)
    task.cancel()
    try:
        await task
    except asyncio.CancelledError:
        pass
    assert provider.polls > 1


async def test_lifecycle_callback_fires_when_a_job_appears_and_ends_not_on_progress():
    calls = []

    async def changed():
        calls.append(1)

    provider = StubProvider([[_job(percent=10.0)], [_job(percent=20.0)], [_job(state="done")]])
    relay = InstallRelay(provider, Recorder(), on_lifecycle=changed)
    await relay.tick()
    assert len(calls) == 1  # appeared
    await relay.tick()
    assert len(calls) == 1  # just progress
    await relay.tick()
    assert len(calls) == 2  # finished
