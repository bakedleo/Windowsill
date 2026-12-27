"""Windowsill in a real Home Assistant, seen from outside.

The tests share one Home Assistant (starting one takes a while) and one paired PC, `pc`. A test
that changes the setup puts it back.
"""

import asyncio
import base64
import importlib.util
import json
import os
from pathlib import Path
import socket
import struct

import aiohttp
from aiohttp import web
import pytest
import pytest_asyncio

from home import REPO, URL, Home, Pc

pytestmark = pytest.mark.asyncio(loop_scope="session")


class Setup:
    home: Home
    entry: str
    pc: Pc
    pc_sub: str
    ids: dict[str, str]
    area: str


async def pair(s: Setup, name: str) -> Pc:
    pc = Pc(s.home, name)
    flow = await s.home.open_dialog(s.entry, "pc")
    status, answer = await pc.pair(flow["description_placeholders"]["code"])
    assert status == 200, answer
    await finish(s, flow)
    return pc


async def finish(s: Setup, flow: dict) -> dict:
    """What the dialog shows once the code has ended."""
    for _ in range(20):
        result = await s.home.step(flow)
        if result["type"] == "abort":
            return result
        await asyncio.sleep(0.1)
    raise AssertionError(result)


async def share(s: Setup, name: str, pcs: list[str], area: str | None = None, **values) -> dict:
    flow = await s.home.open_dialog(s.entry, "room")
    flow = await s.home.step(flow, {"area": area} if area else {})
    done = await s.home.step(flow, {"name": name, "pcs": pcs, "position": 1, **values})
    assert done["type"] == "create_entry", done
    return (await s.home.subentries(s.entry))[name]


@pytest_asyncio.fixture(scope="session", loop_scope="session")
async def s(tmp_path_factory):
    s = Setup()
    s.home = Home(Path(tmp_path_factory.mktemp("home")))
    await s.home.start()
    try:
        area = await s.home.ws(type="config/area_registry/create", name="Office", icon="mdi:desk")
        s.area = area["area_id"]
        s.ids = {}
        for entity in ("light.desk_light", "light.plain_light", "switch.heater", "switch.broken"):
            changed = await s.home.ws(type="config/entity_registry/update", entity_id=entity, area_id=s.area)
            s.ids[entity] = changed["entity_entry"]["id"]
        s.entry = await s.home.add_windowsill()
        # no PC yet
        flow = await s.home.open_dialog(s.entry, "room")
        assert (flow["type"], flow["reason"]) == ("abort", "no_pcs")
        s.pc = await pair(s, "TEST-PC")
        s.pc_sub = (await s.home.subentries(s.entry))["TEST-PC"]["subentry_id"]
        await share(
            s,
            "Office",
            [s.pc_sub],
            s.area,
            icon="mdi:desk",
            devices=[s.ids["light.desk_light"], s.ids["switch.heater"], s.ids["switch.broken"]],
            more_devices=["input_boolean.guest_mode"],
        )
        yield s
    finally:
        print("stopped in", await s.home.stop())
        print(s.home.log.read_text()[-6000:])


@pytest_asyncio.fixture(loop_scope="session")
async def pc(s):
    assert (await s.pc.connect())["type"] == "auth_ok"
    yield s.pc
    await s.pc.close()


async def test_room_proposal(s):
    """Lights are ticked beforehand, the other devices of the area are only listed."""
    flow = await s.home.open_dialog(s.entry, "room")
    form = await s.home.step(flow, {"area": s.area})
    fields = {f["name"]: f for f in form["data_schema"]}
    suggested = lambda n: fields[n].get("description", {}).get("suggested_value")  # noqa: E731
    assert suggested("name") == "Office"
    assert suggested("icon") == "mdi:desk"
    listed = [o["value"] for o in fields["devices"]["selector"]["select"]["options"]]
    assert set(listed) == set(s.ids.values())
    assert suggested("devices") == [s.ids["light.desk_light"], s.ids["light.plain_light"]]
    assert suggested("pcs") == [s.pc_sub]
    assert suggested("position") == 2
    again = await s.home.step(form, {"name": "Empty", "pcs": [], "position": 2})
    assert again["errors"] == {"base": "no_devices"}
    await s.home.close_dialog(flow)


async def test_rooms_arrive(s, pc):
    assert [r["name"] for r in pc.rooms] == ["Office"]
    assert pc.rooms[0]["icon"] == "mdi:desk"
    assert pc.rooms[0]["devices"][0] == s.ids["light.desk_light"]
    assert {d["name"] for d in pc.devices.values()} == {"Desk Light", "Heater", "Broken", "Guest mode"}
    desk = pc.devices[s.ids["light.desk_light"]]
    assert desk["can_dim"] and desk["can_color"] and desk["on"] is False
    # nothing beyond what a panel shows
    heater = pc.devices[s.ids["switch.heater"]]
    assert set(heater) == {"kind", "name", "icon", "available", "on"}
    assert heater["icon"] == "mdi:radiator"


async def test_control(s, pc):
    desk = pc.device("Desk Light")
    assert (await pc.command(id=desk, action="turn_on", data={"brightness": 40}))["ok"]
    state = await s.home.wait_state("light.desk_light", "on")
    assert state["attributes"]["brightness"] == 102
    await pc.read_until(lambda: pc.devices[desk].get("brightness") == 40 and pc.devices[desk]["on"])
    assert (await pc.command(id=desk, action="turn_on", data={"color": "#0000ff"}))["ok"]
    await pc.read_until(lambda: pc.devices[desk].get("color") == "#0000ff")
    assert "kelvin" not in pc.devices[desk]
    assert (await pc.command(id=desk, action="turn_on", data={"kelvin": 4000}))["ok"]
    await pc.read_until(lambda: pc.devices[desk].get("kelvin") == 4000)
    heater = pc.device("Heater")
    assert (await pc.command(id=heater, action="turn_on"))["ok"]
    await s.home.wait_state("switch.heater", "on")
    guest = pc.device("Guest mode")
    assert (await pc.command(id=guest, action="turn_on"))["ok"]
    await s.home.wait_state("input_boolean.guest_mode", "on")
    # all off
    await s.home.call("input_boolean.turn_on", "input_boolean.plain_power")
    assert (await pc.command(action="all_off", room=pc.rooms[0]["id"]))["ok"]
    for entity in ("light.desk_light", "switch.heater", "input_boolean.guest_mode"):
        await s.home.wait_state(entity, "off")
    assert (await s.home.state("light.plain_light"))["state"] == "on", "it is not shared"


HOUSE = [
    "sensor.room_temperature",
    "binary_sensor.office_window",
    "scene.lake_placid",
    "script.good_night",
    "lock.front_door",
    "cover.curtain",
    "media_player.radio",
    "media_player.hi_fi",
    "climate.thermostat",
    "fan.ceiling_fan",
    "input_select.mood",
    "input_number.dimness",
]


@pytest_asyncio.fixture(loop_scope="session")
async def house(s, pc):
    """A second room with one of everything else."""
    room = await share(s, "House", [s.pc_sub], more_devices=HOUSE)
    await pc.read_until(lambda: len(pc.rooms) == 2)
    yield pc
    await s.home.remove_subentry(s.entry, room["subentry_id"])


async def test_every_kind_is_described(s, house):
    room = next(r for r in house.rooms if r["name"] == "House")
    # in the order of the panel, whatever order they were chosen in
    assert [house.devices[ref]["kind"] for ref in room["devices"]] == [
        *("fan", "climate", "media_player", "media_player", "cover", "lock", "input_select", "input_number"),
        *("scene", "script", "sensor", "binary_sensor"),
    ]
    told = {d["name"]: {k: v for k, v in d.items() if k != "name"} for d in house.devices.values()}
    assert all(told[name].pop("available") for name in told if name != "Broken")
    assert told["Ceiling Fan"] == {
        "kind": "fan",
        "icon": "mdi:fan-off",
        "on": False,
        "can": ["level"],
        "level": 33,
        "steps": 3,
    }
    # how long it has been open, for those that are
    ages = {name: d.pop("age") for name, d in told.items() if "age" in d}
    assert {"Curtain", "Office Window"} <= set(ages) and "Front Door" not in ages
    assert all(0 <= age < 3600 for age in ages.values())
    assert told["Curtain"] == {
        "kind": "cover",
        "icon": "mdi:curtains",
        "class": "curtain",
        "state": "open",
        "text": "Open",
        "can": ["open", "close", "level"],
        "level": 100,
    }
    assert told["Front Door"] == {"kind": "lock", "icon": "mdi:lock", "state": "locked", "text": "Locked"}
    assert told["Room Temperature"] == {
        "kind": "sensor",
        "icon": "mdi:thermometer",
        "class": "temperature",
        "text": "20.5",
        "unit": "°C",
    }
    assert told["Office Window"] == {
        "kind": "binary_sensor",
        "icon": "mdi:window-open-variant",
        "class": "window",
        "state": "on",
        "text": "Open",
    }
    assert told["Lake Placid"] == {"kind": "scene", "icon": "mdi:pine-tree"}
    assert set(told["Good night"]) == {"kind", "icon"}
    heat = told["Thermostat"]
    assert (heat["state"], heat["text"], heat["mode"]) == ("off", "Off", "off")
    assert (heat["min"], heat["max"], heat["step"], heat["unit"]) == (10, 30, 0.5, "°C")
    assert {"id": "heat", "name": "Heat"} in heat["modes"]
    assert told["Dimness"]["target"] == 20 and told["Dimness"]["unit"] == "lx"
    assert [m["name"] for m in told["Mood"]["modes"]] == ["Calm", "Busy", "Party"]
    radio = told["Radio"]
    assert (radio["on"], radio["state"], radio["level"]) == (False, "paused", 35)
    assert {"play", "pause", "level"} <= set(radio["can"])


