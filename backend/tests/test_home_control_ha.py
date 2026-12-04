"""HomeAssistantClient as a HomeControl, against a fake Home Assistant."""

from __future__ import annotations

import json

import httpx
import pytest

from home_player.home_assistant import HomeAssistantClient, HomeAssistantConfig
from home_player.home_control import HomeControlError, UnknownDevice

from .ha_fake import TOKEN, FakeHA, _state

GROUP = "light.vardagsrum_vardagsrum"
CEILING = "light.vardagsrum_taklampa_soffbord"
DOOR = "lock.ytterdorr"
HIDDEN = "switch.android_tv_screen_state"


def _config(**overrides) -> HomeAssistantConfig:
    base = {"url": "http://ha.local:8123", "token": TOKEN, "hidden": [HIDDEN]}
    base.update(overrides)
    return HomeAssistantConfig(**base)


def _client(ha: FakeHA, **overrides) -> HomeAssistantClient:
    return HomeAssistantClient(
        _config(**overrides), client=httpx.AsyncClient(transport=httpx.MockTransport(ha))
    )


def _ha(template=None) -> FakeHA:
    return FakeHA(
        [
            _state("light.vardagsrum_bord", "on", friendly_name="bord", brightness=128),
            _state(CEILING, "unavailable", friendly_name="Taklampa soffbord"),
            _state(
                GROUP, "on", friendly_name="Vardagsrum", brightness=255,
                is_hue_group=True, entity_id=["light.vardagsrum_bord", CEILING],
            ),
            _state("light.Arbetsrum".lower(), "off", friendly_name="Arbetsrum"),
            _state(DOOR, "locked", friendly_name="Ytterdörr"),
            _state(HIDDEN, "on", friendly_name="Screen state"),
            _state("media_player.tv", "playing", friendly_name="TV"),
            _state("sensor.temp", "21", friendly_name="Temp"),
            _state("light.lappen", "on", friendly_name="Lappen"),
            _state("scene.kvall", "scening", friendly_name="Kväll"),
            _state("script.film", "off", friendly_name="Film"),
        ],
        template=template
        if template is not None
        else [
            {
                "id": "vardagsrum",
                "name": "Vardagsrum",
                "entities": [
                    "light.vardagsrum_bord", CEILING, GROUP, HIDDEN, "sensor.temp",
                    "media_player.tv", "light.gone",
                ],
            },
            {"id": "hall", "name": "Hall", "entities": [DOOR]},
        ],
    )


async def test_rooms_follow_the_floor_with_group_first_and_hidden_left_out():
    ha = _ha()
    rooms = await _client(ha, house=["light.lappen"]).floor_rooms()
    assert [r.name for r in rooms] == ["Vardagsrum", "Hall"]
    # Group first, then the rest by name; sensor, hidden and unknown ids gone.
    assert [d.id for d in rooms[0].devices] == [
        GROUP, "light.vardagsrum_bord", CEILING, "media_player.tv",
    ]
    assert rooms[0].devices[0].group is True
    assert rooms[0].devices[1].group is False
    assert rooms[1].devices[0].kind == "lock"
    assert rooms[1].devices[0].on is False  # locked
    assert rooms[0].devices[3].kind == "media"
    template = json.loads(ha.requests[0].content)["template"]
    assert "floor_areas(" in template and "entreplan" in template
    assert [r.url.path for r in ha.requests] == ["/api/template", "/api/states"]


async def test_house_devices_are_left_out_of_rooms():
    ha = _ha()
    rooms = await _client(ha, house=["light.vardagsrum_bord"]).floor_rooms()
    assert "light.vardagsrum_bord" not in [d.id for d in rooms[0].devices]


async def test_unavailable_light_is_unreachable():
    rooms = await _client(_ha()).floor_rooms()
    ceiling = next(d for d in rooms[0].devices if d.id == CEILING)
    assert ceiling.reachable is False
    assert ceiling.state == "unavailable"
    assert rooms[0].devices[0].reachable is True


