from __future__ import annotations

import httpx

from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.providers import Provider


class GameSyncProvider(Provider):
    id = "gamesync"
    poll_interval = 60

    async def teardown(self) -> None:
        await self._client.aclose()

    async def setup(self, config: dict) -> None:
        self._url = config["url"]
        self._client = httpx.AsyncClient(base_url=self._url, timeout=10)

    async def _get(self, path: str = "/games") -> dict:
        resp = await self._client.get(path)
        resp.raise_for_status()
        return resp.json()

    async def poll(self) -> list[Row]:
        data = await self._get()
        vm_host = data.get("vm_hostname", "gaming")
        games = data.get("games", [])

        items = []
        for g in games:
            state = g.get("state", "not_installed")
            sunshine_app = g.get("sunshine_app_name")
            full_id = f"gamesync:{g['id']}"
            details_candidate = ActionCandidate(
                type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS,
            )

            if state == "installed" and sunshine_app:
                candidates = [
                    ActionCandidate(
                        type=ActionType.MOONLIGHT,
                        value=f"moonlight stream {vm_host} \"{sunshine_app}\"",
                        requires=Capability.MOONLIGHT,
                    ),
                    details_candidate,
                ]
            else:
                candidates = [details_candidate]

            items.append(Item(
                id=full_id,
                title=g["name"],
                subtitle=g.get("source", "").capitalize(),
                type=ItemType.GAME,
                image_url=g.get("cover_url"),
                poster_url=g.get("cover_url"),
                metadata={
                    "state": state,
                    "gpu_profile": g.get("gpu_profile_recommended"),
                    "source": g.get("source"),
                },
                actions=candidates,
                action=Action(type=candidates[0].type, value=candidates[0].value),
            ))

        if not items:
            return []
        return [Row(
            id="games",
            title="Games",
            card_style=CardStyle.LANDSCAPE_INSET,
            priority=50,
            items=items,
        )]