async def test_every_kind_is_controlled(s, house):
    async def do(name: str, action: str, **data) -> None:
        answer = await house.command(id=house.device(name), action=action, data=data)
        assert answer["ok"], (name, action, answer)

    await do("Ceiling Fan", "set_level", level=67)
    fan = await s.home.wait_state("fan.ceiling_fan", "on")
    assert fan["attributes"]["percentage"] == 67
    await do("Curtain", "set_level", level=40)
    await s.home.wait_state("input_number.curtain_position", "40.0")
    await do("Curtain", "close")
    await s.home.wait_state("cover.curtain", "closed")
    await do("Curtain", "open")
    await s.home.wait_state("cover.curtain", "open")
    await do("Front Door", "unlock")
    await s.home.wait_state("lock.front_door", "unlocked")
    await do("Front Door", "lock")
    await s.home.wait_state("lock.front_door", "locked")
    await do("Thermostat", "set_mode", mode="heat")
    await do("Thermostat", "set_target", target=23.5)
    heat = await s.home.wait_state("climate.thermostat", "heat")
    assert heat["attributes"]["temperature"] == 23.5
    await house.read_until(lambda: house.devices[house.device("Thermostat")]["text"] == "Heating")
    await do("Thermostat", "set_mode", mode="off")
    await do("Radio", "play")
    await s.home.wait_state("media_player.radio", "playing")
    await do("Radio", "set_level", level=20)
    await s.home.wait_state("input_number.radio_volume", "0.2")
    await do("Radio", "set_mode", mode="Party")
    await s.home.wait_state("input_select.mood", "Party")
    await do("Mood", "set_mode", mode="Calm")
    await s.home.wait_state("input_select.mood", "Calm")
    await do("Dimness", "set_target", target=35)
    await s.home.wait_state("input_number.dimness", "35.0")
    await do("Lake Placid", "run")
    await s.home.wait_state("input_boolean.scene_ran", "on")
    await do("Good night", "run")
    await s.home.wait_state("input_boolean.script_ran", "on")
    # the fan goes off, the radio (which has no "off") pauses, and nothing else is touched
    room = next(r for r in house.rooms if r["name"] == "House")
    assert (await house.command(action="all_off", room=room["id"]))["ok"]
    await s.home.wait_state("fan.ceiling_fan", "off")
    await s.home.wait_state("media_player.radio", "paused")
    assert (await s.home.state("lock.front_door"))["state"] == "locked"
    assert (await s.home.state("cover.curtain"))["state"] == "open"


async def test_covers_that_tilt(s, pc):
    room = await share(s, "Blinds", [s.pc_sub], more_devices=["cover.slats", "cover.shutter"])
    await pc.read_until(lambda: len(pc.rooms) == 2)
    slats, shutter = pc.device("Slats"), pc.device("Shutter")

    async def do(ref: str, action: str, helper: str, to: int, **data) -> dict:
        assert (await pc.command(id=ref, action=action, data=data))["ok"]
        await s.home.wait_state(f"input_number.{helper}", f"{to}.0")
        await pc.read_until(lambda: pc.devices[ref]["tilt"]["now"] == to)
        return pc.devices[ref]

    try:
        now = pc.devices[slats]
        # closed both ways, open in the middle
        assert now["tilt"] == {"open": 50, "closed": [0, 100], "set": True, "now": 0, "only": True}
        assert (now["state"], now["text"], now["level"]) == ("closed", "Closed", 0)
        assert now["can"] == ["open", "close", "stop", "level"]
        now = await do(slats, "open", "slats", 50)
        assert (now["state"], now["text"], now["level"]) == ("open", "Open", 50)
        await do(slats, "set_level", "slats", 70, level=70)
        assert (await do(slats, "close", "slats", 100))["state"] == "closed"
        await do(slats, "set_tilt", "slats", 30, level=30)
        assert (await do(slats, "close", "slats", 0))["state"] == "closed"
        # one that goes up and down as well keeps that apart
        now = pc.devices[shutter]
        assert now["tilt"] == {"open": 100, "closed": [0], "set": True, "now": 0}
        assert (now["state"], now["level"]) == ("open", 100)
        now = await do(shutter, "set_tilt", "shutter_slats", 40, level=40)
        assert (now["state"], now["level"]) == ("open", 100)
        for data in ({}, {"level": 101}, {"level": 5, "more": 1}):
            assert not (await pc.command(id=shutter, action="set_tilt", data=data))["ok"]
    finally:
        await s.home.remove_subentry(s.entry, room["subentry_id"])
        await pc.read_until(lambda: len(pc.rooms) == 1)


async def test_thermostat_that_heats_and_cools(s, pc):
    room = await share(s, "Hallway", [s.pc_sub], more_devices=["climate.hallway"])
    await pc.read_until(lambda: len(pc.rooms) == 2)
    ref = pc.device("Hallway")

    async def turn(mode: str) -> dict:
        assert (await pc.command(id=ref, action="set_mode", data={"mode": mode}))["ok"]
        await pc.read_until(lambda: pc.devices[ref]["mode"] == mode)
        return pc.devices[ref]

    try:
        now = pc.devices[ref]
        assert [m["name"] for m in now["modes"]] == ["Heat/Cool", "Heat", "Cool", "Off"]
        assert ([m["id"] for m in now["fans"]], now["fan"]) == (["auto", "on"], "auto")
        assert ([m["id"] for m in now["presets"]], now["preset"]) == (["none", "away"], "none")
        assert (await pc.command(id=ref, action="set_fan", data={"mode": "on"}))["ok"]
        assert (await pc.command(id=ref, action="set_preset", data={"mode": "away"}))["ok"]
        assert not (await pc.command(id=ref, action="set_fan", data={"mode": "storm"}))["ok"]
        await pc.read_until(lambda: (pc.devices[ref]["fan"], pc.devices[ref]["preset"]) == ("on", "away"))
        assert (now["mode"], now["action"], now["target"]) == ("heat", "heating", 21) and not {
            "low",
            "high",
        } & set(now)
        # one temperature or two, as the mode has it
        now = await turn("heat_cool")
        assert (now["low"], now["high"]) == (20, 24) and "target" not in now
        assert (await pc.command(id=ref, action="set_target", data={"low": 19.5, "high": 25}))["ok"]
        await pc.read_until(lambda: pc.devices[ref]["low"] == 19.5)
        assert pc.devices[ref]["high"] == 25
        assert not (await pc.command(id=ref, action="set_target", data={"low": 26, "high": 25}))["ok"]
        now = await turn("cool")
        assert now["target"] == 24 and not {"low", "high"} & set(now)
        assert (await pc.command(id=ref, action="set_target", data={"target": 23}))["ok"]
        await pc.read_until(lambda: pc.devices[ref]["target"] == 23)
        assert not {"target", "low", "high"} & set(await turn("off"))
        assert (await turn("heat"))["target"] == 21
    finally:
        await s.home.remove_subentry(s.entry, room["subentry_id"])


async def test_bad_requests_on_every_kind(house):
    for name, action, data in [
        ("Ceiling Fan", "set_level", {}),
        ("Ceiling Fan", "set_level", {"level": 101}),
        ("Ceiling Fan", "set_level", {"level": 5.5}),
        ("Ceiling Fan", "set_mode", {"mode": "auto"}),
        ("Ceiling Fan", "oscillate", {}),
        ("Curtain", "set_level", {"level": 50, "entity_id": "all"}),
        ("Front Door", "unlock", {"code": "1234"}),
        ("Front Door", "open", {}),
        ("Thermostat", "set_target", {"target": "21"}),
        ("Thermostat", "set_target", {"target": True}),
        ("Thermostat", "set_target", {"target": 1e300}),
        ("Thermostat", "set_target", {"low": 25, "high": 20}),
        ("Thermostat", "set_target", {"low": 20}),
        ("Thermostat", "set_mode", {"mode": "party"}),
        ("Thermostat", "set_mode", {"mode": ["heat"]}),
        ("Radio", "play_media", {"media_content_id": "x"}),
        ("Radio", "mute", {"on": 1}),
        ("Mood", "set_mode", {"mode": "{{ 1 }}"}),
        ("Lake Placid", "run", {"transition": 5}),
        ("Lake Placid", "turn_off", {}),
        ("Good night", "run", {"variables": {}}),
        ("Room Temperature", "run", {}),
        ("Office Window", "turn_on", {}),
    ]:
        answer = await house.command(id=house.device(name), action=action, data=data)
        assert (answer["ok"], answer["error"]) == (False, "refused"), (name, action, data)


async def test_the_cover_of_what_plays(s, house):
    ref = house.device("Hi-Fi")
    assert (await house.command(id=ref, action="turn_on"))["ok"]
    await house.read_until(lambda: house.devices[ref]["on"])
    player = house.devices[ref]
    assert (player["title"], player["on"], player["muted"]) == ("The Piers - Harbor Lights", True, False)
    # not its address, which holds a key
    assert "token" not in json.dumps(player) and len(player["picture"]) == 16
    await house.ws.send_json({"type": "picture", "id": ref})
    sent = await house.read("picture")
    assert (sent["id"], sent["picture"]) == (ref, player["picture"])
    assert base64.b64decode(sent["data"]).startswith(b"\x89PNG")
    assert (await house.command(id=ref, action="mute", data={"on": True}))["ok"]
    await house.read_until(lambda: house.devices[ref]["muted"])
    room = next(r for r in house.rooms if r["name"] == "House")
    assert (await house.command(action="all_off", room=room["id"]))["ok"]
    await s.home.wait_state("media_player.hi_fi", "off")
    await house.read_until(lambda: not house.devices[ref]["on"])
    assert "title" not in house.devices[ref] and "picture" not in house.devices[ref]
    assert (await house.command(id=ref, action="turn_on"))["ok"]


async def test_speakers_play_together(s, pc):
    room = await share(
        s,
        "Music",
        [s.pc_sub],
        more_devices=["media_player.patio", "media_player.porch", "media_player.hi_fi"],
    )
    await pc.read_until(lambda: any(r["name"] == "Music" for r in pc.rooms))
    patio, porch, hi_fi = (pc.device(name) for name in ("Patio", "Porch", "Hi-Fi"))
    assert (pc.devices[patio]["mates"], pc.devices[patio]["group"]) == ([porch], [])
    assert "mates" not in pc.devices[hi_fi]
    assert (await pc.command(id=patio, action="play"))["ok"]
    await pc.read_until(lambda: "song" in pc.devices[patio])
    now = pc.devices[patio]
    assert (now["song"], now["by"], now["title"]) == (
        "Slow Orchard",
        "June Avenue",
        "June Avenue - Slow Orchard",
    )
    assert (now["length"], now["position"], 0 <= now["position_age"] < 5) == (187, 60, True)
    assert "position_at" not in now
    assert (await pc.command(id=patio, action="group", data={"with": porch, "on": True}))["ok"]
    await pc.read_until(
        lambda: pc.devices[patio]["group"] == [porch] and pc.devices[porch]["group"] == [patio]
    )
    for data in (
        {},
        {"with": porch},
        {"with": porch, "on": 1},
        {"with": hi_fi, "on": True},
        {"with": patio, "on": True},
        {"with": "media_player.porch", "on": True},
        {"with": s.ids["light.plain_light"], "on": True},
        {"with": porch, "on": True, "entity_id": "x"},
        [],
    ):
        assert (await pc.command(id=patio, action="group", data=data))["error"] == "refused", data
    assert (await pc.command(id=hi_fi, action="group", data={"with": porch, "on": True}))[
        "error"
    ] == "refused"
    # the one that leads can be sent away as well
    assert (await pc.command(id=porch, action="group", data={"with": patio, "on": False}))["ok"]
    await pc.read_until(lambda: not pc.devices[patio]["group"] and not pc.devices[porch]["group"])
    # a leader that is not shared is left alone
    await s.home.call("media_player.join", "media_player.porch", group_members=["media_player.patio"])
    await pc.read_until(lambda: pc.devices[patio]["group"] == [porch])
    await s.home.remove_subentry(s.entry, room["subentry_id"])