async def test_brightness_is_a_percentage():
    rooms = await _client(_ha()).floor_rooms()
    by_id = {d.id: d for d in rooms[0].devices}
    assert by_id["light.vardagsrum_bord"].level == 50
    assert by_id[GROUP].level == 100


async def test_house_keeps_config_order_and_drops_unknown():
    client = _client(_ha(), house=["light.lappen", "light.gone", DOOR, "light.vardagsrum_bord"])
    assert [d.id for d in await client.house()] == [
        "light.lappen", DOOR, "light.vardagsrum_bord",
    ]


@pytest.mark.parametrize(
    "ha_icon,glyph",
    [
        ("mdi:movie-open", "film"), ("mdi:movie", "film"), ("mdi:filmstrip", "film"),
        ("mdi:pause-circle", "pause"), ("mdi:pause", "pause"),
        ("mdi:candle", "cozy"), ("mdi:sofa", "cozy"), ("mdi:fireplace", "cozy"),
        ("mdi:white-balance-sunny", "bright"), ("mdi:lightbulb-on", "bright"),
        ("mdi:weather-night", "night"), ("mdi:power-sleep", "night"), ("mdi:bed", "night"),
        ("mdi:unheard-of", "mood"), (None, "mood"),
    ],
)
async def test_mood_icon_maps_to_glyph(ha_icon, glyph):
    attrs = {"friendly_name": "X"}
    if ha_icon:
        attrs["icon"] = ha_icon
    ha = FakeHA([_state("scene.x", "scening", **attrs)])
    client = _client(ha, moods=["scene.x"])
    assert [m.icon for m in await client.moods()] == [glyph]


async def test_moods_named_by_friendly_name_in_config_order():
    client = _client(_ha(), moods=["script.film", "scene.gone", "scene.kvall"])
    moods = await client.moods()
    assert [(m.id, m.name) for m in moods] == [("script.film", "Film"), ("scene.kvall", "Kväll")]


async def test_activate_toggles_by_domain():
    ha = _ha()
    client = _client(ha)
    light = await client.activate("light.lappen")
    assert ha.requests[-1].url.path == "/api/states/light.lappen"  # read after the call
    await client.activate("media_player.tv")
    assert light.id == "light.lappen" and light.on is True
    assert ha.service_calls == [
        ("light/toggle", {"entity_id": "light.lappen"}),
        ("media_player/toggle", {"entity_id": "media_player.tv"}),
    ]


async def test_activate_refuses_a_lock():
    ha = _ha()
    with pytest.raises(ValueError):
        await _client(ha).activate(DOOR)
    assert ha.service_calls == []


async def test_activate_refuses_an_unreachable_device():
    ha = _ha()
    with pytest.raises(HomeControlError):
        await _client(ha).activate(CEILING)
    assert ha.service_calls == []


async def test_unknown_device_is_unknown():
    with pytest.raises(UnknownDevice):
        await _client(_ha()).activate("light.gone")


async def test_set_level_zero_turns_off():
    ha = _ha()
    client = _client(ha)
    await client.set_level("light.lappen", 0)
    await client.set_level("light.lappen", 40)
    assert ha.service_calls == [
        ("light/turn_off", {"entity_id": "light.lappen"}),
        ("light/turn_on", {"entity_id": "light.lappen", "brightness_pct": 40}),
    ]


async def test_lock_locks():
    ha = _ha()
    assert (await _client(ha).lock(DOOR)).kind == "lock"
    assert ha.service_calls == [("lock/lock", {"entity_id": DOOR})]


@pytest.mark.parametrize("state", ["jammed", "unavailable", "unlocked"])
async def test_unlock_only_from_locked(state):
    ha = _ha()
    ha.states[DOOR]["state"] = state
    with pytest.raises(HomeControlError):
        await _client(ha).unlock(DOOR)
    assert ha.service_calls == []


