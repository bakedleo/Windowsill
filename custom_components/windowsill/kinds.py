"""What a PC may see of, and do with, each kind of device.

Everything a PC learns about a device passes through `describe`, and everything it asks for passes
through `service_call`. Both work from fixed lists, so nothing else gets out or in.
"""

from collections.abc import Callable, Mapping
from dataclasses import dataclass
import re
from typing import Any

from homeassistant.components.light import (
    ATTR_BRIGHTNESS,
    ATTR_BRIGHTNESS_PCT,
    ATTR_COLOR_MODE,
    ATTR_COLOR_TEMP_KELVIN,
    ATTR_MAX_COLOR_TEMP_KELVIN,
    ATTR_MIN_COLOR_TEMP_KELVIN,
    ATTR_RGB_COLOR,
    ATTR_SUPPORTED_COLOR_MODES,
)
from homeassistant.const import (
    ATTR_ICON,
    SERVICE_TURN_OFF,
    SERVICE_TURN_ON,
    STATE_ON,
    STATE_UNAVAILABLE,
    STATE_UNKNOWN,
)
from homeassistant.core import State

COLOR_MODES = {"hs", "rgb", "rgbw", "rgbww", "xy"}
HEX_COLOR = re.compile(r"#[0-9a-fA-F]{6}")
# (the app has only the icons Home Assistant comes with)
ICON = re.compile(r"mdi:[a-z0-9-]{1,60}")


class BadCommand(Exception):
    """A PC asked for something it cannot have."""


type ServiceCall = tuple[str, dict[str, Any]]


@dataclass(frozen=True)
class Kind:
    """How one kind of device is shown and controlled."""

    label: str
    describe: Callable[[State], dict[str, Any]]
    actions: Mapping[str, Callable[[dict[str, Any]], ServiceCall]]
    # Ticked beforehand when a room is set up.
    suggested: bool = False
    # Part of "All off".
    turns_off: bool = False


def _whole(data: dict[str, Any], name: str, low: int, high: int) -> int:
    value = data[name]
    if type(value) is not int or not low <= value <= high:
        raise BadCommand(f"{name} must be a whole number from {low} to {high}")
    return value


def _only(data: dict[str, Any], *names: str) -> None:
    if extra := set(data) - set(names):
        raise BadCommand(f"not allowed here: {', '.join(sorted(extra))}")


def _off(data: dict[str, Any]) -> ServiceCall:
    _only(data)
    return SERVICE_TURN_OFF, {}


def _on(data: dict[str, Any]) -> ServiceCall:
    _only(data)
    return SERVICE_TURN_ON, {}


def _light_on(data: dict[str, Any]) -> ServiceCall:
    _only(data, "brightness", "color", "kelvin")
    if "color" in data and "kelvin" in data:
        raise BadCommand("a light has either a color or a color temperature")
    out: dict[str, Any] = {}
    if "brightness" in data:
        out[ATTR_BRIGHTNESS_PCT] = _whole(data, "brightness", 1, 100)
    if "kelvin" in data:
        out[ATTR_COLOR_TEMP_KELVIN] = _whole(data, "kelvin", 1000, 12000)
    if "color" in data:
        color = data["color"]
        if not isinstance(color, str) or not HEX_COLOR.fullmatch(color):
            raise BadCommand("color must look like #ffb454")
        out[ATTR_RGB_COLOR] = list(bytes.fromhex(color[1:]))
    return SERVICE_TURN_ON, out


def _describe_onoff(state: State) -> dict[str, Any]:
    return {"on": state.state == STATE_ON}


def _describe_light(state: State) -> dict[str, Any]:
    attrs = state.attributes
    modes = {str(m) for m in attrs.get(ATTR_SUPPORTED_COLOR_MODES) or ()}
    out: dict[str, Any] = {
        "on": state.state == STATE_ON,
        "can_dim": bool(modes - {"onoff", "unknown"}),
        "can_color": bool(modes & COLOR_MODES),
        "can_temp": "color_temp" in modes,
    }
    if out["can_temp"]:
        out["min_kelvin"] = attrs.get(ATTR_MIN_COLOR_TEMP_KELVIN)
        out["max_kelvin"] = attrs.get(ATTR_MAX_COLOR_TEMP_KELVIN)
    if (level := attrs.get(ATTR_BRIGHTNESS)) is not None:
        out["brightness"] = max(1, round(level * 100 / 255))
    if rgb := attrs.get(ATTR_RGB_COLOR):
        out["color"] = "#{:02x}{:02x}{:02x}".format(*(int(c) for c in rgb[:3]))
    if attrs.get(ATTR_COLOR_MODE) == "color_temp":
        out["kelvin"] = attrs.get(ATTR_COLOR_TEMP_KELVIN)
    return out


_ONOFF = {"turn_on": _on, "turn_off": _off}

KINDS: dict[str, Kind] = {
    "light": Kind(
        label="Light",
        describe=_describe_light,
        actions={"turn_on": _light_on, "turn_off": _off},
        suggested=True,
        turns_off=True,
    ),
    "switch": Kind("Switch", _describe_onoff, _ONOFF, turns_off=True),
    "input_boolean": Kind("Toggle", _describe_onoff, _ONOFF, turns_off=True),
}


def kind_of(entity_id: str) -> str | None:
    """Return the kind of an entity, or None when Windowsill does not handle it."""
    domain = entity_id.partition(".")[0]
    return domain if domain in KINDS else None


def describe(kind: str, name: str, state: State | None) -> dict[str, Any]:
    """Return what a PC may know about a device right now."""
    out: dict[str, Any] = {"kind": kind, "name": name, "available": False}
    if state is None:
        return out
    if ICON.fullmatch(icon := str(state.attributes.get(ATTR_ICON))):
        out["icon"] = icon
    if state.state == STATE_UNAVAILABLE:
        return out
    out["available"] = True
    if state.state != STATE_UNKNOWN:
        out.update(KINDS[kind].describe(state))
    return out


def service_call(kind: str, action: Any, data: Any) -> ServiceCall:
    """Turn a PC's request into a service and its data, or refuse it."""
    if not isinstance(action, str) or action not in KINDS[kind].actions:
        raise BadCommand("this device cannot do that")
    if not isinstance(data, dict):
        raise BadCommand("data must be an object")
    return KINDS[kind].actions[action](data)