async def test_no_picture_of_anything_else(s, house):
    house.seen.clear()
    for ref in (house.device("Curtain"), house.device("Radio"), "media_player.radio", None, ["x"]):
        await house.ws.send_json({"type": "picture", "id": ref})
    assert (await house.command(id=house.device("Heater"), action="turn_off"))["ok"]
    assert not [m for m in house.seen if m["type"] == "picture"]


async def test_what_a_camera_sees(s, pc):
    room = await share(
        s, "Yard", [s.pc_sub], more_devices=["camera.driveway", "camera.attic", "event.doorbell"]
    )
    await pc.read_until(lambda: any(r["name"] == "Yard" for r in pc.rooms))
    driveway, attic, bell = (pc.device(name) for name in ("Driveway", "Attic", "Doorbell"))
    assert (pc.devices[driveway]["kind"], pc.devices[driveway]["available"]) == ("camera", True)
    # (its other values hold keys)
    assert "token" not in json.dumps(pc.devices[driveway])
    for ref in (driveway, attic):
        await pc.ws.send_json({"type": "picture", "id": ref})
        sent = await pc.read("picture")
        assert (sent["id"], sent["picture"]) == (ref, "camera")
        assert base64.b64decode(sent["data"]).startswith(b"\xff\xd8")

    async def watch(seq: int, ref: str, seconds: float = 6, **more) -> list[int]:
        pc.video.clear()
        await pc.ws.send_json({"type": "watch", "seq": seq, "id": ref, **more})
        await pc.watch(seconds)
        assert {v[0] for v in pc.video} <= {seq}
        return [v[1] for v in pc.video]

    kinds = await watch(1, driveway)
    # (with sound, Home Assistant begins each segment anew: the bitrate in its start is another one)
    assert kinds[0] == 1 and kinds.count(2) >= 2
    assert pc.video[0][2][4:8] == b"ftyp" and b"avc1" in pc.video[0][2]
    # (Home Assistant sends the sound along)
    assert b"mp4a" in pc.video[0][2]
    assert b"moof" in pc.video[1][2][:200]
    if keep := os.environ.get("KEEP_VIDEO"):
        Path(keep).write_bytes(b"".join(struct.pack("<BI", k, len(d)) + d for _, k, d in pc.video))
    # everything else goes on meanwhile
    assert (await pc.command(id=pc.device("Desk Light"), action="turn_off"))["ok"]
    await pc.ws.send_json({"type": "watch", "seq": 1, "stop": True})
    await pc.watch(1.5)
    pc.video.clear()
    await pc.watch(2)
    assert not pc.video
    # one without video, and an app that cannot decode it
    for seq, ref, more in ((2, attic, {}), (3, driveway, {"video": False})):
        kinds = await watch(seq, ref, 3.5, **more)
        assert set(kinds) == {3} and 2 <= len(kinds) <= 5
        assert pc.video[0][2].startswith(b"\xff\xd8")
        await pc.ws.send_json({"type": "watch", "seq": seq, "stop": True})
    # Home Assistant opens its window
    await pc.ws.send_json({"type": "pc", "facts": {}, "can": ["show_camera"]})
    await asyncio.sleep(0.3)
    target = {"entity_id": "binary_sensor.test_pc_connected", "camera": "camera.driveway"}
    shown = asyncio.create_task(s.home.call("windowsill.show_camera", **target))
    asked = await pc.read("pc_command")
    assert (asked["action"], asked["data"]) == ("show_camera", {"id": driveway})
    await pc.ws.send_json({"type": "pc_result", "seq": asked["seq"], "ok": True})
    await shown
    await pc.ws.send_json({"type": "pc", "facts": {}, "can": []})
    # nothing but cameras that are shared
    for ref in (pc.device("Desk Light"), "camera.driveway", None, ["x"]):
        await pc.ws.send_json({"type": "watch", "seq": 9, "id": ref})
        assert (await pc.read("watch_over"))["seq"] == 9
    # the doorbell
    assert "age" not in pc.devices[bell]
    await s.home.post("/api/events/test_ring")
    await pc.read_until(lambda: "age" in pc.devices[bell])
    assert pc.devices[bell]["age"] < 5 and pc.devices[bell]["text"] == "ring"
    # one that is no longer shared
    await pc.ws.send_json({"type": "watch", "seq": 4, "id": driveway})
    await pc.watch(1)
    await s.home.remove_subentry(s.entry, room["subentry_id"])
    assert (await pc.read("watch_over"))["seq"] == 4


async def test_the_last_day_of_a_sensor(s, pc):
    for warmth in (13.5, 11, 14):
        await s.home.call("input_number.set_value", "input_number.cellar_warmth", value=warmth)
        await s.home.wait_state("sensor.cellar", str(float(warmth)))
    room = await share(s, "Cellar", [s.pc_sub], more_devices=["sensor.cellar", "lock.front_door"])
    await pc.read_until(lambda: len(pc.rooms) == 2)
    cellar = pc.device("Cellar")
    for _ in range(20):
        await pc.ws.send_json({"type": "history", "id": cellar})
        points = (await pc.read("history"))["points"]
        # (it is written down with a little delay)
        if points and points[-1][1] == 14:
            break
        await asyncio.sleep(0.3)
    assert [p[1] for p in points if p[1] is not None][-2:] == [11, 14]
    assert all(0 <= p[0] <= 86400 for p in points)
    assert [p[0] for p in points] == sorted((p[0] for p in points), reverse=True)
    # nothing about what is no sensor, or not shared with this PC
    pc.seen.clear()
    for ref in (pc.device("Front Door"), "sensor.cellar", "sensor.room_humidity", None, ["x"]):
        await pc.ws.send_json({"type": "history", "id": ref})
    await s.home.remove_subentry(s.entry, room["subentry_id"])
    await pc.read_until(lambda: len(pc.rooms) == 1)
    await pc.ws.send_json({"type": "history", "id": cellar})
    assert (await pc.command(id=pc.device("Heater"), action="turn_off"))["ok"]
    assert not [m for m in pc.seen if m["type"] == "history"]


async def test_weather_and_its_forecast(s, pc):
    room = await share(s, "Garden", [s.pc_sub], more_devices=["weather.outside"])
    await pc.read_until(lambda: len(pc.rooms) == 2)
    outside = pc.device("Outside")
    told = pc.devices[outside]
    want = {"kind": "weather", "available": True, "state": "partlycloudy", "text": "Partly cloudy"}
    want |= {"current": 4.5, "unit": "°C", "humidity": 53, "wind": 20, "wind_unit": "km/h"}
    assert want.items() <= told.items(), told
    assert told["icon"] == "mdi:weather-partly-cloudy"
    # it is only to look at
    assert not (await pc.command(id=outside, action="turn_on"))["ok"]
    await pc.ws.send_json({"type": "forecast", "id": outside})
    got = await pc.read("forecast")
    # what is over is left out
    assert [h["temp"] for h in got["hours"]] == list(range(24))
    assert (got["hours"][0]["sky"], got["hours"][0]["rain"]) == ("sunny", 10)
    assert len(got["days"]) == 7
    tonight, tomorrow = got["days"][:2]
    assert (tonight["sky"], tonight["high"], tonight["low"], tonight["rain"]) == ("cloudy", None, -3, None)
    assert (tomorrow["sky"], tomorrow["high"], tomorrow["low"], tomorrow["rain"]) == ("rainy", 10, 2, 60)
    # nothing about what is no weather, or not shared with this PC
    pc.seen.clear()
    for ref in (pc.device("Heater"), "weather.outside", None, ["x"]):
        await pc.ws.send_json({"type": "forecast", "id": ref})
    await s.home.remove_subentry(s.entry, room["subentry_id"])
    await pc.read_until(lambda: len(pc.rooms) == 1)
    await pc.ws.send_json({"type": "forecast", "id": outside})
    assert (await pc.command(id=pc.device("Heater"), action="turn_off"))["ok"]
    assert not [m for m in pc.seen if m["type"] == "forecast"]


async def test_a_long_day_gets_short():
    spec = importlib.util.spec_from_file_location("history", REPO / "custom_components/windowsill/history.py")
    history = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(history)
    day = [(86400 - i, float(i % 600)) for i in range(86400)]
    day[40000] = (46400, 5000.0)
    day[50000] = (36400, None)
    short = history.thin(day)
    assert len(short) < 3 * history.PARTS + 4
    assert short == sorted(short, key=lambda p: -p[0])
    assert (46400, 5000.0) in short and short[-1] == day[-1]
    assert history.thin([]) == []
    assert history.thin([(86400, None), (5, 1.0)]) == [(86400, None), (5, 1.0)]


async def test_changes_from_elsewhere_arrive(s, pc):
    heater = pc.device("Heater")
    await s.home.call("switch.turn_on", "switch.heater")
    await pc.read_until(lambda: pc.devices[heater]["on"])
    await s.home.call("switch.turn_off", "switch.heater")
    await pc.read_until(lambda: not pc.devices[heater]["on"])


async def test_which_automation_did_it(s, pc):
    heater, lamp = pc.device("Heater"), s.ids["light.desk_light"]
    causes = pc.causes
    causes.clear()
    await s.home.call("switch.turn_off", "switch.heater")
    await s.home.call("light.turn_off", "light.desk_light")
    await pc.read_until(lambda: not pc.devices[heater]["on"] and not pc.devices[lamp]["on"])
    assert causes == []
    try:
        await s.home.call("input_boolean.turn_on", "input_boolean.somebody_home")
        await pc.read_until(lambda: {c["id"] for c in causes} == {heater, lamp})
        # it comes behind the change
        assert pc.devices[heater]["on"] and pc.devices[lamp]["on"]
        assert len({c["run"] for c in causes}) == 1
        # the script in it is not named
        assert {(c["by"], c["name"], c["source"], c["page"]) for c in causes} == {
            ("automation.warm_up", "Warm up", "Somebody home changes", "/config/automation/edit/17%2Fa")
        }
        causes.clear()
        await s.home.ws(type="fire_event", event_type="cool_down")
        await pc.read_until(lambda: causes)
        assert (causes[0]["name"], causes[0]["source"]) == ("No id", "Event 'cool_down'")
        assert causes[0]["page"] == "/config/automation/dashboard"
        causes.clear()
        # what the PC does itself has none, a script it runs has
        assert (await pc.command(id=heater, action="turn_on"))["ok"]
        await pc.read_until(lambda: pc.devices[heater]["on"])
        assert causes == []
        await s.home.call("switch.turn_off", "switch.heater")
        await s.home.call("script.turn_on", "script.cozy_evening")
        await pc.read_until(lambda: causes)
        assert (causes[0]["by"], causes[0]["page"]) == (
            "script.cozy_evening",
            "/config/script/edit/cozy_evening",
        )
    finally:
        causes.clear()
        await s.home.call("input_boolean.turn_off", "input_boolean.somebody_home")
        await s.home.call("switch.turn_off", "switch.heater")
        await s.home.call("light.turn_off", ["light.desk_light", "light.plain_light"])


