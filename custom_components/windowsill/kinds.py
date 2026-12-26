"""What a PC may see of, and do with, each kind of device.

Everything a PC learns about a device passes through `describe`, and everything it asks for passes
through `service_call`. Both work from fixed lists, so nothing else gets out or in.
"""

from collections.abc import Callable, Mapping
from dataclasses import dataclass
from datetime import datetime
import hashlib
import math
import re
from typing import Any

from homeassistant.components.climate import ClimateEntityFeature
from homeassistant.components.cover import CoverEntityFeature
from homeassistant.components.fan import FanEntityFeature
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
from homeassistant.components.media_player import MediaPlayerEntityFeature
from homeassistant.components.sensor import async_rounded_state
from homeassistant.components.vacuum import VacuumEntityFeature
from homeassistant.const import (
    ATTR_DEVICE_CLASS,
    ATTR_ENTITY_PICTURE,
    ATTR_ICON,
    ATTR_SUPPORTED_FEATURES,
    ATTR_TEMPERATURE,
    ATTR_UNIT_OF_MEASUREMENT,
    SERVICE_TURN_OFF,
    SERVICE_TURN_ON,
    STATE_ON,
    STATE_UNAVAILABLE,
    STATE_UNKNOWN,
)
from homeassistant.core import HomeAssistant, State
from homeassistant.util import dt as dt_util

from .words import icon_of, text_of

COLOR_MODES = {"hs", "rgb", "rgbw", "rgbww", "xy"}
HEX_COLOR = re.compile(r"#[0-9a-fA-F]{6}")
# (the app has only the icons Home Assistant comes with)
ICON = re.compile(r"mdi:[a-z0-9-]{1,60}")
# A media player that is on, as "All off" sees it.
MEDIA_ON = {"on", "playing", "buffering"}
MEDIA_IDLE = {"off", "standby"}
MAX_TEXT = 255
MAX_MODES = 200


class BadCommand(Exception):
    """A PC asked for something it cannot have."""


type ServiceCall = tuple[str, dict[str, Any]]


@dataclass(frozen=True)
class Kind:
    """How one kind of device is shown and controlled."""

    label: str
    describe: Callable[[HomeAssistant, State], dict[str, Any]]
    actions: Mapping[str, Callable[[State, dict[str, Any]], ServiceCall]]
    # Ticked beforehand when a room is set up.
    suggested: bool = False
    # How "All off" ends it, for a device whose description says "on". Without this a description never has "on".
    off: Callable[[State], str | None] | None = None
    # Home Assistant's own icon for the state is sent along. (The app draws the other kinds itself.)
    icons: bool = True


def _whole(data: dict[str, Any], name: str, low: int, high: int) -> int:
    value = data[name]
    if type(value) is not int or not low <= value <= high:
        raise BadCommand(f"{name} must be a whole number from {low} to {high}")
    return value


def _only(data: dict[str, Any], *names: str) -> None:
    if extra := set(data) - set(names):
        raise BadCommand(f"not allowed here: {', '.join(sorted(extra))}")


def _number(data: dict[str, Any], name: str) -> float:
    value = data[name]
    if type(value) not in (int, float) or not math.isfinite(value) or abs(value) > 1e9:
        raise BadCommand(f"{name} must be a number")
    return value


def _need(data: dict[str, Any], *names: str) -> None:
    """Exactly these, no more and no fewer."""
    _only(data, *names)
    if missing := set(names) - set(data):
        raise BadCommand(f"missing: {', '.join(sorted(missing))}")


def _features(state: State) -> int:
    return int(state.attributes.get(ATTR_SUPPORTED_FEATURES) or 0)


def _plain(service: str) -> Callable[[State, dict[str, Any]], ServiceCall]:
    """Return an action that takes no data."""

    def action(state: State, data: dict[str, Any]) -> ServiceCall:
        _only(data)
        return service, {}

    return action


def _level(
    service: str, name: str, low: int = 0, scale: float = 1
) -> Callable[[State, dict[str, Any]], ServiceCall]:
    """Return an action that takes a level in percent."""

    def action(state: State, data: dict[str, Any]) -> ServiceCall:
        _need(data, "level")
        return service, {name: _whole(data, "level", low, 100) * scale}

    return action


