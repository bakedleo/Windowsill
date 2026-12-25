"""What Home Assistant can do with a PC, as actions that take the whole PC as their target."""

import asyncio
from collections.abc import Mapping
from datetime import timedelta
import math
from typing import TYPE_CHECKING, Any

from homeassistant.auth.permissions.const import POLICY_CONTROL
from homeassistant.core import HomeAssistant, ServiceCall, callback
from homeassistant.exceptions import HomeAssistantError, ServiceValidationError, Unauthorized, UnknownUser
from homeassistant.helpers import config_validation as cv, entity_registry as er
from homeassistant.helpers.target import TargetSelection, async_extract_referenced_entity_ids
import probatio

from .const import CONF_PC_ID, DOMAIN
from .hub import Hub
from .names import name_of
from .pc import BACKGROUND_ACTIONS, SOUND_USES, WAYS, Report
from .wake import wake

if TYPE_CHECKING:
    from .connection import Connection

# By what the PC has to allow for it: the switch under Settings > This PC in the app
SWITCHES = {
    "lock": "Lock",
    "shut_down": "Shut down and sleep",
    "sleep": "Shut down and sleep",
    "restart": "Hibernate and restart",
    "hibernate": "Hibernate and restart",
    "sign_out": "Sign out",
    "monitors": "Turn the monitors on and off",
    "volume": "Set the volume",
    "force": "Shut down despite unsaved work",
    "sound": "Choose the sound devices",
    "media": "Play, pause and skip",
    "picture": "Set the picture of the monitors",
    "show_camera": "Show a camera",
    "cancel": "Shut down and sleep",
}
MUTE = "mute"
SET_VOLUME = "set_volume"
WAKE = "wake"
MEDIA = "media"
SET_SOUND = "set_sound_device"
SHOW_CAMERA = "show_camera"
NVIDIA_PICTURE = "set_nvidia_picture"
WINDOWS_PICTURE = "set_windows_picture"
RESET_PICTURE = "reset_picture"
PICTURE_PRESET = "set_picture_preset"
_WAY = {NVIDIA_PICTURE: "nvidia", WINDOWS_PICTURE: "windows"}
_NEEDS = {
    MUTE: "volume",
    SET_VOLUME: "volume",
    SET_SOUND: "sound",
    NVIDIA_PICTURE: "picture",
    WINDOWS_PICTURE: "picture",
    RESET_PICTURE: "picture",
    PICTURE_PRESET: "picture",
}
_OF_VOLUME = ("level", "change")


def _state(value: Any) -> str:
    """Accept on, off and toggle. (Without quotes YAML makes true of on.)"""
    if isinstance(value, bool):
        return "on" if value else "off"
    return probatio.In(["on", "off", "toggle"])(value)


def _one_of_them(data: dict[str, Any]) -> dict[str, Any]:
    if sum(key in data for key in _OF_VOLUME) != 1:
        raise probatio.Invalid("Give either the volume, or how much it changes")
    return data


def _some_level(data: dict[str, Any]) -> dict[str, Any]:
    if not any(what in data for what in WAYS["nvidia"]):
        raise probatio.Invalid("Give at least one value to set")
    return data


def _levels(way: str) -> dict[Any, Any]:
    percent = probatio.All(probatio.Coerce(float), probatio.Range(min=0, max=100), probatio.Coerce(round))
    gamma = probatio.All(probatio.Coerce(float), probatio.Range(min=0.3, max=2.8))
    return {probatio.Optional(what): gamma if what == "gamma" else percent for what in WAYS[way]}


_MONITOR = {probatio.Optional("monitor"): cv.string}
_WARNING = {
    probatio.Optional("warning", default=timedelta(minutes=10)): probatio.All(
        cv.time_period, probatio.Range(min=timedelta(0), max=timedelta(hours=1))
    )
}
_FORCE = {probatio.Optional("force", default=False): cv.boolean}
_ON_OFF = {probatio.Required("state"): _state}
_FIELDS: dict[str, dict[Any, Any]] = {
    "lock": {},
    "shut_down": _WARNING | _FORCE,
    "sleep": _WARNING,
    "restart": _WARNING | _FORCE,
    "hibernate": _WARNING,
    "sign_out": _WARNING | _FORCE,
    "monitors": _ON_OFF,
    MUTE: _ON_OFF,
    SET_VOLUME: {
        probatio.Optional("level"): probatio.All(probatio.Coerce(float), probatio.Range(min=0, max=100)),
        probatio.Optional("change"): probatio.All(probatio.Coerce(float), probatio.Range(min=-100, max=100)),
    },
    WAKE: {},
    "cancel": {},
    MEDIA: {probatio.Required("command"): probatio.In(["play_pause", "next", "previous"])},
    SET_SOUND: {
        probatio.Required("use"): probatio.All(cv.ensure_list, [probatio.In(list(SOUND_USES))]),
        probatio.Required("device"): cv.string,
    },
    SHOW_CAMERA: {probatio.Required("camera"): cv.entity_domain("camera")},
    NVIDIA_PICTURE: _MONITOR | _levels("nvidia"),
    WINDOWS_PICTURE: _MONITOR | _levels("windows"),
    RESET_PICTURE: _MONITOR,
    PICTURE_PRESET: _MONITOR
    | {
        probatio.Required("way"): probatio.In(list(WAYS)),
        probatio.Required("preset"): cv.string,
    },
}
_CHECKS = {SET_VOLUME: _one_of_them, NVIDIA_PICTURE: _some_level, WINDOWS_PICTURE: _some_level}


