"""A fake Home Assistant for tests: an httpx MockTransport handler answering
the handful of REST endpoints the backend uses."""

from __future__ import annotations

import json

import httpx

TOKEN = "long-lived-token"


def _state(entity_id: str, state: str, /, **attributes) -> dict:
    return {"entity_id": entity_id, "state": state, "attributes": attributes}


class FakeHA:
    def __init__(self, states: list[dict], template: object | None = None):
        self.states = {s["entity_id"]: s for s in states}
        # What /api/template renders to. HA sends plain text, so anything that
        # is not a string is dumped as JSON, as `| tojson` would.
        self.template = template
        self.requests: list[httpx.Request] = []
        self.online = True

    def __call__(self, request: httpx.Request) -> httpx.Response:
        self.requests.append(request)
        if not self.online:
            raise httpx.ConnectError("connection refused", request=request)
        if request.headers.get("authorization") != f"Bearer {TOKEN}":
            return httpx.Response(401)
        path = request.url.path
        if path == "/api/template":
            text = self.template if isinstance(self.template, str) else json.dumps(self.template)
            return httpx.Response(200, text=text)
        if path == "/api/states":
            return httpx.Response(200, json=list(self.states.values()))
        if path.startswith("/api/states/"):
            found = self.states.get(path.removeprefix("/api/states/"))
            if found is None:
                return httpx.Response(404, json={"message": "Entity not found."})
            return httpx.Response(200, json=found)
        if path.startswith("/api/services/"):
            return httpx.Response(200, json=[])
        if path.startswith("/api/events/"):
            return httpx.Response(200, json={"message": "Event fired."})
        return httpx.Response(404)

    @property
    def service_calls(self) -> list[tuple[str, dict]]:
        return [
            (r.url.path.removeprefix("/api/services/"), json.loads(r.content))
            for r in self.requests
            if r.url.path.startswith("/api/services/")
        ]

    @property
    def events(self) -> list[tuple[str, dict]]:
        return [
            (r.url.path.removeprefix("/api/events/"), json.loads(r.content))
            for r in self.requests
            if r.url.path.startswith("/api/events/")
        ]