def _mode(service: str, name: str, listed: str) -> Callable[[State, dict[str, Any]], ServiceCall]:
    """Return an action that picks one of the modes in the attribute `listed`."""

    def action(state: State, data: dict[str, Any]) -> ServiceCall:
        _need(data, "mode")
        mode = data["mode"]
        if not isinstance(mode, str) or mode not in [str(m) for m in state.attributes.get(listed) or ()]:
            raise BadCommand("there is no such mode")
        return service, {name: mode}

    return action


def _light_on(state: State, data: dict[str, Any]) -> ServiceCall:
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


def _climate_target(state: State, data: dict[str, Any]) -> ServiceCall:
    if "target" in data:
        _need(data, "target")
        return "set_temperature", {ATTR_TEMPERATURE: _number(data, "target")}
    _need(data, "low", "high")
    low, high = _number(data, "low"), _number(data, "high")
    if low > high:
        raise BadCommand("low must not be above high")
    return "set_temperature", {"target_temp_low": low, "target_temp_high": high}


def _humidity(state: State, data: dict[str, Any]) -> ServiceCall:
    _need(data, "target")
    return "set_humidity", {"humidity": round(_number(data, "target"))}


def _set_value(state: State, data: dict[str, Any]) -> ServiceCall:
    _need(data, "target")
    return "set_value", {"value": _number(data, "target")}


def _mute(state: State, data: dict[str, Any]) -> ServiceCall:
    _need(data, "on")
    if not isinstance(data["on"], bool):
        raise BadCommand("on must be true or false")
    return "volume_mute", {"is_volume_muted": data["on"]}


# ---------------------------------------------------------------- what is told


def _percent(value: Any) -> int | None:
    return round(value) if isinstance(value, (int, float)) and math.isfinite(value) else None


def _some(**values: Any) -> dict[str, Any]:
    """Leave out what is not known."""
    return {k: v for k, v in values.items() if v is not None}


def _modes(
    hass: HomeAssistant,
    state: State,
    listed: str,
    now: Any,
    attribute: str | None,
    names: tuple[str, str] = ("modes", "mode"),
) -> dict[str, Any]:
    """Describe a choice: the modes with their names, and the one chosen. `names`: what the two are called."""
    modes = [str(m) for m in state.attributes.get(listed) or ()][:MAX_MODES]
    if not modes:
        return {}
    return {
        names[0]: [{"id": m, "name": text_of(hass, state, m, attribute)[:MAX_TEXT]} for m in modes],
        **_some(**{names[1]: None if now is None else str(now)}),
    }


def _can(state: State, **flags: int) -> list[str]:
    """Return the names of what a device supports."""
    features = _features(state)
    return [name for name, flag in flags.items() if features & flag]


def _describe_onoff(hass: HomeAssistant, state: State) -> dict[str, Any]:
    return {"on": state.state == STATE_ON}


def _describe_light(hass: HomeAssistant, state: State) -> dict[str, Any]:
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


def _describe_fan(hass: HomeAssistant, state: State) -> dict[str, Any]:
    attrs = state.attributes
    out: dict[str, Any] = {"on": state.state == STATE_ON}
    if _features(state) & FanEntityFeature.SET_SPEED:
        out |= {"can": ["level"], **_some(level=_percent(attrs.get("percentage")))}
        if isinstance(step := attrs.get("percentage_step"), (int, float)) and step > 0:
            out["steps"] = max(1, round(100 / step))
    if _features(state) & FanEntityFeature.PRESET_MODE:
        out |= _modes(hass, state, "preset_modes", attrs.get("preset_mode"), "preset_mode")
    return out