@callback
def register(hass: HomeAssistant) -> None:
    """Add the actions."""

    async def handle(call: ServiceCall) -> None:
        await _handle(hass, call)

    for name, fields in _FIELDS.items():
        schema: Any = cv.make_entity_service_schema(fields)
        if name in _CHECKS:
            schema = probatio.All(schema, _CHECKS[name])
        hass.services.async_register(DOMAIN, name, handle, schema=schema)


async def _handle(hass: HomeAssistant, call: ServiceCall) -> None:
    entries = hass.config_entries.async_loaded_entries(DOMAIN)
    if not entries:
        raise ServiceValidationError("Windowsill is not set up")
    hub: Hub = entries[0].runtime_data
    chosen = await _chosen(hass, hub, call)
    if not chosen:
        raise ServiceValidationError("Choose a PC that has Windowsill")
    if call.service == WAKE:
        for pc in chosen:
            await wake(hass, hub, pc)
        return
    asked, refused = [], []
    for pc, name in chosen.items():
        report, connection = hub.report(pc), hub.connections.get(pc)
        # (one that is off is passed over, as Home Assistant does with everything that is not available)
        if report is None or (report.background and call.service not in BACKGROUND_ACTIONS):
            continue
        try:
            requests = request(call.service, call.data, name, report)
            if call.service == SHOW_CAMERA and connection:
                requests = [(SHOW_CAMERA, {"id": _camera(connection, call.data["camera"], name)})]
        except ServiceValidationError as err:
            refused.append(err)
        else:
            asked.extend(hub.ask(pc, action, data) for action, data in requests)
    if not asked and refused:
        raise refused[0]
    for answer in await asyncio.gather(*asked, return_exceptions=True):
        if isinstance(answer, HomeAssistantError):
            raise answer
        if isinstance(answer, BaseException):
            raise HomeAssistantError("The PC did not answer") from answer


def _camera(connection: Connection, entity_id: str, name: str) -> str:
    if (ref := connection.camera(entity_id)) is None:
        raise ServiceValidationError(f"{entity_id} is not in a room that is shared with {name}")
    return ref


def request(
    service: str, data: Mapping[str, Any], name: str, report: Report
) -> list[tuple[str, dict[str, Any]]]:
    """Return what to ask a PC for."""
    needs = [_NEEDS.get(service, service), *(["force"] if data.get("force") else [])]
    for need in needs:
        if need not in report.can:
            raise ServiceValidationError(
                f'{name} does not allow that. Turn on "{SWITCHES[need]}" on the PC, in Windowsill under'
                " Settings > This PC"
            )
    if service == MEDIA:
        return [(MEDIA, {"key": data["command"]})]
    if service == SET_SOUND:
        return [("sound", {"use": use, "device": data["device"]}) for use in data["use"]]
    if service == PICTURE_PRESET:
        return [("picture", {key: data[key] for key in ("monitor", "way", "preset") if key in data})]
    if service in (*_WAY, RESET_PICTURE):
        asked = {key: data[key] for key in ("monitor", *WAYS["nvidia"]) if key in data}
        return [("picture", asked | ({"way": _WAY[service]} if service in _WAY else {"normal": True}))]
    if service == SET_VOLUME:
        if "level" in data:
            return [("volume", {"level": round(data["level"])})]
        if (now := report.facts.get("volume")) is None:
            raise ServiceValidationError(f"{name} does not tell how loud it is, so give the volume itself")
        return [("volume", {"level": max(0, min(100, round(now + data["change"])))})]
    if service in ("monitors", MUTE):
        fact = "muted" if service == MUTE else service
        on = data["state"] == "on"
        if data["state"] == "toggle":
            if (now := report.facts.get(fact)) is None:
                raise ServiceValidationError(f"{name} does not tell whether it is on, so choose on or off")
            on = not now
        return [(fact, {"on": on})]
    asked = {}
    if "warning" in data:
        # (whole minutes, and only nothing at all is at once)
        asked["warn"] = math.ceil(data["warning"].total_seconds() / 60)
    if "force" in data:
        asked["force"] = data["force"]
    return [(service, asked)]


async def _chosen(hass: HomeAssistant, hub: Hub, call: ServiceCall) -> dict[str, str]:
    """Return the PCs that were chosen, themselves or by something of them, with their names."""
    found = async_extract_referenced_entity_ids(hass, TargetSelection(call.data), primary_entities_only=False)
    entities = er.async_get(hass)
    by_device = {hub.device_id(pc.subentry_id): pc for pc in hub.pcs()}
    ids = {d for d in found.referenced_devices if d in by_device}
    for entity_id in found.referenced | found.indirectly_referenced:
        entry = entities.async_get(entity_id)
        if entry and entry.platform == DOMAIN and entry.device_id in by_device:
            ids.add(entry.device_id)
    if ids and call.context.user_id:
        user = await hass.auth.async_get_user(call.context.user_id)
        if user is None:
            raise UnknownUser(context=call.context)
        for device in ids:
            of_it = er.async_entries_for_device(entities, device)
            if not any(user.permissions.check_entity(e.entity_id, POLICY_CONTROL) for e in of_it):
                raise Unauthorized(context=call.context, permission=POLICY_CONTROL)
    return {
        by_device[d].subentry_id: name_of(by_device[d])
        for d in sorted(ids, key=lambda d: by_device[d].data[CONF_PC_ID])
    }