async def test_failed_action_is_reported(pc):
    answer = await pc.command(id=pc.device("Broken"), action="turn_on")
    assert (answer["ok"], answer["error"]) == (False, "failed")


async def test_unshared_devices_stay_out_of_reach(s, pc):
    pc.seen.clear()
    for ref in (
        "input_boolean.secret",
        s.ids["light.plain_light"],
        "light.desk_light",
        "light.plain_light",
        "all",
        "",
        None,
        ["x"],
        {"a": 1},
    ):
        answer = await pc.command(id=ref, action="turn_on")
        assert (answer["ok"], answer["error"]) == (False, "refused"), ref
    assert (await pc.command(action="all_off", room="nope"))["error"] == "refused"
    # neither its state nor its name comes by
    await s.home.call("input_boolean.turn_on", "input_boolean.secret")
    await s.home.call("input_boolean.turn_off", "input_boolean.secret")
    await s.home.call("switch.turn_on", "switch.heater")
    await pc.read_until(lambda: pc.devices[pc.device("Heater")]["on"])
    assert "ecret" not in json.dumps(pc.seen)
    await s.home.call("switch.turn_off", "switch.heater")


async def test_bad_requests_on_shared_devices(s, pc):
    desk, heater = pc.device("Desk Light"), pc.device("Heater")
    for ref, action, data in [
        (desk, "reload", {}),
        (desk, "toggle", {}),
        (desk, ["turn_on"], {}),
        (desk, "turn_on", {"entity_id": "input_boolean.secret"}),
        (desk, "turn_on", {"brightness": 0}),
        (desk, "turn_on", {"brightness": 101}),
        (desk, "turn_on", {"brightness": True}),
        (desk, "turn_on", {"brightness": "{{ 1 }}"}),
        (desk, "turn_on", {"color": "red"}),
        (desk, "turn_on", {"color": "#0000ff", "kelvin": 3000}),
        (desk, "turn_on", []),
        (desk, "turn_off", {"area_id": s.area}),
        (heater, "turn_on", {"brightness": 5}),
    ]:
        answer = await pc.command(id=ref, action=action, data=data)
        assert (answer["ok"], answer["error"]) == (False, "refused"), (action, data)
    assert (await s.home.state("light.desk_light"))["state"] == "off"
    assert (await s.home.state("input_boolean.secret"))["state"] == "off"


async def test_garbage_ends_the_connection(s, pc):
    # unknown messages are skipped, a new app may send them
    await pc.ws.send_json({"type": "from_the_future"})
    await pc.ws.send_json({"type": "command", "seq": "one"})
    assert (await pc.command(id=pc.device("Heater"), action="turn_off"))["ok"]
    await pc.ws.send_str("{not json")
    assert (await pc.ws.receive(timeout=5)).type in (aiohttp.WSMsgType.CLOSE, aiohttp.WSMsgType.CLOSED)
    async with s.home.http.ws_connect(URL + "/api/windowsill/ws") as ws:
        await ws.send_json([1])
        assert (await ws.receive(timeout=5)).type in (aiohttp.WSMsgType.CLOSE, aiohttp.WSMsgType.CLOSED)


async def test_wrong_keys(s):
    for changes, reason in [
        ({"key": "x" * 43}, "not_paired"),
        ({"key": ""}, "not_paired"),
        ({"key": None}, "not_paired"),
        ({"pc_id": "0" * 32}, "not_paired"),
        ({"protocol": 2}, "version"),
    ]:
        other = Pc(s.home, "x")
        other.pc_id, other.key = s.pc.pc_id, s.pc.key
        answer = await other.connect(**changes)
        assert (answer["type"], answer["reason"]) == ("auth_invalid", reason)
        assert answer["integration_version"]
        await other.close()


async def test_commands_need_the_key_first(s):
    async with s.home.http.ws_connect(URL + "/api/windowsill/ws") as ws:
        await ws.send_json({"type": "command", "seq": 1, "id": s.ids["switch.heater"], "action": "turn_on"})
        assert (await ws.receive(timeout=5)).type in (aiohttp.WSMsgType.CLOSE, aiohttp.WSMsgType.CLOSED)
    assert (await s.home.state("switch.heater"))["state"] == "off"


async def test_codes(s):
    pc = Pc(s.home, "CODES")
    # no dialog open: no code is right
    assert (await pc.pair("000000"))[0] == 403
    flow = await s.home.open_dialog(s.entry, "pc")
    assert flow["type"] == "progress" and flow["progress_action"] == "wait_for_pc"
    code = flow["description_placeholders"]["code"]
    assert len(code) == 7 and code[3] == " "
    wrong = f"{(int(code.replace(' ', '')) + 1) % 1_000_000:06}"
    assert (await pc.pair(wrong))[1] == {"error": "bad_code"}
    # odd requests neither pair nor use the code up
    for changes in ({"code": 5}, {"code": "12"}, {"pc_id": "../x"}, {"name": " \n"}, {"name": None}):
        assert (await pc.pair(code, **changes))[0] == 400, changes
    status, answer = await pc.pair(code, protocol=2)
    assert (status, answer["error"]) == (409, "version") and answer["integration_version"]
    # a newer dialog takes over
    newer = await s.home.open_dialog(s.entry, "pc")
    assert (await finish(s, flow))["reason"] == "code_replaced"
    code2 = newer["description_placeholders"]["code"]
    if code2 != code:
        assert (await pc.pair(code))[0] == 403
    assert (await pc.pair(code2))[0] == 200
    ended = await finish(s, newer)
    assert (ended["reason"], ended["description_placeholders"]["pc"]) == ("pc_added", "CODES")
    # used up
    assert (await Pc(s.home, "THIRD").pair(code2))[0] == 403
    subs = await s.home.subentries(s.entry)
    assert "THIRD" not in subs
    # a new PC sees nothing
    assert (await pc.connect())["type"] == "auth_ok"
    assert (pc.rooms, pc.devices) == ([], {})
    # and paired again it keeps its place, with a new key
    old = pc.key
    flow = await s.home.open_dialog(s.entry, "pc")
    assert (await pc.pair(flow["description_placeholders"]["code"]))[0] == 200
    await finish(s, flow)
    assert (await pc.read("bye"))["reason"] == "replaced"
    assert (await s.home.subentries(s.entry))["CODES"]["subentry_id"] == subs["CODES"]["subentry_id"]
    assert (await pc.connect(key=old))["reason"] == "not_paired"
    assert (await pc.connect())["type"] == "auth_ok"
    await pc.close()
    await s.home.remove_subentry(s.entry, subs["CODES"]["subentry_id"])


async def test_five_wrong_codes_end_it(s):
    pc = Pc(s.home, "GUESS")
    flow = await s.home.open_dialog(s.entry, "pc")
    code = flow["description_placeholders"]["code"].replace(" ", "")
    for i in range(1, 6):
        assert (await pc.pair(f"{(int(code) + i) % 1_000_000:06}"))[0] == 403
    assert (await pc.pair(code))[0] == 403
    assert (await finish(s, flow))["reason"] == "too_many_attempts"


async def test_closing_the_dialog_ends_the_code(s):
    flow = await s.home.open_dialog(s.entry, "pc")
    await s.home.close_dialog(flow)
    assert (await Pc(s.home, "LATE").pair(flow["description_placeholders"]["code"]))[0] == 403


async def test_names_are_listed_by_kind(s, pc):
    room = await share(s, "Attic", [s.pc_sub], more_devices=["input_boolean.secret"])
    assert room["title"] == "Room: Attic"
    await pc.read_until(lambda: "Attic" in [r["name"] for r in pc.rooms])
    # a new name given on the page of the integration
    await s.home.ws(
        type="config_entries/subentries/update",
        entry_id=s.entry,
        subentry_id=room["subentry_id"],
        title="Loft",
    )
    await pc.read_until(lambda: "Loft" in [r["name"] for r in pc.rooms])
    assert (await s.home.subentries(s.entry))["Loft"]["title"] == "Room: Loft"
    flow = await s.home.open_dialog(s.entry, "room", room["subentry_id"])
    fields = {f["name"]: f.get("description", {}).get("suggested_value") for f in flow["data_schema"]}
    assert fields["name"] == "Loft"
    await s.home.close_dialog(flow)
    names = [d["name"] for d in await s.home.ws(type="config/device_registry/list")]
    assert "TEST-PC" in names and not [n for n in names if n and n.startswith("PC:")]
    await s.home.remove_subentry(s.entry, room["subentry_id"])


async def test_sharing_changes_at_once(s, pc):
    room = await share(s, "Extra", [s.pc_sub], more_devices=["input_boolean.secret"])
    await pc.read_until(lambda: len(pc.rooms) == 2)
    secret = pc.device("Secret switch")
    assert (await pc.command(id=secret, action="turn_on"))["ok"]
    # changed to be shown on no PC
    flow = await s.home.open_dialog(s.entry, "room", room["subentry_id"])
    fields = {f["name"]: f.get("description", {}).get("suggested_value") for f in flow["data_schema"]}
    assert fields["more_devices"] == ["input_boolean.secret"] and fields["pcs"] == [s.pc_sub]
    done = await s.home.step(
        flow, {"name": "Extra", "pcs": [], "position": 1, "more_devices": ["input_boolean.secret"]}
    )
    assert done["reason"] == "reconfigure_successful"
    await pc.read_until(lambda: len(pc.rooms) == 1)
    assert (await pc.command(id=secret, action="turn_off"))["error"] == "refused"
    assert (await s.home.state("input_boolean.secret"))["state"] == "on"
    await s.home.call("input_boolean.turn_off", "input_boolean.secret")
    await s.home.remove_subentry(s.entry, room["subentry_id"])