def _describe_climate(hass: HomeAssistant, state: State) -> dict[str, Any]:
    attrs = state.attributes
    action = attrs.get("hvac_action")
    out = {
        "state": state.state,
        "text": text_of(hass, state, str(action), "hvac_action") if action else text_of(hass, state),
        "unit": hass.config.units.temperature_unit,
        **_some(
            current=attrs.get("current_temperature"),
            min=attrs.get("min_temp"),
            max=attrs.get("max_temp"),
            step=attrs.get("target_temp_step"),
            action=str(action) if action else None,
        ),
        **_modes(hass, state, "hvac_modes", state.state, None),
    }
    # (which of the two there is depends on the mode it is in)
    if _features(state) & ClimateEntityFeature.TARGET_TEMPERATURE:
        out |= _some(target=attrs.get(ATTR_TEMPERATURE))
    if _features(state) & ClimateEntityFeature.TARGET_TEMPERATURE_RANGE:
        out |= _some(low=attrs.get("target_temp_low"), high=attrs.get("target_temp_high"))
    if _features(state) & ClimateEntityFeature.FAN_MODE:
        out |= _modes(hass, state, "fan_modes", attrs.get("fan_mode"), "fan_mode", ("fans", "fan"))
    if _features(state) & ClimateEntityFeature.PRESET_MODE:
        out |= _modes(
            hass, state, "preset_modes", attrs.get("preset_mode"), "preset_mode", ("presets", "preset")
        )
    return out


def _describe_humidifier(hass: HomeAssistant, state: State) -> dict[str, Any]:
    attrs = state.attributes
    return {
        "on": state.state == STATE_ON,
        "unit": "%",
        "step": 5,
        **_some(
            target=attrs.get("humidity"),
            current=attrs.get("current_humidity"),
            min=attrs.get("min_humidity"),
            max=attrs.get("max_humidity"),
        ),
        **_modes(hass, state, "available_modes", attrs.get("mode"), "mode"),
    }


def _describe_media(hass: HomeAssistant, state: State) -> dict[str, Any]:
    attrs = state.attributes
    F = MediaPlayerEntityFeature
    out: dict[str, Any] = {
        "on": state.state in MEDIA_ON,
        "state": state.state,
        "text": text_of(hass, state),
        "can": _can(
            state,
            turn_on=F.TURN_ON,
            turn_off=F.TURN_OFF,
            play=F.PLAY,
            pause=F.PAUSE,
            stop=F.STOP,
            next=F.NEXT_TRACK,
            previous=F.PREVIOUS_TRACK,
            level=F.VOLUME_SET,
            mute=F.VOLUME_MUTE,
        ),
    }
    if state.state in MEDIA_IDLE:
        return out
    out |= _some(muted=attrs.get("is_volume_muted"))
    if isinstance(volume := attrs.get("volume_level"), (int, float)):
        out["level"] = min(100, max(0, round(volume * 100)))
    title = attrs.get("media_title") or attrs.get("app_name")
    by = attrs.get("media_artist") or attrs.get("media_series_title")
    if title:
        out["title"] = " - ".join(str(t) for t in (by, title) if t)[:MAX_TEXT]
        out["song"] = str(title)[:MAX_TEXT]
        out |= _some(by=str(by)[:MAX_TEXT] if by else None)
        length, position = attrs.get("media_duration"), attrs.get("media_position")
        at = attrs.get("media_position_updated_at")
        if (
            all(type(v) in (int, float) for v in (length, position))
            and length > 0
            and isinstance(at, datetime)
        ):
            out |= {"length": round(length), "position": round(position), "position_at": at.timestamp()}
    # its address holds a key to Home Assistant, so the PC gets only a mark that changes with it
    if picture := attrs.get(ATTR_ENTITY_PICTURE):
        out["picture"] = hashlib.sha256(str(picture).encode()).hexdigest()[:16]
    if _features(state) & F.SELECT_SOURCE:
        out |= _modes(hass, state, "source_list", attrs.get("source"), "source")
    return out


def _tilts(state: State) -> bool:
    F = CoverEntityFeature
    return bool(_features(state) & (F.OPEN_TILT | F.CLOSE_TILT | F.SET_TILT_POSITION))


def _only_tilts(state: State) -> bool:
    """Return whether all a cover does is turn its slats: it does not go up and down."""
    F = CoverEntityFeature
    return _tilts(state) and not _features(state) & (F.OPEN | F.CLOSE | F.SET_POSITION)


def _tilt_open(state: State) -> int | None:
    """Return where the slats let the light in, if the cover says so."""
    at = state.attributes.get("open_tilt_position")
    return at if type(at) is int and 0 <= at <= 100 else None


