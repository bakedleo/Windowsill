"""A throwaway Home Assistant to try the app with: `python demo.py [folder]`.

Prints a code for the app. Once a PC has used it, shares two rooms with it. After that every line in
`<folder>/do` ("light.turn_on light.desk_light", "code" for another code, or "assistant on") is carried
out. Data may follow as name=value, or as JSON.
"""

import asyncio
import json
from pathlib import Path
import shutil
import sys
import tempfile

from home import CLIENT, HERE, REPO, Home

# Its web page lets anybody in who comes through Docker's own gateway: there is nothing in it
OPEN = """
homeassistant:
  auth_providers:
    - type: trusted_networks
      trusted_networks: [172.17.0.1/32]
      allow_bypass_login: true
    - type: homeassistant
"""
HOUSE = [
    *("fan.ceiling_fan", "climate.thermostat", "climate.hallway", "media_player.hi_fi", "media_player.radio"),
    *(
        "cover.curtain",
        "cover.slats",
        "cover.shutter",
        "lock.front_door",
        "input_select.mood",
        "input_number.dimness",
    ),
    *("scene.lake_placid", "script.good_night", "sensor.room_temperature", "sensor.room_humidity"),
    *("binary_sensor.office_window", "sensor.cellar"),
    "weather.outside",
]


async def add_pc(home: Home, entry: str) -> None:
    before = set(await home.subentries(entry))
    flow = await home.open_dialog(entry, "pc")
    print("CODE", flow["description_placeholders"]["code"], flush=True)
    while (await home.step(flow))["type"] != "abort":
        await asyncio.sleep(0.5)
    print("PAIRED", *(set(await home.subentries(entry)) - before), flush=True)


async def share(home: Home, entry: str, name: str, area: str, icon: str, more: list[str]) -> None:
    pcs = [s["subentry_id"] for s in (await home.subentries(entry)).values() if s["subentry_type"] == "pc"]
    flow = await home.step(await home.open_dialog(entry, "room"), {"area": area})
    ids = [
        e["id"]
        for e in await home.ws(type="config/entity_registry/list")
        if e["area_id"] == area and e["entity_id"] != "switch.broken"
    ]
    room = {"name": name, "pcs": pcs, "position": 1, "icon": icon, "devices": ids, "more_devices": more}
    done = await home.step(flow, room)
    assert done["type"] == "create_entry", done


async def show_answers(home: Home) -> None:
    async with home.events("windowsill_notification_action") as events:
        while True:
            await asyncio.sleep(0.3)
            while events:
                print("ANSWER", events.pop(0), flush=True)


async def main(folder: Path) -> None:
    home = Home(folder)
    config = (HERE / "configuration.yaml").read_text()
    shutil.copytree(REPO / "custom_components", folder / "custom_components")
    shutil.copytree(HERE / "test_player", folder / "custom_components" / "test_player")
    (folder / "configuration.yaml").write_text(
        config.replace("server_host: 127.0.0.1", "server_host: 0.0.0.0") + OPEN
    )
    await home.start()
    for step in ("core_config", "analytics"):
        await home.post("/api/onboarding/" + step)
    await home.post("/api/onboarding/integration", {"client_id": CLIENT, "redirect_uri": CLIENT})
    # (Home Assistant undoes an HTTP setup nobody confirms, and stops, after five minutes)
    await home.ws(type="http/config/promote")
    office = await home.ws(type="config/area_registry/create", name="Office", icon="mdi:desk")
    reading = await home.ws(type="config/area_registry/create", name="Reading room", icon="mdi:bookshelf")
    where = {
        "light.desk_light": office,
        "switch.heater": office,
        "switch.broken": office,
        "light.plain_light": reading,
    }
    for entity, area in where.items():
        await home.ws(type="config/entity_registry/update", entity_id=entity, area_id=area["area_id"])
    entry = await home.add_windowsill()
    await add_pc(home, entry)
    await share(home, entry, "Office", office["area_id"], "mdi:desk", ["input_boolean.guest_mode"])
    await share(home, entry, "House", reading["area_id"], "mdi:home", HOUSE)
    await share(home, entry, "Reading room", reading["area_id"], "mdi:bookshelf", [])
    print("READY", flush=True)
    answers = asyncio.create_task(show_answers(home))
    orders = folder / "do"
    try:
        while True:
            await asyncio.sleep(0.3)
            if not orders.exists():
                continue
            lines = orders.read_text().splitlines()
            orders.unlink()
            for line in lines:
                if line == "code":
                    await add_pc(home, entry)
                elif line in ("assistant on", "assistant off"):
                    for name, sub in (await home.subentries(entry)).items():
                        if sub["subentry_type"] == "pc":
                            flow = await home.open_dialog(entry, "pc", sub["subentry_id"])
                            await home.step(flow, {"name": name, "assistant": line.endswith("on")})
                elif line.startswith("states "):
                    for e in await home.get("/api/states"):
                        if line[7:] in e["entity_id"]:
                            print(" ", e["entity_id"], "=", e["state"])
                elif line.startswith("remove "):
                    await home.remove_subentry(entry, (await home.subentries(entry))[line[7:]]["subentry_id"])
                elif line:
                    action, entity, *data = line.split(maxsplit=2)
                    text = data[0] if data else ""
                    given = json.loads(text) if text[:1] == "{" else dict(d.split("=") for d in text.split())
                    try:
                        await home.call(action, entity, **given)
                    except AssertionError as err:
                        print("REFUSED", err, flush=True)
                print("DONE", line, flush=True)
    finally:
        answers.cancel()
        await home.stop()


if __name__ == "__main__":
    asyncio.run(main(Path(sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp())))
