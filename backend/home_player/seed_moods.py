"""One-time seeder for the Home Assistant moods the TV and evening lighting run.

Creates the scenes and the goodnight script through HA's config API when they
are missing and never touches ones that exist, so the household can edit them
in HA afterwards. Standalone: it does not use HomeControl.
"""

from __future__ import annotations

import argparse
import asyncio
import os
import sys
from collections.abc import Awaitable, Callable

import httpx

LIVING = "light.vardagsrum_vardagsrum"
KITCHEN = "light.kok_kok"
HALL = "light.hall_hall"
GROUPS = [LIVING, KITCHEN, HALL]
WARM = 2700

POLL_INTERVAL = 0.5
POLL_TRIES = 20  # about 10 s


def _on(brightness: int, *, warm: bool = False) -> dict:
    cfg: dict = {"state": "on", "brightness": brightness}
    if warm:
        cfg["color_temp_kelvin"] = WARM
    return cfg


# (config id, short name, HA icon, entities). The living room is brightness only.
SCENES: list[tuple[str, str, str, dict]] = [
    (
        "home_player_film",
        "Film",
        "mdi:movie-open",
        {
            LIVING: _on(38),
            KITCHEN: _on(26, warm=True),
            HALL: {"state": "off"},
            "light.android_tv_ambilight": {"state": "on"},
        },
    ),
    (
        "home_player_paus",
        "Paus",
        "mdi:pause-circle",
        {LIVING: _on(102), KITCHEN: _on(64, warm=True), HALL: {"state": "off"}},
    ),
    (
        "home_player_mys",
        "Mys",
        "mdi:candle",
        {LIVING: _on(102), KITCHEN: _on(77, warm=True), HALL: _on(51, warm=True)},
    ),
    (
        "home_player_allt_ljust",
        "Allt ljust",
        "mdi:white-balance-sunny",
        {LIVING: _on(255), KITCHEN: _on(255, warm=True), HALL: _on(255, warm=True)},
    ),
]

SCRIPT_ID = "home_player_godnatt"
SCRIPT = {
    "alias": "Godnatt",
    "icon": "mdi:weather-night",
    "sequence": [
        {"action": "light.turn_off", "target": {"entity_id": GROUPS}},
        {"action": "lock.lock", "target": {"entity_id": "lock.ytterdorr"}},
    ],
}


async def _exists(client: httpx.AsyncClient, url: str, kind: str, cid: str) -> bool:
    r = await client.get(f"{url}/api/config/{kind}/config/{cid}")
    if r.status_code == 200:
        return True
    if r.status_code == 404:
        return False
    # 401/5xx: do not guess, create nothing for this id.
    raise RuntimeError(f"{kind}.{cid}: lookup answered {r.status_code}")


async def _post(client: httpx.AsyncClient, url: str, kind: str, cid: str, body: dict) -> None:
    r = await client.post(f"{url}/api/config/{kind}/config/{cid}", json=body)
    r.raise_for_status()


async def _wait_for_scene(client, url: str, cid: str, sleep) -> bool:
    for _ in range(POLL_TRIES):
        if (await client.get(f"{url}/api/states/scene.{cid}")).status_code == 200:
            return True
        await sleep(POLL_INTERVAL)
    return False


async def seed(
    client: httpx.AsyncClient,
    url: str,
    token: str,
    *,
    dry_run: bool = False,
    sleep: Callable[[float], Awaitable[None]] = asyncio.sleep,
    errors: list[str] | None = None,
) -> list[str]:
    """Create the missing moods; return the entity ids created (or that would be)."""
    url = url.rstrip("/")
    client.headers["Authorization"] = f"Bearer {token}"
    created: list[str] = []
    errors = errors if errors is not None else []

    for cid, name, icon, entities in SCENES:
        try:
            if await _exists(client, url, "scene", cid):
                continue
            if not dry_run:
                # HA derives the entity id from the name at creation, so create
                # under the long name, then rename; the id survives renames.
                full = {"id": cid, "name": f"Home Player {name}", "icon": icon, "entities": entities}
                await _post(client, url, "scene", cid, full)
                if not await _wait_for_scene(client, url, cid, sleep):
                    raise RuntimeError(f"scene.{cid} never appeared, left under its long name")
                await _post(client, url, "scene", cid, {**full, "name": name})
            created.append(f"scene.{cid}")
        except (RuntimeError, httpx.HTTPError) as exc:
            errors.append(f"{cid}: {exc}")

    try:
        if not await _exists(client, url, "script", SCRIPT_ID):
            if not dry_run:
                await _post(client, url, "script", SCRIPT_ID, SCRIPT)
            created.append(f"script.{SCRIPT_ID}")
    except (RuntimeError, httpx.HTTPError) as exc:
        errors.append(f"{SCRIPT_ID}: {exc}")
    return created


async def _main(dry_run: bool) -> int:
    url, token = os.environ.get("HA_URL"), os.environ.get("HA_TOKEN")
    if not url or not token:
        print("HA_URL and HA_TOKEN must be set", file=sys.stderr)
        return 2
    errors: list[str] = []
    async with httpx.AsyncClient(timeout=15) as client:
        created = await seed(client, url, token, dry_run=dry_run, errors=errors)
    verb = "would create" if dry_run else "created"
    for ent in created:
        print(f"{verb} {ent}")
    if not created:
        print("nothing to create")
    for err in errors:
        print(f"error: {err}", file=sys.stderr)
    return 1 if errors else 0


def cli() -> None:
    parser = argparse.ArgumentParser(description="Seed the Home Player moods in Home Assistant")
    parser.add_argument("--dry-run", action="store_true", help="print what would be created")
    args = parser.parse_args()
    sys.exit(asyncio.run(_main(args.dry_run)))
