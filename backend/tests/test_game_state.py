"""GameStateRelay — follows game-sync's GET /playing while a game streams, and
tells the web UI as `game_state` messages when the streamed game's phase changes.
"""
import asyncio

import httpx

from home_player.game_state import GameStateRelay


class StubProvider:
    id = "gamesync"

    def __init__(self, answers):
        # Each answer is one poll; the last repeats forever.
        self._answers = list(answers)
        self.polls = 0

    async def playing(self):
        self.polls += 1
        answer = self._answers[0]
        if len(self._answers) > 1:
            self._answers.pop(0)
        if isinstance(answer, Exception):
            raise answer
        return answer


class Recorder:
    def __init__(self):
        self.messages = []

    async def __call__(self, data):
        self.messages.append(data)


def relay_for(answers, **kw):
    provider = StubProvider(answers)
    recorder = Recorder()
    relay = GameStateRelay(lambda: provider, recorder, **kw)
    return relay, provider, recorder


def playing(game_id, phase):
    return {"game_id": game_id, "phase": phase, "since": 1.0}


async def test_a_change_for_the_streamed_game_is_broadcast_once():
    relay, _, recorder = relay_for([
        playing("steam-400", "starting"),
        playing("steam-400", "starting"),
        playing("steam-400", "on_screen"),
    ])
    relay.follow("gamesync:steam-400")
    for _ in range(3):
        await relay.tick()
    assert recorder.messages == [
        {"type": "game_state", "item_id": "gamesync:steam-400", "phase": "starting"},
        {"type": "game_state", "item_id": "gamesync:steam-400", "phase": "on_screen"},
    ]


async def test_another_game_or_nothing_counts_as_idle_for_the_streamed_one():
    relay, _, recorder = relay_for([
        playing("epic-Fortnite", "on_screen"),
        {"phase": "idle"},
        playing("steam-400", "starting"),
    ])
    relay.follow("gamesync:steam-400")
    for _ in range(3):
        await relay.tick()
    # Idle once: game-sync answers, but not about this game yet.
    assert [m["phase"] for m in recorder.messages] == ["idle", "starting"]
    assert all(m["item_id"] == "gamesync:steam-400" for m in recorder.messages)


async def test_errors_say_nothing_and_polling_carries_on():
    relay, provider, recorder = relay_for([
        httpx.ConnectError("vm off"),
        ValueError("not json"),
        playing("steam-400", "starting"),
    ])
    relay.follow("gamesync:steam-400")
    for _ in range(3):
        await relay.tick()
    assert provider.polls == 3
    assert [m["phase"] for m in recorder.messages] == ["starting"]


async def test_following_again_says_the_current_phase_afresh():
    relay, _, recorder = relay_for([playing("steam-400", "ended")])
    relay.follow("gamesync:steam-400")
    await relay.tick()
    relay.follow("gamesync:steam-400")
    await relay.tick()
    assert [m["phase"] for m in recorder.messages] == ["ended", "ended"]
    relay.stop()


async def test_only_game_sync_games_are_followed():
    relay, provider, _ = relay_for([{"phase": "idle"}])
    relay.follow("store:steam")
    assert not relay.following
    await relay.tick()
    assert provider.polls == 0


async def test_no_game_sync_means_no_polling():
    recorder = Recorder()
    relay = GameStateRelay(lambda: None, recorder)
    relay.follow("gamesync:steam-400")
    assert not relay.following
    await relay.tick()
    assert recorder.messages == []


async def test_polls_while_following_and_stops_when_told():
    relay, provider, recorder = relay_for([playing("steam-400", "starting")], interval=0.01)
    relay.follow("gamesync:steam-400")
    await asyncio.sleep(0.05)
    assert relay.following
    assert provider.polls >= 2
    relay.stop()
    await asyncio.sleep(0.02)
    polls = provider.polls
    await asyncio.sleep(0.05)
    assert provider.polls == polls
    assert not relay.following
    assert [m["phase"] for m in recorder.messages] == ["starting"]


async def test_stop_for_another_game_leaves_this_one_followed():
    relay, _, _ = relay_for([{"phase": "idle"}], interval=0.01)
    relay.follow("gamesync:steam-400")
    relay.stop("gamesync:steam-500")
    assert relay.following == "gamesync:steam-400"
    relay.stop("gamesync:steam-400")
    assert not relay.following


async def test_a_stream_that_never_goes_live_is_given_up_on():
    now = [0.0]
    relay, provider, _ = relay_for(
        [{"phase": "idle"}], interval=0.01, give_up_after=60.0, clock=lambda: now[0],
        is_live=lambda: False,
    )
    relay.follow("gamesync:steam-400")
    await asyncio.sleep(0.03)
    assert relay.following
    now[0] = 61.0
    await asyncio.sleep(0.03)
    assert not relay.following


async def test_a_live_stream_is_followed_for_as_long_as_it_lasts():
    now = [0.0]
    relay, _, _ = relay_for(
        [{"phase": "idle"}], interval=0.01, give_up_after=60.0, clock=lambda: now[0],
        is_live=lambda: True,
    )
    relay.follow("gamesync:steam-400")
    now[0] = 600.0
    await asyncio.sleep(0.03)
    assert relay.following == "gamesync:steam-400"
    await relay.aclose()
    assert not relay.following