async def test_unlock_from_locked_calls_unlock():
    ha = _ha()
    await _client(ha).unlock(DOOR)
    assert ha.service_calls == [("lock/unlock", {"entity_id": DOOR})]


async def test_run_mood_scene_fades_script_runs():
    ha = _ha()
    client = _client(ha)
    await client.run_mood("scene.kvall", fade_s=2.5)
    await client.run_mood("script.film", fade_s=2.5)
    assert ha.service_calls == [
        ("scene/turn_on", {"entity_id": "scene.kvall", "transition": 2.5}),
        ("script/turn_on", {"entity_id": "script.film"}),
    ]


async def test_snapshot_uses_the_moods_entities():
    ha = _ha()
    ha.states["scene.kvall"]["attributes"]["entity_id"] = ["light.lappen", GROUP]
    await _client(ha).snapshot("before_evening", "scene.kvall")
    assert ha.requests[0].url.path == "/api/states/scene.kvall"
    assert ha.service_calls == [
        # GROUP is saved as its reachable member; CEILING is unavailable.
        ("scene/create", {"scene_id": "before_evening", "snapshot_entities": ["light.lappen", "light.vardagsrum_bord"]})
    ]


async def test_restore_turns_on_the_snapshot_scene():
    ha = _ha()
    await _client(ha).restore("before_evening", fade_s=3)
    assert ha.service_calls == [
        ("scene/turn_on", {"entity_id": "scene.before_evening", "transition": 3})
    ]


async def test_publish_fires_an_event():
    ha = _ha()
    await _client(ha).publish("home_player_evening", {"phase": "dim"})
    assert ha.events == [("home_player_evening", {"phase": "dim"})]


async def test_unreachable_ha_raises_home_control_error():
    ha = _ha()
    ha.online = False
    with pytest.raises(HomeControlError):
        await _client(ha).floor_rooms()


async def test_bad_token_raises_home_control_error():
    with pytest.raises(HomeControlError):
        await _client(_ha(), token="wrong").house()


async def test_ha_error_status_raises_home_control_error():
    ha = _ha()
    del ha.states["light.lappen"]
    with pytest.raises(UnknownDevice):
        await _client(ha).set_level("light.lappen", 10)


@pytest.mark.parametrize("bad", ["light", "Light.Lamp", "light.lamp-1", "light..x", "../x"])
async def test_bad_id_never_reaches_ha(bad):
    ha = _ha()
    client = _client(ha)
    for call in (client.activate(bad), client.lock(bad), client.unlock(bad), client.set_level(bad, 5)):
        with pytest.raises(UnknownDevice):
            await call
    with pytest.raises(UnknownDevice):
        await client.run_mood(bad)
    assert ha.requests == []


async def test_snapshot_saves_each_member_of_a_room_group():
    # A group snapshot restores every member at one level; members are saved
    # one by one so a lamp that was off before the film stays off after.
    ha = _ha()
    ha.states["light.kok_kok"] = _state(
        "light.kok_kok", "on", is_hue_group=True,
        entity_id=["light.kok_tak", "light.kok_bank", "light.kok_borta"],
    )
    ha.states["light.kok_tak"] = _state("light.kok_tak", "off")
    ha.states["light.kok_bank"] = _state("light.kok_bank", "on", brightness=80)
    ha.states["light.kok_borta"] = _state("light.kok_borta", "unknown")
    ha.states["light.ambilight"] = _state("light.ambilight", "on")
    ha.states["scene.film"] = _state(
        "scene.film", "scening",
        entity_id=["light.kok_kok", GROUP, "light.ambilight", "light.vardagsrum_bord"],
    )
    await _client(ha).snapshot("before_film", "scene.film")
    assert ha.service_calls == [
        (
            "scene/create",
            {
                "scene_id": "before_film",
                # CEILING (a GROUP member) is unavailable: skipped.
                "snapshot_entities": [
                    "light.kok_tak", "light.kok_bank", "light.vardagsrum_bord", "light.ambilight",
                ],
            },
        )
    ]
