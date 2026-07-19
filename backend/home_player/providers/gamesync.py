from __future__ import annotations

import httpx

from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.providers import Provider


def _proxy_url(path: str | None) -> str | None:
    """Game-sync serves art relative to its own host; clients resolve images
    against the backend base, so route through the backend image proxy."""
    if not path:
        return None
    if path.startswith(("http://", "https://")):
        return path
    return f"/proxy/gamesync{path}"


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
                        value=f"{vm_host}\t{sunshine_app}",
                        requires=Capability.MOONLIGHT,
                    ),
                    details_candidate,
                ]
            else:
                candidates = [details_candidate]

            metadata = {
                "state": state,
                "gpu_profile": g.get("gpu_profile_recommended"),
                "source": g.get("source"),
                "has_backdrop": g.get("backdrop_url") is not None,
            }
            if g.get("description"):
                metadata["description"] = g["description"]
            if g.get("genres"):
                metadata["genres"] = g["genres"]
            if g.get("release_year"):
                metadata["year"] = g["release_year"]
            if g.get("rating") is not None:
                metadata["rating"] = g["rating"]

            cover = _proxy_url(g.get("cover_url"))
            items.append(Item(
                id=full_id,
                title=g["name"],
                subtitle=g.get("source", "").capitalize(),
                type=ItemType.GAME,
                image_url=_proxy_url(g.get("backdrop_url")) or cover,
                poster_url=cover,
                logo_url=_proxy_url(g.get("logo_url")),
                metadata=metadata,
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