async def test_renamed_entity_stays_shared_and_its_old_name_does_not(s, pc):
    heater = pc.device("Heater")
    await s.home.ws(
        type="config/entity_registry/update", entity_id="switch.heater", new_entity_id="switch.warm"
    )
    await s.home.ws(
        type="config/entity_registry/update", entity_id="switch.broken", new_entity_id="switch.heater"
    )
    await asyncio.sleep(0.5)
    assert (await pc.command(id=heater, action="turn_on"))["ok"]
    await s.home.wait_state("switch.warm", "on")
    await pc.read_until(lambda: pc.devices[heater]["on"])
    await s.home.ws(
        type="config/entity_registry/update", entity_id="switch.heater", new_entity_id="switch.broken"
    )
    await s.home.ws(
        type="config/entity_registry/update",
        entity_id="switch.warm",
        new_entity_id="switch.heater",
        name="Warmer",
    )
    await pc.read_until(lambda: pc.devices[heater]["name"] == "Warmer")
    await s.home.ws(type="config/entity_registry/update", entity_id="switch.heater", name=None)
    await pc.read_until(lambda: pc.devices[heater]["name"] == "Heater")
    await s.home.call("switch.turn_off", "switch.heater")


async def test_unplugged_device(s, pc):
    heater = pc.device("Heater")
    await s.home.ws(type="config/entity_registry/update", entity_id="switch.heater", disabled_by="user")
    await pc.read_until(lambda: not pc.devices[heater]["available"])
    await s.home.ws(type="config/entity_registry/update", entity_id="switch.heater", disabled_by=None)
    # Home Assistant loads it again by itself after half a minute; not waited for here
    await s.home.post("/api/services/template/reload")
    await pc.read_until(lambda: pc.devices[heater]["available"], 40)


async def test_second_connection_takes_over(s, pc):
    other = Pc(s.home, pc.name)
    other.pc_id, other.key = pc.pc_id, pc.key
    assert (await other.connect())["type"] == "auth_ok"
    assert (await pc.read("bye"))["reason"] == "replaced"
    assert (await other.command(id=other.device("Heater"), action="turn_off"))["ok"]
    await other.close()


async def test_connected_sensor_and_rename(s):
    sensor = next(
        e["entity_id"]
        for e in await s.home.get("/api/states")
        if e["entity_id"].startswith("binary_sensor.") and "test" in e["entity_id"]
    )
    await s.home.wait_state(sensor, "off")
    await s.pc.connect()
    await s.home.wait_state(sensor, "on")
    flow = await s.home.open_dialog(s.entry, "pc", s.pc_sub)
    assert (await s.home.step(flow, {"name": "Alex's PC"}))["reason"] == "reconfigure_successful"
    await asyncio.sleep(0.3)
    assert (await s.home.state(sensor))["attributes"]["friendly_name"] == "Alex's PC Connected"
    await s.pc.close()
    await s.home.wait_state(sensor, "off")


FACTS = {
    "locked": False,
    "idle": 3,
    "user": "alex",
    "monitors": True,
    "full_screen": False,
    "cpu": 12,
    "gpu": None,
    "memory": 48.5,
    "boot": "2026-12-24T07:00:00+00:00",
    "disks": {"C": 412.0, "cd": 1, "Ä": 1},
    "volume": 40,
    "muted": False,
    "title": "Secret plans",
}


@pytest_asyncio.fixture(scope="session", loop_scope="session")
async def den(s):
    """A PC that tells about itself."""
    pc = await pair(s, "DEN")
    yield pc
    await pc.close()
    await s.home.remove_subentry(s.entry, (await s.home.subentries(s.entry))["DEN"]["subentry_id"])
    await asyncio.sleep(0.3)
    assert not await den_states(s)


async def den_states(s) -> dict[str, str]:
    states = await s.home.get("/api/states")
    return {
        e["entity_id"].replace(".den_", "."): e["state"]
        for e in states
        if e["entity_id"].split(".")[1][:4] == "den_"
    }


async def tell(s, den, can: list, **changes) -> dict[str, str]:
    facts = {k: v for k, v in (FACTS | changes).items() if v != "leave out"}
    await den.ws.send_json({"type": "pc", "facts": facts, "can": can})
    await asyncio.sleep(0.4)
    return await den_states(s)


async def test_pc_as_a_device(s, den):
    await den.connect()
    assert await den_states(s) == {"binary_sensor.connected": "on"}
    now = await tell(s, den, [])
    assert now == {
        "binary_sensor.connected": "on",
        "binary_sensor.locked": "off",
        "binary_sensor.full_screen": "off",
        "binary_sensor.monitors": "on",
        "binary_sensor.muted": "off",
        "sensor.idle_time": "3",
        "sensor.signed_in_user": "alex",
        "sensor.cpu_load": "12",
        "sensor.memory_used": "48.5",
        "sensor.last_boot": "2026-12-24T07:00:00+00:00",
        "sensor.free_space_c": "412.0",
        "sensor.volume": "40",
    }
    now = await tell(s, den, [], locked=True, gpu=7, memory="much", idle=-1)
    assert (now["binary_sensor.locked"], now["sensor.gpu_load"]) == ("on", "7")
    assert (now["sensor.memory_used"], now["sensor.idle_time"]) == ("unknown", "unknown")
    # what the PC no longer shares is gone, and not only without a value
    now = await tell(s, den, [], user="leave out", gpu=None)
    assert "sensor.signed_in_user" not in now
    assert now["sensor.gpu_load"] == "unknown"
    await den.close()
    await s.home.wait_state("binary_sensor.den_connected", "off")
    assert set((await den_states(s)).values()) == {"off", "unavailable"}


async def test_pc_is_asked(s, den):
    await den.connect()
    everything = ["lock", "sleep", "shut_down", "monitors", "volume", "format_the_disk", 7]
    now = await tell(s, den, everything)
    assert {k for k in now if k.startswith("button.")} == {"button.lock", "button.sleep", "button.shut_down"}
    assert (now["switch.monitors"], now["switch.mute"], now["number.volume"]) == ("on", "off", "40")
    assert not {"binary_sensor.monitors", "binary_sensor.muted", "sensor.volume"} & set(now)

    async def ask(action: str, entity: str, reply: dict, **data) -> tuple[dict, bool]:
        async def press() -> bool:
            try:
                await s.home.call(action, entity, **data)
            except AssertionError:
                return False
            return True

        pressed = asyncio.create_task(press())
        asked = await den.read("pc_command")
        await den.ws.send_json({"type": "pc_result", "seq": asked["seq"], **reply})
        return {k: asked[k] for k in ("action", "data")}, await pressed

    yes = {"ok": True}
    assert await ask("button.press", "button.den_shut_down", yes) == (
        {"action": "shut_down", "data": {}},
        True,
    )
    assert await ask("windowsill.shut_down", "button.den_shut_down", yes, warning="00:15:00") == (
        {"action": "shut_down", "data": {"warn": 15, "force": False}},
        True,
    )
    # the whole PC as the target
    device = await s.home.ws(type="config/device_registry/list")
    device = next(d["id"] for d in device if d["name"] == "DEN")
    den.seen.clear()
    assert (await ask("windowsill.shut_down", [], yes, device_id=device))[0]["data"] == {
        "warn": 10,
        "force": False,
    }
    assert len([m for m in den.seen if m["type"] == "pc_command"]) == 1

    async def act(action: str, **data) -> tuple[str, dict]:
        asked, good = await ask(f"windowsill.{action}", [], yes, device_id=device, **data)
        assert good
        return asked["action"], asked["data"]

    assert await act("lock") == ("lock", {})
    assert await act("sleep", warning="00:00:20") == ("sleep", {"warn": 1})
    assert await act("sleep", warning=0) == ("sleep", {"warn": 0})
    assert await act("monitors", state=False) == ("monitors", {"on": False})
    assert await act("monitors", state="toggle") == ("monitors", {"on": False})
    assert await act("mute", state="toggle") == ("muted", {"on": True})
    assert await act("set_volume", level=12.4) == ("volume", {"level": 12})
    assert await act("set_volume", change=-10) == ("volume", {"level": 30})
    assert await act("set_volume", change=90) == ("volume", {"level": 100})

    async def fails(action: str, target: str = device, **data) -> None:
        den.seen.clear()
        with pytest.raises(AssertionError):
            await s.home.call(f"windowsill.{action}", [], device_id=target, **data)
        assert not [m for m in den.seen if m["type"] == "pc_command"]

    await fails("shut_down", warning="05:00:00")
    await fails("set_volume")
    await fails("set_volume", level=5, change=5)
    await fails("mute", state="maybe")
    # not allowed at the PC
    await fails("restart")
    await fails("shut_down", force=True)
    # nothing that has Windowsill
    await fails("lock", target="nothing")
    with pytest.raises(AssertionError):
        await s.home.call("windowsill.lock", "switch.heater")
    await tell(s, den, [*everything, "restart", "force"])
    assert await act("restart", force=True) == ("restart", {"warn": 10, "force": True})
    assert await ask("number.set_value", "number.den_volume", yes, value=55) == (
        {"action": "volume", "data": {"level": 55}},
        True,
    )
    assert await ask("switch.turn_off", "switch.den_monitors", yes) == (
        {"action": "monitors", "data": {"on": False}},
        True,
    )
    assert (await ask("switch.turn_on", "switch.den_mute", {"ok": False, "message": "No sound device"}))[
        1
    ] is False
    # taken back at the PC
    now = await tell(s, den, ["lock"])
    with pytest.raises(AssertionError):
        await s.home.call("windowsill.shut_down", [], device_id=device)
    assert {k for k in now if k.split(".")[0] in ("button", "switch", "number")} == {"button.lock"}
    assert now["binary_sensor.monitors"] == "on"
    await den.close()


async def test_pc_gone_while_asked(s, den):
    await den.connect()
    await tell(s, den, ["lock"])
    pressed = asyncio.create_task(s.home.call("button.press", "button.den_lock"))
    await den.read("pc_command")
    await den.close()
    with pytest.raises(AssertionError):
        await asyncio.wait_for(pressed, 5)
    assert (await den_states(s))["button.lock"] == "unavailable"


LEVELS = {"brightness": 50, "contrast": 60, "gamma": 1.25, "vibrance": 70}
LEFT = {"id": "del_1", "name": "Left", "nvidia": LEVELS, "followed": True, "windows": LEVELS}
LEFT["presets"] = {"nvidia": "Night", "windows": None}
RIGHT = {"id": "del_2", "name": "Right", "nvidia": LEVELS, "followed": False, "windows": LEVELS}
PRESETS = {"nvidia": ["Standard", "Night"], "windows": ["Standard"]}
SOUND = {
    "outputs": ["Speakers", "Headset"],
    "inputs": ["Webcam"],
    "output": "Speakers",
    "output_calls": "Headset",
    "input": "Webcam",
    "input_calls": None,
}
MAC = "02:00:5e:10:00:01"