def _tilt_closed(state: State) -> list[int]:
    """Return where the slats are closed, if the cover says so. Some close both ways."""
    at = state.attributes.get("closed_tilt_positions")
    return (
        sorted({p for p in at if type(p) is int and 0 <= p <= 100}) if isinstance(at, (list, tuple)) else []
    )


def _describe_tilt(state: State) -> dict[str, Any]:
    at = _tilt_open(state)
    return {
        "open": 100 if at is None else at,
        "closed": _tilt_closed(state) or [0],
        "set": bool(_features(state) & CoverEntityFeature.SET_TILT_POSITION),
        **_some(now=_percent(state.attributes.get("current_tilt_position"))),
    }


def _describe_a_cover(hass: HomeAssistant, state: State) -> dict[str, Any]:
    F = CoverEntityFeature
    if not _tilts(state):
        return _describe_cover(hass, state)
    tilt = _describe_tilt(state)
    if not _only_tilts(state):
        return _describe_cover(hass, state) | {"tilt": tilt}
    value = state.state
    if value == STATE_UNKNOWN and (now := tilt.get("now")) is not None:
        # (many of these only say how far they are tilted)
        value = "closed" if min(abs(now - c) for c in tilt["closed"]) <= 2 else "open"
    out = {
        "can": _can(state, open=F.OPEN_TILT, close=F.CLOSE_TILT, stop=F.STOP_TILT, level=F.SET_TILT_POSITION),
        **_some(level=tilt.get("now")),
        "tilt": tilt | {"only": True},
    }
    return out if value == STATE_UNKNOWN else out | {"state": value, "text": text_of(hass, state, value)}


def _tilt_to(state: State, level: int) -> ServiceCall:
    tilt = _describe_tilt(state)
    if tilt["set"]:
        return "set_cover_tilt_position", {"tilt_position": level}
    if level == tilt["open"]:
        return "open_cover_tilt", {}
    if level in tilt["closed"]:
        return "close_cover_tilt", {}
    raise BadCommand("this cover only opens and closes")


def _set_tilt(state: State, data: dict[str, Any]) -> ServiceCall:
    _need(data, "level")
    if not _tilts(state):
        raise BadCommand("this cover does not tilt")
    return _tilt_to(state, _whole(data, "level", 0, 100))


def _cover_level(state: State, data: dict[str, Any]) -> ServiceCall:
    if _only_tilts(state):
        return _set_tilt(state, data)
    return _level("set_cover_position", "position")(state, data)


def _cover_open(state: State, data: dict[str, Any]) -> ServiceCall:
    _only(data)
    if not _only_tilts(state):
        return "open_cover", {}
    if (at := _tilt_open(state)) is not None:
        return _tilt_to(state, at)
    return "open_cover_tilt", {}


def _cover_close(state: State, data: dict[str, Any]) -> ServiceCall:
    _only(data)
    if not _only_tilts(state):
        return "close_cover", {}
    if closed := _tilt_closed(state):
        # the shorter way, if it closes both ways
        now = _percent(state.attributes.get("current_tilt_position")) or 0
        return _tilt_to(state, min(closed, key=lambda c: abs(c - now)))
    return "close_cover_tilt", {}


def _cover_stop(state: State, data: dict[str, Any]) -> ServiceCall:
    _only(data)
    return "stop_cover_tilt" if _only_tilts(state) else "stop_cover", {}


def _describe_cover(hass: HomeAssistant, state: State) -> dict[str, Any]:
    F = CoverEntityFeature
    return {
        "state": state.state,
        "text": text_of(hass, state),
        # (valves have the same numbers)
        "can": _can(state, open=F.OPEN, close=F.CLOSE, stop=F.STOP, level=F.SET_POSITION),
        **_some(level=_percent(state.attributes.get("current_position"))),
    }


def _describe_vacuum(hass: HomeAssistant, state: State) -> dict[str, Any]:
    F = VacuumEntityFeature
    return {
        "state": state.state,
        "text": text_of(hass, state),
        "can": _can(state, start=F.START, pause=F.PAUSE, stop=F.STOP, dock=F.RETURN_HOME),
    }


def _describe_state(hass: HomeAssistant, state: State) -> dict[str, Any]:
    return {"state": state.state, "text": text_of(hass, state)}


