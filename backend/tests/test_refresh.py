"""POST /refresh — bring the rows up to date when attention returns.

A 15-minute poll is the wrong granularity for "I just woke the TV", but a
waking device must not become a way to hammer Seerr, Radarr and Sonarr.
"""
from fastapi.testclient import TestClient

from home_player.cache import RowCache
from home_player.main import create_app
from home_player.models import CardStyle, Row


class CountingProvider:
    id = "counting"
    poll_interval = 900

    def __init__(self, fail=False):
        self.polls = 0
        self._fail = fail

    async def setup(self, config):
        pass

    async def poll(self):
        self.polls += 1
        if self._fail:
            raise RuntimeError("upstream down")
        return [Row(id="upcoming-movies", title="U", card_style=CardStyle.POSTER,
                    priority=70, items=[])]


class StubRegistry:
    def __init__(self, providers):
        self._providers = providers

    def get(self, provider_id):
        return next((p for p in self._providers if p.id == provider_id), None)

    def all(self):
        return list(self._providers)


def _client(providers, now):
    app = create_app(cache=RowCache(), registry=StubRegistry(providers))
    app.state.clock = now
    return TestClient(app)


def test_refresh_polls_every_provider():
    p = CountingProvider()
    assert _client([p], lambda: 1000.0).post("/refresh").status_code == 202
    assert p.polls == 1


def test_a_second_call_inside_the_floor_does_nothing():
    # A waking device must not become a way to hammer three upstreams.
    p = CountingProvider()
    client = _client([p], lambda: 1000.0)
    client.post("/refresh")
    client.post("/refresh")
    assert p.polls == 1


def test_the_debounced_call_still_answers_202():
    # The caller cannot tell the difference, so it will not retry.
    p = CountingProvider()
    client = _client([p], lambda: 1000.0)
    client.post("/refresh")
    assert client.post("/refresh").status_code == 202


def test_a_call_after_the_floor_polls_again():
    p = CountingProvider()
    now = {"t": 1000.0}
    client = _client([p], lambda: now["t"])
    client.post("/refresh")
    now["t"] += 31.0
    client.post("/refresh")
    assert p.polls == 2


def test_exactly_at_the_floor_polls():
    p = CountingProvider()
    now = {"t": 1000.0}
    client = _client([p], lambda: now["t"])
    client.post("/refresh")
    now["t"] += 30.0
    client.post("/refresh")
    assert p.polls == 2


def test_one_failing_provider_does_not_stop_the_others():
    bad, good = CountingProvider(fail=True), CountingProvider()
    good.id = "good"
    client = _client([bad, good], lambda: 1000.0)
    assert client.post("/refresh").status_code == 202
    assert good.polls == 1


def test_refresh_without_a_registry_is_not_an_error():
    app = create_app(cache=RowCache())
    app.state.clock = lambda: 1000.0
    assert TestClient(app).post("/refresh").status_code == 202