async def test_what_runs_on_a_pc(s, den):
    await den.connect()
    now = await tell(s, den, [], program="Game", programs=["Browser", "Game", 7], media=None)
    assert (now["sensor.active_program"], now["sensor.playing_media"]) == ("Game", "Nothing")
    song = {"title": "Song", "artist": "Band", "playing": False}
    now = await tell(s, den, [], program=None, programs=["Browser"], media=song)
    # nothing is in front, and the list is still there
    assert (now["sensor.active_program"], now["sensor.playing_media"]) == ("Nothing", "Song")
    state = await s.home.get("/api/states/sensor.den_active_program")
    assert state["attributes"]["programs"] == ["Browser"]
    state = await s.home.get("/api/states/sensor.den_playing_media")
    assert (state["attributes"]["artist"], state["attributes"]["playing"]) == ("Band", False)
    # no longer shared
    now = await tell(s, den, [])
    assert not {"sensor.active_program", "sensor.playing_media"} & set(now)


async def test_a_countdown_is_told(s, den):
    await den.connect()
    now = await tell(s, den, ["shut_down", "cancel"], countdown=None)
    assert (now["sensor.countdown"], now["button.cancel_countdown"]) == ("unknown", "unknown")
    now = await tell(s, den, ["shut_down", "cancel"], countdown={"action": "shut_down", "ends": 1798230000})
    assert now["sensor.countdown"] == "2026-12-25T20:20:00+00:00"
    state = await s.home.get("/api/states/sensor.den_countdown")
    assert state["attributes"]["action"] == "shut_down"


LOAD = {"cpu": 5, "gpu": None, "memory": 20, "boot": FACTS["boot"], "disks": {"C": 400}}
POWER = ["sleep", "shut_down", "restart", "cancel"]


async def test_the_service_takes_turns_with_the_app(s, den):
    await den.close()
    await s.home.wait_state("binary_sensor.den_connected", "off")
    service = Pc(s.home, "DEN")
    service.pc_id, service.key = den.pc_id, den.key

    async def report(can: list = POWER, **more) -> dict[str, str]:
        await service.ws.send_json({"type": "pc", "facts": LOAD | more, "can": can})
        await asyncio.sleep(0.4)
        return await den_states(s)

    try:
        # with the app, first: what only that has must outlive its going
        await den.connect()
        with_app = await tell(s, den, ["lock", *POWER, "volume"], gpu=7)
        assert (await service.connect(type="auth_service"))["type"] == "auth_ok"
        now = await report()
        assert now == with_app, "it is silent while the app is there"
        assert not [m for m in service.seen if m["type"] in ("rooms", "state", "timers", "assist")]
        await den.close()
        await s.home.wait_state("sensor.den_cpu_load", "5")
        now = await den_states(s)
        assert set(now) == set(with_app)
        assert now["binary_sensor.connected"] == "on"
        assert (now["sensor.memory_used"], now["sensor.free_space_c"]) == ("20", "400")
        for gone in ("sensor.idle_time", "sensor.gpu_load", "number.volume", "switch.mute", "button.lock"):
            assert now[gone] == "unavailable", gone
        for there in ("button.shut_down", "button.cancel_countdown", "sensor.countdown"):
            assert now[there] != "unavailable", there

        # it is asked for what it can, and only for that
        device = await s.home.ws(type="config/device_registry/list")
        device = next(d["id"] for d in device if d["name"] == "DEN")
        pressed = asyncio.create_task(s.home.call("windowsill.shut_down", [], device_id=device))
        asked = await service.read("pc_command")
        assert (asked["action"], asked["data"]) == ("shut_down", {"warn": 10, "force": False})
        await service.ws.send_json({"type": "pc_result", "seq": asked["seq"], "ok": True})
        await pressed
        with pytest.raises(AssertionError):
            await s.home.call("windowsill.hibernate", [], device_id=device)
        await s.home.call("windowsill.lock", [], device_id=device)
        await s.home.call("button.press", "button.den_lock")
        await service.watch(0.3)
        assert len([m for m in service.seen if m["type"] == "pc_command"]) == 1
        # what it must not offer is not taken either
        now = await report([*POWER, "lock", "volume"])
        assert now["button.lock"] == "unavailable"

        # somebody signs in while it counts down
        now = await report(countdown={"action": "shut_down", "ends": 1798230000})
        assert now["sensor.countdown"] == "2026-12-25T20:20:00+00:00"
        await den.connect()
        assert (await den_states(s))["sensor.cpu_load"] == "5", "no gap until the app has told something"
        now = await tell(s, den, ["lock", *POWER, "volume"])
        assert now["sensor.cpu_load"] == "12" and now["button.lock"] != "unavailable"
        assert now["sensor.countdown"] == "2026-12-25T20:20:00+00:00"
        pressed = asyncio.create_task(s.home.call("button.press", "button.den_cancel_countdown"))
        for side in (service, den):
            asked = await side.read("pc_command")
            assert asked["action"] == "cancel"
            await side.ws.send_json({"type": "pc_result", "seq": asked["seq"], "ok": True})
        await pressed
        # what is turned off at the PC goes for good, as before
        assert "sensor.cpu_load" not in await tell(s, den, ["lock"], cpu="leave out")
    finally:
        await den.close()
        await service.close()
    await s.home.wait_state("binary_sensor.den_connected", "off")


async def test_the_service_needs_the_key(s, den):
    service = Pc(s.home, "DEN")
    service.pc_id, service.key = den.pc_id, "wrong"
    answer = await service.connect(type="auth_service")
    assert (answer["type"], answer["reason"]) == ("auth_invalid", "not_paired")
    await service.close()


async def test_pc_controls(s, den):
    await den.connect()
    can = ["sound", "media", "picture", "cancel", "show_camera"]
    now = await tell(s, den, can, sound=SOUND, presets=PRESETS, screens=[LEFT, RIGHT, {"id": "No good"}, 3])
    assert (now["select.sound_output"], now["select.sound_output_for_calls"]) == ("Speakers", "Headset")
    assert now["select.microphone"] == "Webcam"
    # NVIDIA's sliders only where they show what happens in its Control Panel
    assert {k: v for k, v in now.items() if k.startswith("number.")} == {
        "number.left_nvidia_brightness": "50",
        "number.left_nvidia_contrast": "60",
        "number.left_nvidia_gamma": "1.25",
        "number.left_nvidia_vibrance": "70",
        "number.left_windows_brightness": "50",
        "number.left_windows_contrast": "60",
        "number.left_windows_gamma": "1.25",
        "number.right_windows_brightness": "50",
        "number.right_windows_contrast": "60",
        "number.right_windows_gamma": "1.25",
    }
    assert {k: v for k, v in now.items() if k.endswith("_preset")} == {
        "select.left_nvidia_preset": "Night",
        "select.left_windows_preset": "unknown",
        "select.right_nvidia_preset": "unknown",
        "select.right_windows_preset": "unknown",
    }
    state = await s.home.get("/api/states/select.den_right_nvidia_preset")
    assert state["attributes"]["options"] == ["Standard", "Night"]
    devices = await s.home.ws(type="config/device_registry/list")
    device = next(d["id"] for d in devices if d["name"] == "DEN")

    async def asked(action: str, entity=(), **data) -> list:
        call = asyncio.create_task(s.home.call(action, entity or [], **data))
        command = await den.read("pc_command")
        await den.ws.send_json({"type": "pc_result", "seq": command["seq"], "ok": True})
        await call
        return [command["action"], command["data"]]

    assert await asked("select.select_option", "select.den_sound_output", option="Headset") == [
        "sound",
        {"use": "output", "device": "Headset"},
    ]
    assert await asked("select.select_option", "select.den_right_nvidia_preset", option="Night") == [
        "picture",
        {"monitor": "del_2", "way": "nvidia", "preset": "Night"},
    ]
    assert await asked("button.press", "button.den_next") == ["media", {"key": "next"}]
    assert await asked("button.press", "button.den_cancel_countdown") == ["cancel", {}]
    assert await asked("button.press", "button.den_reset_picture") == ["picture", {"normal": True}]
    assert await asked("number.set_value", "number.den_left_nvidia_vibrance", value=80) == [
        "picture",
        {"monitor": "del_1", "way": "nvidia", "vibrance": 80},
    ]
    assert await asked("number.set_value", "number.den_right_windows_gamma", value=1.1) == [
        "picture",
        {"monitor": "del_2", "way": "windows", "gamma": 1.1},
    ]

    async def act(action: str, **data) -> list:
        return await asked(f"windowsill.{action}", device_id=device, **data)

    assert await act("cancel") == ["cancel", {}]
    assert await act("media", command="play_pause") == ["media", {"key": "play_pause"}]
    assert await act("set_sound_device", use="input_calls", device="Webcam") == [
        "sound",
        {"use": "input_calls", "device": "Webcam"},
    ]
    assert await act("set_nvidia_picture", monitor="Right", contrast=65, vibrance=80) == [
        "picture",
        {"monitor": "Right", "contrast": 65, "vibrance": 80, "way": "nvidia"},
    ]
    assert await act("set_windows_picture", gamma=1.4) == ["picture", {"gamma": 1.4, "way": "windows"}]
    assert await act("set_picture_preset", way="nvidia", preset="Night", monitor="Left") == [
        "picture",
        {"monitor": "Left", "way": "nvidia", "preset": "Night"},
    ]
    assert await act("reset_picture", monitor="Left") == ["picture", {"monitor": "Left", "normal": True}]
    for action, data in (
        ("set_windows_picture", {"vibrance": 80}),
        ("set_nvidia_picture", {"monitor": "Left"}),
        ("set_nvidia_picture", {"gamma": 5}),
        ("media", {"command": "stop"}),
        ("show_camera", {"camera": "camera.not_shared"}),
    ):
        den.seen.clear()
        with pytest.raises(AssertionError):
            await s.home.call(f"windowsill.{action}", [], device_id=device, **data)
        assert not [m for m in den.seen if m["type"] == "pc_command"]
    # a monitor that is off comes back as it was
    now = await tell(s, den, can, sound=SOUND, presets=PRESETS, screens=[RIGHT])
    assert (now["number.left_nvidia_gamma"], now["number.right_windows_gamma"]) == ("unavailable", "1.25")
    now = await tell(s, den, can, sound=SOUND, presets=PRESETS, screens=[LEFT, RIGHT])
    assert now["number.left_nvidia_gamma"] == "1.25"
    # taken back at the PC
    now = await tell(s, den, [])
    assert not [k for k in now if k.split(".")[0] in ("number", "select", "button")]


async def test_waking(s, den):
    await den.connect()
    assert "button.wake" not in await tell(s, den, ["wake"], adapters=[])
    await tell(s, den, ["wake"], adapters=[MAC, "nonsense"])
    await den.close()
    await s.home.wait_state("binary_sensor.den_connected", "off")
    # the PC is off, and this is what it is for
    assert (await den_states(s))["button.wake"] == "unknown"
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as ear:
        ear.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        ear.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
        ear.bind(("", 9))
        ear.settimeout(3)
        await s.home.call("button.press", "button.den_wake")
        heard = await asyncio.to_thread(ear.recv, 1000)
    assert heard == b"\xff" * 6 + bytes.fromhex(MAC.replace(":", "")) * 16
    await den.connect()
    await den.ws.send_json({"type": "pc", "facts": {}, "can": []})
    await asyncio.sleep(0.6)
    assert "button.wake" not in await den_states(s)