def _describe_event(hass: HomeAssistant, state: State) -> dict[str, Any]:
    # (its state is when it last happened)
    return {"state": state.state, "text": str(state.attributes.get("event_type") or "")[:MAX_TEXT]}


def when(state: State | None) -> float | None:
    """Return when something like a doorbell last rang."""
    at = dt_util.parse_datetime(state.state) if state else None
    return at.timestamp() if at else None


def _describe_run(hass: HomeAssistant, state: State) -> dict[str, Any]:
    # (their state is when they last ran, or whether they are running: no business of a PC)
    return {}


def _describe_sensor(hass: HomeAssistant, state: State) -> dict[str, Any]:
    text = text_of(hass, state)
    if text == state.state:
        text = async_rounded_state(hass, state.entity_id, state)
    return {"text": text[:MAX_TEXT], **_some(unit=state.attributes.get(ATTR_UNIT_OF_MEASUREMENT))}


def _describe_weather(hass: HomeAssistant, state: State) -> dict[str, Any]:
    attrs = state.attributes
    return {
        "state": state.state,
        "text": text_of(hass, state),
        **_some(
            current=attrs.get("temperature"),
            unit=attrs.get("temperature_unit"),
            humidity=_percent(attrs.get("humidity")),
            wind=attrs.get("wind_speed"),
            wind_unit=attrs.get("wind_speed_unit"),
        ),
    }


def _describe_select(hass: HomeAssistant, state: State) -> dict[str, Any]:
    return _modes(hass, state, "options", state.state, None)


def _describe_number(hass: HomeAssistant, state: State) -> dict[str, Any]:
    attrs = state.attributes
    try:
        target = float(state.state)
    except ValueError:
        return {}
    return _some(
        target=target,
        min=attrs.get("min"),
        max=attrs.get("max"),
        step=attrs.get("step"),
        unit=attrs.get(ATTR_UNIT_OF_MEASUREMENT),
    )


def _turn_off(state: State) -> str:
    return SERVICE_TURN_OFF


def _media_off(state: State) -> str | None:
    """Off where it can be, else silent."""
    F = MediaPlayerEntityFeature
    for flag, service in ((F.TURN_OFF, SERVICE_TURN_OFF), (F.PAUSE, "media_pause"), (F.STOP, "media_stop")):
        if _features(state) & flag:
            return service
    return None


_ONOFF = {"turn_on": _plain(SERVICE_TURN_ON), "turn_off": _plain(SERVICE_TURN_OFF)}
_SELECT = {"set_mode": _mode("select_option", "option", "options")}

