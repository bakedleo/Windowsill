"""Windowsill in a real Home Assistant, seen from outside.

The tests share one Home Assistant (starting one takes a while) and one paired PC, `pc`. A test
that changes the setup puts it back.
"""

import asyncio
import json
from pathlib import Path

import aiohttp
import pytest
import pytest_asyncio

from home import URL, Home, Pc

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


async def test_changes_from_elsewhere_arrive(s, pc):
    heater = pc.device("Heater")
    await s.home.call("switch.turn_on", "switch.heater")
    await pc.read_until(lambda: pc.devices[heater]["on"])
    await s.home.call("switch.turn_off", "switch.heater")
    await pc.read_until(lambda: not pc.devices[heater]["on"])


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
    # (the deliberately broken switch is Home Assistant's to report)
    assert not [line for line in bad if "nothing.here" not in line], bad