NOTIFY = "notify.den_notifications"
EVENT = "windowsill_notification_action"
PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
)


async def notified(s, den, action: str, ok: bool = True, **data) -> dict:
    """What the PC gets when an automation runs the action."""
    sending = asyncio.create_task(s.home.call(action, NOTIFY, **data))
    asked = await den.read("pc_command")
    answer = {"ok": True} if ok else {"ok": False, "message": "No room"}
    await den.ws.send_json({"type": "pc_result", "seq": asked["seq"], **answer})
    if ok:
        await sending
    else:
        with pytest.raises(AssertionError):
            await sending
    return asked


async def answered(den, **message) -> bool:
    den.seq += 1
    await den.ws.send_json({"type": "notification_answer", "seq": den.seq, **message})
    while (result := await den.read("result"))["seq"] != den.seq:
        pass
    return result["ok"]


async def test_plain_notification(s, den):
    await den.connect()
    assert "notify.notifications" not in await tell(s, den, [])
    assert (await tell(s, den, ["notify"]))["notify.notifications"] == "unknown"
    asked = await notified(s, den, "notify.send_message", message="Coming down?", title="Dinner is ready")
    assert asked["action"] == "notify"
    assert len(asked["data"].pop("id")) == 32
    assert asked["data"] == {
        "message": "Coming down?",
        "title": "Dinner is ready",
        "buttons": [],
        "sound": "default",
        "critical": False,
    }
    assert (await den_states(s))["notify.notifications"] != "unknown"
    await notified(s, den, "notify.send_message", ok=False, message="Hello")
    # switched off at the PC
    assert "notify.notifications" not in await tell(s, den, [])
    await den.close()


async def test_notification_with_everything(s, den):
    async def picture(request: web.Request) -> web.Response:
        if "doorstep" not in request.path:
            raise web.HTTPNotFound
        return web.Response(body=PNG, content_type="image/png")

    app = web.Application()
    app.router.add_get("/{name}", picture)
    pictures = web.AppRunner(app)
    await pictures.setup()
    await web.TCPSite(pictures, "127.0.0.1", 18199).start()
    den_sub = (await s.home.subentries(s.entry))["DEN"]["subentry_id"]
    room = await share(s, "Garage", [den_sub], more_devices=["input_boolean.guest_mode"])
    await den.connect()
    await tell(s, den, ["notify"])
    send = "windowsill.send_notification"
    buttons = [{"action": "close", "title": "Close it"}, {"action": "later", "title": "Ask again in 30 min"}]
    try:
        asked = await notified(
            s,
            den,
            send,
            title="Garage door is still open",
            message="It has been open for 20 minutes.",
            picture="image.doorstep",
            buttons=buttons,
            reply="Type a reply",
            url="/lovelace/garage",
            room="garage",
            tag="garage",
            sound="reminder",
            critical=True,
        )
        first = asked["data"]
        assert base64.b64decode(first.pop("picture")) == PNG
        one = first.pop("id")
        assert first == {
            "title": "Garage door is still open",
            "message": "It has been open for 20 minutes.",
            "buttons": buttons,
            "reply": "Type a reply",
            "url": "/lovelace/garage",
            "room": den.rooms[0]["id"],
            "tag": "garage",
            "sound": "reminder",
            "critical": True,
        }
        address = "http://127.0.0.1:18199/doorstep.png"
        two = (await notified(s, den, send, message="x", picture=address, buttons=buttons))["data"]
        assert base64.b64decode(two["picture"]) == PNG
        # without its picture or its room rather than not at all
        for missing in ("image.nowhere", "image.not_there", "camera.not_there", address.replace("door", "")):
            asked = await notified(s, den, send, message="x", picture=missing, room="Attic")
            assert not {"picture", "room"} & set(asked["data"])

        async with s.home.events(EVENT) as events:
            # only what was offered, and once
            assert not await answered(den, id=one, action="open_the_safe")
            assert not await answered(den, id="other", action="close")
            assert not await answered(den, id=["x"], action={"a": 1})
            assert not await answered(den, id=two["id"], action="reply", reply="hello")
            assert not await answered(den, id=one, action="close", reply="hello")
            assert await answered(den, id=one, action="reply", reply="On my way")
            assert not await answered(den, id=one, action="close")
            assert await answered(den, id=two["id"], action="later")
            await asyncio.sleep(0.2)
            assert [(e["action"], e["reply"], e["tag"], e["pc"]) for e in events] == [
                ("reply", "On my way", "garage", "DEN"),
                ("later", None, None, "DEN"),
            ]
            assert events[0]["device_id"]
        asked = await notified(s, den, "windowsill.clear_notification", tag="garage")
        assert (asked["action"], asked["data"]) == ("clear_notification", {"tag": "garage"})
    finally:
        await pictures.cleanup()
        await s.home.remove_subentry(s.entry, room["subentry_id"])
        await den.close()


async def test_live_notification(s, den):
    await den.connect()
    await tell(s, den, ["notify"])
    wash = {"message": "Spinning", "tag": "wash", "live": True, "icon": "mdi:washing-machine"}
    more = {"progress": 60.5, "progress_left": "Spinning", "progress_right": "12 min"}
    got = (await notified(s, den, "windowsill.send_notification", **wash, **more))["data"]
    assert got.pop("id")
    assert got == wash | more | {"ring": False, "buttons": [], "sound": "default", "critical": False}
    done = (await notified(s, den, "windowsill.send_notification", **wash, sound="reminder"))["data"]
    assert (done["ring"], done["sound"], "progress" in done) == (True, "reminder", False)
    await den.close()


async def test_bad_notifications(s, den):
    await den.connect()
    await tell(s, den, ["notify"])
    den.seen.clear()
    button = {"action": "a", "title": "A"}
    for data in (
        {},
        {"message": "x", "url": "file:///C:/Windows/System32/calc.exe"},
        {"message": "x", "url": "//elsewhere"},
        {"message": "x", "picture": "light.desk_light"},
        {"message": "x", "picture": "/config/secrets.yaml"},
        {"message": "x", "sound": "loud"},
        {"message": "x", "buttons": [{"title": "No action"}]},
        {"message": "x", "buttons": [button] * 6},
        {"message": "x", "buttons": [button] * 5, "reply": "Reply"},
        {"message": "x", "tag": ""},
        {"message": "x", "icon": "garage"},
        {"message": "x", "live": True},
        {"message": "x", "tag": "wash", "progress": 5},
        {"message": "x", "tag": "wash", "live": True, "progress": 101},
    ):
        with pytest.raises(AssertionError):
            await s.home.call("windowsill.send_notification", NOTIFY, **data)
    # a PC that is not connected does not hold anything up, and does not get it later
    await den.close()
    await s.home.wait_state("binary_sensor.den_connected", "off")
    await s.home.call("windowsill.send_notification", NOTIFY, message="x")
    await den.connect()
    await tell(s, den, ["notify"])
    assert not [m for m in den.seen if m["type"] == "pc_command"]
    await tell(s, den, [])
    await den.close()


async def test_announcement(s, den):
    await den.connect()
    await tell(s, den, ["notify"])
    said = {"message": "Someone is at the door", "critical": True}
    with pytest.raises(AssertionError):
        await s.home.call("windowsill.announce", NOTIFY, **said)
    await tell(s, den, ["notify", "speak"])
    got = (await notified(s, den, "windowsill.announce", **said))["data"]
    assert got.pop("id")
    assert got == said | {"chime": True, "aloud": True, "only_aloud": True}


async def allow_assistant(s, on: bool) -> None:
    flow = await s.home.open_dialog(s.entry, "pc", s.pc_sub)
    name = next(n for n, e in (await s.home.subentries(s.entry)).items() if e["subentry_id"] == s.pc_sub)
    done = await s.home.step(flow, {"name": name, "assistant": on})
    assert done["reason"] == "reconfigure_successful", done


async def until_over(pc) -> list[dict]:
    """Every word of the assistant up to the end of its answer."""
    got = []
    while not got or got[-1]["event"] not in ("answer", "failed"):
        got.append(await pc.read("assist_event", 15))
    return got


async def next_timers(pc) -> dict:
    """The next message about timers, also one that was passed over while reading others."""
    while not (waiting := [m for m in pc.seen if m["type"] == "timers"]):
        await pc.read("timers", 15)
    pc.seen.remove(waiting[0])
    return waiting[0]


async def test_assistant_only_after_it_was_turned_on(s, pc):
    await s.home.call("light.turn_off", "light.plain_light")
    await pc.ws.send_json({"type": "assist"})
    await pc.ws.send_json({"type": "assist", "seq": 1, "text": "Turn on the Plain Light"})
    assert [m["event"] for m in await until_over(pc)] == ["failed"]
    assert not [m for m in pc.seen if m["type"] == "assist" and m["on"]]
    await pc.ws.send_json({"type": "assist", "seq": 2})
    assert [m["event"] for m in await until_over(pc)] == ["failed"]
    assert (await s.home.state("light.plain_light"))["state"] == "off"