# In the order of a room's panel.
KINDS: dict[str, Kind] = {
    "light": Kind(
        label="Light",
        describe=_describe_light,
        actions={"turn_on": _light_on, "turn_off": _plain(SERVICE_TURN_OFF)},
        suggested=True,
        off=_turn_off,
        icons=False,
    ),
    "fan": Kind(
        label="Fan",
        describe=_describe_fan,
        actions={
            **_ONOFF,
            "set_level": _level("set_percentage", "percentage"),
            "set_mode": _mode("set_preset_mode", "preset_mode", "preset_modes"),
        },
        suggested=True,
        off=_turn_off,
    ),
    "switch": Kind("Switch", _describe_onoff, _ONOFF, off=_turn_off, icons=False),
    "input_boolean": Kind("Toggle", _describe_onoff, _ONOFF, off=_turn_off, icons=False),
    "climate": Kind(
        label="Climate",
        describe=_describe_climate,
        actions={
            "set_target": _climate_target,
            "set_mode": _mode("set_hvac_mode", "hvac_mode", "hvac_modes"),
            "set_fan": _mode("set_fan_mode", "fan_mode", "fan_modes"),
            "set_preset": _mode("set_preset_mode", "preset_mode", "preset_modes"),
        },
        suggested=True,
    ),
    "humidifier": Kind(
        label="Humidifier",
        describe=_describe_humidifier,
        actions={**_ONOFF, "set_target": _humidity, "set_mode": _mode("set_mode", "mode", "available_modes")},
        suggested=True,
        off=_turn_off,
    ),
    "media_player": Kind(
        label="Media player",
        describe=_describe_media,
        actions={
            **_ONOFF,
            "play": _plain("media_play"),
            "pause": _plain("media_pause"),
            "stop": _plain("media_stop"),
            "next": _plain("media_next_track"),
            "previous": _plain("media_previous_track"),
            "set_level": _level("volume_set", "volume_level", scale=0.01),
            "mute": _mute,
            "set_mode": _mode("select_source", "source", "source_list"),
        },
        suggested=True,
        off=_media_off,
    ),
    "cover": Kind(
        label="Cover",
        describe=_describe_a_cover,
        actions={
            "open": _cover_open,
            "close": _cover_close,
            "stop": _cover_stop,
            "set_level": _cover_level,
            "set_tilt": _set_tilt,
        },
        suggested=True,
    ),
    "valve": Kind(
        label="Valve",
        describe=_describe_cover,
        actions={
            "open": _plain("open_valve"),
            "close": _plain("close_valve"),
            "stop": _plain("stop_valve"),
            "set_level": _level("set_valve_position", "position"),
        },
    ),
    "lock": Kind(
        label="Lock",
        describe=_describe_state,
        actions={"lock": _plain("lock"), "unlock": _plain("unlock")},
        suggested=True,
    ),
    "vacuum": Kind(
        label="Vacuum",
        describe=_describe_vacuum,
        actions={
            "start": _plain("start"),
            "pause": _plain("pause"),
            "stop": _plain("stop"),
            "dock": _plain("return_to_base"),
        },
        suggested=True,
    ),
    "select": Kind("Choice", _describe_select, _SELECT),
    "input_select": Kind("Choice", _describe_select, _SELECT),
    "number": Kind("Number", _describe_number, {"set_target": _set_value}),
    "input_number": Kind("Number", _describe_number, {"set_target": _set_value}),
    "scene": Kind("Scene", _describe_run, {"run": _plain(SERVICE_TURN_ON)}, suggested=True),
    "script": Kind("Script", _describe_run, {"run": _plain(SERVICE_TURN_ON)}),
    "button": Kind("Button", _describe_run, {"run": _plain("press")}),
    "input_button": Kind("Button", _describe_run, {"run": _plain("press")}),
    "sensor": Kind("Sensor", _describe_sensor, {}),
    "binary_sensor": Kind("Sensor", _describe_state, {}),
    # (a doorbell in many homes)
    "event": Kind("Event", _describe_event, {}),
    "camera": Kind("Camera", _describe_state, {}),
    "weather": Kind("Weather", _describe_weather, {}),
}
# Readings worth a place in a panel without being asked for.
SUGGESTED_CLASSES = {("sensor", "temperature"), ("sensor", "humidity")}


def kind_of(entity_id: str) -> str | None:
    """Return the kind of an entity, or None when Windowsill does not handle it."""
    domain = entity_id.partition(".")[0]
    return domain if domain in KINDS else None


def describe(hass: HomeAssistant, kind: str, name: str, state: State | None) -> dict[str, Any]:
    """Return what a PC may know about a device right now."""
    out: dict[str, Any] = {"kind": kind, "name": name, "available": False}
    if state is None:
        return out
    icon = state.attributes.get(ATTR_ICON) or (icon_of(hass, state) if KINDS[kind].icons else None)
    if ICON.fullmatch(str(icon)):
        out["icon"] = icon
    if KINDS[kind].icons and isinstance(of := state.attributes.get(ATTR_DEVICE_CLASS), str):
        out["class"] = of
    if state.state == STATE_UNAVAILABLE:
        return out
    out["available"] = True
    if state.state != STATE_UNKNOWN or kind == "cover" and _only_tilts(state):
        out.update(KINDS[kind].describe(hass, state))
    elif kind in ("select", "input_select"):
        # nothing chosen yet, but there is a choice
        out.update(_modes(hass, state, "options", None, None))
    return out


def service_call(kind: str, state: State | None, action: Any, data: Any) -> ServiceCall:
    """Turn a PC's request into a service and its data, or refuse it."""
    if not isinstance(action, str) or action not in KINDS[kind].actions:
        raise BadCommand("this device cannot do that")
    if not isinstance(data, dict):
        raise BadCommand("data must be an object")
    if state is None:
        raise BadCommand("this device is not there right now")
    return KINDS[kind].actions[action](state, data)
