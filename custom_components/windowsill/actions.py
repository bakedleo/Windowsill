"""What Home Assistant can do with a PC, as actions that take the whole PC as their target."""

import asyncio
from collections.abc import Mapping
from datetime import timedelta
import math
from typing import Any

from homeassistant.auth.permissions.const import POLICY_CONTROL
from homeassistant.core import HomeAssistant, ServiceCall, callback
from homeassistant.exceptions import HomeAssistantError, ServiceValidationError, Unauthorized, UnknownUser
from homeassistant.helpers import config_validation as cv, entity_registry as er
from homeassistant.helpers.target import TargetSelection, async_extract_referenced_entity_ids
import probatio

from .const import CONF_PC_ID, DOMAIN
from .hub import Hub
from .names import name_of
from .pc import Report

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
}
MUTE = "mute"
SET_VOLUME = "set_volume"
_NEEDS = {MUTE: "volume", SET_VOLUME: "volume"}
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
}


@callback
def register(hass: HomeAssistant) -> None:
    """Add the actions."""

    async def handle(call: ServiceCall) -> None:
        await _handle(hass, call)

    for name, fields in _FIELDS.items():
        schema: Any = cv.make_entity_service_schema(fields)
        if name == SET_VOLUME:
            schema = probatio.All(schema, _one_of_them)
        hass.services.async_register(DOMAIN, name, handle, schema=schema)


async def _handle(hass: HomeAssistant, call: ServiceCall) -> None:
    entries = hass.config_entries.async_loaded_entries(DOMAIN)
    if not entries:
        raise ServiceValidationError("Windowsill is not set up")
    hub: Hub = entries[0].runtime_data
    chosen = await _chosen(hass, hub, call)
    if not chosen:
        raise ServiceValidationError("Choose a PC that has Windowsill")
    asked, refused = [], []
    for pc, name in chosen.items():
        report, connection = hub.report(pc), hub.connections.get(pc)
        # (one that is off is passed over, as Home Assistant does with everything that is not available)
        if report is None or connection is None:
            continue
        try:
            action, data = request(call.service, call.data, name, report)
        except ServiceValidationError as err:
            refused.append(err)
        else:
            asked.append(connection.ask(action, data))
    if not asked and refused:
        raise refused[0]
    for answer in await asyncio.gather(*asked, return_exceptions=True):
        if isinstance(answer, HomeAssistantError):
            raise answer
        if isinstance(answer, BaseException):
            raise HomeAssistantError("The PC did not answer") from answer


def request(service: str, data: Mapping[str, Any], name: str, report: Report) -> tuple[str, dict[str, Any]]:
    """Return what to ask a PC for."""
    needs = [_NEEDS.get(service, service), *(["force"] if data.get("force") else [])]
    for need in needs:
        if need not in report.can:
            raise ServiceValidationError(
                f'{name} does not allow that. Turn on "{SWITCHES[need]}" on the PC, in Windowsill under'
                " Settings > This PC"
            )
    if service == SET_VOLUME:
        if "level" in data:
            return "volume", {"level": round(data["level"])}
        if (now := report.facts.get("volume")) is None:
            raise ServiceValidationError(f"{name} does not tell how loud it is, so give the volume itself")
        return "volume", {"level": max(0, min(100, round(now + data["change"])))}
    if service in ("monitors", MUTE):
        fact = "muted" if service == MUTE else service
        on = data["state"] == "on"
        if data["state"] == "toggle":
            if (now := report.facts.get(fact)) is None:
                raise ServiceValidationError(f"{name} does not tell whether it is on, so choose on or off")
            on = not now
        return fact, {"on": on}
    asked: dict[str, Any] = {}
    if "warning" in data:
        # (whole minutes, and only nothing at all is at once)
        asked["warn"] = math.ceil(data["warning"].total_seconds() / 60)
    if "force" in data:
        asked["force"] = data["force"]
    return service, asked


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