async def test_assistant_typed_and_spoken(s, pc):
    nothing = {"type": "assist", "on": False, "voice": False, "speaks": False}
    assert await pc.read("assist") == nothing
    await allow_assistant(s, True)
    assert await pc.read("assist") == {"type": "assist", "on": True, "voice": True, "speaks": True}
    # typed, and about a light that is not shared with this PC
    await pc.ws.send_json({"type": "assist", "seq": 5, "text": "Turn on the Plain Light", "fresh": True})
    answer = (await until_over(pc))[-1]
    assert (answer["event"], answer["seq"]) == ("answer", 5), answer
    assert answer["text"]
    assert answer["changed"] == []
    await s.home.wait_state("light.plain_light", "on")
    await s.home.call("light.turn_off", "light.plain_light")
    # not a question
    for odd in ("", "x" * 3000, 7):
        await pc.ws.send_json({"type": "assist", "seq": 6, "text": odd})
    # spoken: some noise, then the end
    await pc.ws.send_json({"type": "assist", "seq": 7})
    for _ in range(5):
        await pc.ws.send_bytes(bytes(range(100)) * 32)
    await pc.ws.send_bytes(b"")
    events = await until_over(pc)
    assert {e["seq"] for e in events} == {7}
    assert [e["text"] for e in events if e["event"] == "heard"] == ["Turn on the heater"]
    assert events[-1]["event"] == "answer", events
    assert events[-1]["changed"] == [s.ids["switch.heater"]]
    await s.home.wait_state("switch.heater", "on")
    await s.home.call("switch.turn_off", "switch.heater")
    # what was understood so far comes while somebody is still speaking
    await pc.ws.send_json({"type": "assist", "seq": 77})
    await pc.ws.send_bytes(bytes(range(100)) * 32)
    early = await pc.read("assist_event", 5)
    assert (early["event"], early["text"], early["seq"]) == ("hearing", "Turn on the heater", 77)
    await pc.ws.send_bytes(b"")
    events = await until_over(pc)
    assert events[-1]["event"] == "answer", events
    assert "hearing" not in [e["event"] for e in events]
    await s.home.wait_state("switch.heater", "on")
    await s.home.call("switch.turn_off", "switch.heater")
    # nothing was said
    await pc.ws.send_json({"type": "assist", "seq": 8})
    await pc.ws.send_bytes(bytes(3200))
    await pc.ws.send_bytes(b"")
    assert (await until_over(pc))[-1]["text"] == "Nothing was understood"
    # a new question ends the one before, and one can be given up
    await pc.ws.send_json({"type": "assist", "seq": 9})
    await pc.ws.send_json({"type": "assist", "seq": 10})
    await pc.ws.send_json({"type": "assist", "seq": 10, "stop": True})
    await pc.ws.send_json({"type": "assist", "seq": 11, "text": "What is the weather like on the moon"})
    events = await until_over(pc)
    assert {e["seq"] for e in events} == {11}
    assert events[-1]["event"] == "answer"
    # sound that belongs to nothing
    await pc.ws.send_bytes(bytes(3200))
    await allow_assistant(s, False)
    assert await pc.read("assist") == nothing
    await pc.ws.send_json({"type": "assist", "seq": 12, "text": "Turn on the Plain Light"})
    assert (await until_over(pc))[-1]["event"] == "failed"


async def test_what_the_assistant_changed(s, pc):
    await allow_assistant(s, True)

    async def ask(seq: int, text: str) -> dict:
        await pc.ws.send_json({"type": "assist", "seq": seq, "text": text, "fresh": True})
        answer = (await until_over(pc))[-1]
        assert answer["event"] == "answer", answer
        return answer

    heater = s.ids["switch.heater"]
    try:
        assert (await ask(50, "Turn on the heater"))["changed"] == [heater]
        # one that is on already is one of them
        assert (await ask(51, "Turn on the heater"))["changed"] == [heater]
        # a question is not
        assert (await ask(52, "Is the heater on?"))["changed"] == []
        await s.home.call("switch.turn_off", "switch.heater")
        # what a script does for it
        await s.home.ws(
            type="homeassistant/expose_entity",
            assistants=["conversation"],
            entity_ids=["script.cozy_evening"],
            should_expose=True,
        )
        assert heater in (await ask(53, "Run Cozy evening"))["changed"]
    finally:
        await s.home.call("switch.turn_off", "switch.heater")
        await allow_assistant(s, False)


async def test_speech(s, pc):
    async def said(seq: int) -> tuple[bytes, bool]:
        sound = b""
        while True:
            m = await asyncio.wait_for(pc.ws.receive(), 15)
            if m.type is not aiohttp.WSMsgType.BINARY:
                continue
            kind, of = struct.unpack("<BI", m.data[:5])
            assert of == seq
            if kind == 5:
                return sound, m.data[5:] == b"\x01"
            assert kind & 0x7F == 4
            sound += m.data[5:]

    await pc.ws.send_json({"type": "speak", "seq": 30, "text": "Hello"})
    assert await said(30) == (b"", False)
    await allow_assistant(s, True)
    try:
        await pc.ws.send_json({"type": "speak", "seq": 31, "text": "The laundry is done"})
        sound, good = await said(31)
        assert good
        assert (sound[:4], sound[8:12]) == (b"RIFF", b"WAVE")
        assert len(sound) >= 32000
        await pc.ws.send_json({"type": "speak", "seq": 32, "text": "fail"})
        assert await said(32) == (b"", False)
        for seq, odd in enumerate(("", 7, "x" * 3000), 33):
            await pc.ws.send_json({"type": "speak", "seq": seq, "text": odd})
            assert await said(seq) == (b"", False)
        # one that is given up says nothing more
        await pc.ws.send_json({"type": "speak", "seq": 40, "text": "Never mind"})
        await pc.ws.send_json({"type": "speak", "seq": 40, "stop": True})
        await pc.ws.send_json({"type": "speak", "seq": 41, "text": "Hello"})
        while True:
            m = await asyncio.wait_for(pc.ws.receive(), 15)
            if m.type is aiohttp.WSMsgType.BINARY and struct.unpack("<BI", m.data[:5]) == (5, 41):
                break
    finally:
        await allow_assistant(s, False)


async def test_timers_on_a_dashboard(s, pc):
    async with s.home.http.get(URL + "/windowsill_cards/timers.js") as r:
        assert r.status == 200
        assert "windowsill-timers-card" in await r.text()

    async def sensors() -> list[str]:
        return [e["entity_id"] for e in await s.home.get("/api/states") if e["entity_id"].endswith("_timers")]

    assert not await sensors()
    await allow_assistant(s, True)
    try:
        for _ in range(50):
            if found := await sensors():
                break
            await asyncio.sleep(0.1)
        (sensor,) = found
        assert (await s.home.wait_state(sensor, "unknown"))["attributes"]["timers"] == []
        await pc.ws.send_json({"type": "timer", "do": "start", "seconds": 300, "name": "Tea"})
        await pc.ws.send_json({"type": "timer", "do": "start", "seconds": 900})
        for _ in range(50):
            now = await s.home.state(sensor)
            if len(now["attributes"]["timers"]) == 2:
                break
            await asyncio.sleep(0.1)
        tea, other = now["attributes"]["timers"]
        assert (tea["name"], tea["total"], other["name"]) == ("Tea", 300, "")
        assert now["state"][:19] == tea["ends"][:19]
        # it counts on, also while the PC is away
        await pc.close()
        await asyncio.sleep(0.3)
        assert (await s.home.state(sensor))["state"] == now["state"]
        await pc.connect()
        await pc.ws.send_json({"type": "timer", "do": "pause", "id": tea["id"]})
        for _ in range(50):
            now = await s.home.state(sensor)
            if now["attributes"]["timers"][0]["ends"] is None:
                break
            await asyncio.sleep(0.1)
        assert now["state"][:19] == other["ends"][:19]
        for t in (tea, other):
            await pc.ws.send_json({"type": "timer", "do": "cancel", "id": t["id"]})
        await s.home.wait_state(sensor, "unknown")
    finally:
        await allow_assistant(s, False)
    await asyncio.sleep(0.3)
    assert not await sensors()


async def test_timers(s, pc):
    pc.seen.clear()
    await pc.ws.send_json({"type": "timer", "do": "start", "seconds": 60})
    ask = {"type": "assist", "seq": 20, "text": "Set a 5 minute timer named Pizza", "fresh": True}
    await allow_assistant(s, True)
    try:
        await pc.ws.send_json(ask)
        assert (await until_over(pc))[-1]["event"] == "answer"
        while not (told := await next_timers(pc))["timers"]:
            pass
        ((pizza,), run) = told["timers"], told["run"]
        assert (pizza["name"].lower(), pizza["total"], pizza["paused"]) == ("pizza", 300, False)
        assert 290 < pizza["left"] <= 300

        async def do(what: str, **more) -> list[dict]:
            await pc.ws.send_json({"type": "timer", "do": what, **more})
            return (await next_timers(pc))["timers"]

        assert (await do("add", id=pizza["id"], seconds=60))[0]["left"] > 340
        assert (await do("pause", id=pizza["id"]))[0]["paused"] is True
        assert (await do("resume", id=pizza["id"]))[0]["paused"] is False
        for odd in (
            {"do": "start", "seconds": -5},
            {"do": "cancel", "id": 7},
            {"do": "add", "id": pizza["id"]},
        ):
            await pc.ws.send_json({"type": "timer", **odd})
        # it goes on while the PC is away
        await pc.close()
        pc.seen.clear()
        await pc.connect()
        again = await next_timers(pc)
        assert (again["run"], [t["id"] for t in again["timers"]]) == (run, [pizza["id"]])
        assert await do("cancel", id=pizza["id"]) == []
        # another minute after it rang is a new one
        ((short),) = await do("start", seconds=1, name="Pizza")
        over = await next_timers(pc)
        assert (over["timers"], over["done"]) == ([], [short["id"]])
    finally:
        await allow_assistant(s, False)


async def test_removed_pc_is_out_at_once(s):
    pc = await pair(s, "GONE")
    sub = (await s.home.subentries(s.entry))["GONE"]["subentry_id"]
    room = await share(s, "Shared", [sub], more_devices=["input_boolean.secret"])
    await pc.connect()
    secret = pc.device("Secret switch")
    await s.home.remove_subentry(s.entry, sub)
    await pc.ws.send_json({"type": "command", "seq": 1, "id": secret, "action": "turn_on"})
    assert (await pc.read("bye"))["reason"] == "removed"
    assert (await pc.connect())["reason"] == "not_paired"
    assert (await s.home.state("input_boolean.secret"))["state"] == "off"
    await asyncio.sleep(0.2)
    assert not any("gone" in e["entity_id"] for e in await s.home.get("/api/states"))
    await s.home.remove_subentry(s.entry, room["subentry_id"])


async def test_restart_with_a_pc_connected(s):
    """Stopping is not held up by a connected PC, and the pairing is there afterwards."""
    await s.pc.connect()
    took = await s.home.stop()
    assert took < 25, took
    await s.home.start()
    assert (await s.pc.connect())["type"] == "auth_ok"
    assert [r["name"] for r in s.pc.rooms] == ["Office"]
    await s.pc.close()


async def test_key_is_not_stored_or_logged(s):
    stored = (s.home.folder / ".storage" / "core.config_entries").read_text()
    assert s.pc.pc_id in stored
    assert s.pc.key not in stored
    assert s.pc.key not in s.home.log.read_text()


async def test_nothing_went_wrong_in_the_log(s):
    lines = s.home.log.read_text().splitlines()
    bad = [
        line
        for line in lines
        if "windowsill" in line and (" ERROR " in line or "Traceback" in line or "Detected" in line)
    ]
    # (the deliberately broken switch is Home Assistant's to report, and so is a video that ended)
    known = ("nothing.here", "Stream ended")
    assert not [line for line in bad if not any(k in line for k in known)], bad


async def test_one_manifest() -> None:
    """HAIGS refuses the source archive when a second manifest.json is in it."""
    found = [f for part in ("custom_components", "tests") for f in (REPO / part).rglob("manifest.json")]
    assert found == [REPO / "custom_components" / "windowsill" / "manifest.json"]
