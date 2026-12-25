"""Speakers that play together, as far as they are shared with a PC."""

from collections.abc import Mapping
import time
from typing import Any

from homeassistant.components.media_player import MediaPlayerEntityFeature
from homeassistant.const import ATTR_ENTITY_ID, ATTR_SUPPORTED_FEATURES, STATE_UNAVAILABLE
from homeassistant.core import HomeAssistant, callback
from homeassistant.helpers import entity_registry as er

from .kinds import BadCommand
from .sharing import SharedDevice

type Devices = Mapping[str, SharedDevice]


@callback
def _platform(hass: HomeAssistant, entity_id: str) -> str | None:
    """Return the integration of a speaker that can play with others."""
    state = hass.states.get(entity_id)
    if state is None or state.state == STATE_UNAVAILABLE:
        return None
    features = state.attributes.get(ATTR_SUPPORTED_FEATURES)
    if not isinstance(features, int) or not features & MediaPlayerEntityFeature.GROUPING:
        return None
    entry = er.async_get(hass).async_get(entity_id)
    return entry.platform if entry else None


@callback
def _members(hass: HomeAssistant, entity_id: str) -> list[str]:
    """Return who plays with a speaker, the leading one first. Empty when it plays alone."""
    state = hass.states.get(entity_id)
    members = state.attributes.get("group_members") if state else None
    if not isinstance(members, (list, tuple)) or entity_id not in members or len(members) < 2:
        return []
    return [str(m) for m in members]


@callback
def describe_group(hass: HomeAssistant, device: SharedDevice, devices: Devices) -> dict[str, Any]:
    """Return the speakers that can play with this one, and those that do."""
    if (platform := _platform(hass, device.entity_id)) is None:
        return {}
    others = [d for d in devices.values() if d.kind == device.kind and d.ref != device.ref]
    mates = [d for d in others if _platform(hass, d.entity_id) == platform]
    if not mates:
        return {}
    members = _members(hass, device.entity_id)
    return {"mates": [d.ref for d in mates], "group": [d.ref for d in mates if d.entity_id in members]}


@callback
def group_call(
    hass: HomeAssistant, device: SharedDevice, devices: Devices, data: Any
) -> tuple[str, dict[str, Any]]:
    """Return the service that lets another speaker play with this one, or no longer."""
    if not isinstance(data, dict) or set(data) != {"with", "on"} or type(on := data["on"]) is not bool:
        raise BadCommand("a speaker and on or off are needed")
    other = devices.get(ref) if isinstance(ref := data["with"], str) else None
    if other is None or other.ref not in describe_group(hass, device, devices).get("mates", ()):
        raise BadCommand("these cannot play together")
    if not on:
        return "unjoin", {ATTR_ENTITY_ID: other.entity_id}
    members = _members(hass, device.entity_id)
    leader = members[0] if members else device.entity_id
    if leader not in {d.entity_id for d in devices.values()}:
        raise BadCommand("the speaker that leads the group is not shared with this PC")
    join = [other.entity_id]
    # HEOS takes the list as the whole group, the others add to it
    if _platform(hass, leader) == "heos":
        join = [m for m in members if m not in (leader, other.entity_id)] + join
    return "join", {ATTR_ENTITY_ID: leader, "group_members": join}


def with_age(described: dict[str, Any]) -> dict[str, Any]:
    """Say how long ago the position in a song was right: the clock of the PC may be another."""
    if "position_at" not in described:
        return described
    age = max(0.0, time.time() - described["position_at"])
    return {**{k: v for k, v in described.items() if k != "position_at"}, "position_age": round(age, 1)}
