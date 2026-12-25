"""The PC as a device: what it tells about itself, and the entities made of that.

The PC decides what it tells and what it lets Home Assistant do (Settings > This PC in the app).
Entities follow: they appear with the first value, and go when the PC no longer offers them.
"""

from collections.abc import Callable, Mapping
from dataclasses import dataclass, field
import re
from typing import Any

from homeassistant.config_entries import ConfigSubentry
from homeassistant.const import Platform
from homeassistant.core import HomeAssistant, callback
from homeassistant.helpers import entity_registry as er
from homeassistant.helpers.device_registry import DeviceInfo
from homeassistant.helpers.entity import Entity, EntityDescription
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback
from homeassistant.util import dt as dt_util

from .const import CONF_PC_ID, DOMAIN
from .hub import Hub, WindowsillConfigEntry
from .names import name_of

# What a PC can let Home Assistant do
ACTIONS = frozenset(
    {
        *("lock", "sleep", "shut_down", "restart", "hibernate", "sign_out"),
        *("monitors", "volume", "notify", "speak", "force"),
        *("sound", "media", "picture", "show_camera", "cancel", "wake"),
    }
)
# What the service of a PC can do while the app is not there
BACKGROUND_ACTIONS = frozenset({"sleep", "shut_down", "restart", "hibernate", "cancel", "force"})


@dataclass(frozen=True)
class Control:
    """A slider for the picture of a monitor."""

    monitor: str
    name: str
    way: str
    what: str


@dataclass(frozen=True)
class Report:
    """What a PC told last. A fact that is None is not known at the moment."""

    facts: Mapping[str, Any]
    can: frozenset[str]
    pictures: Mapping[str, Control] = field(default_factory=dict)
    # the lists of presets, one for each way of each monitor
    presets: Mapping[str, Control] = field(default_factory=dict)
    monitors: frozenset[str] = frozenset()
    # told by the service, which knows only a part of it
    background: bool = False

    def has(self, key: str) -> bool:
        """Return whether there is something to show or to press under a key at the moment."""
        if not self.background or key in self.can or self.facts.get(key) is not None:
            return True
        return key == "countdown" and "cancel" in self.can

    def waits(self, key: str) -> bool:
        """Return whether something is only away: a monitor that is off or unplugged comes back."""
        if "picture" not in self.can or not key.startswith("picture_"):
            return False
        return not any(key.startswith(f"picture_{monitor}_") for monitor in self.monitors)


def _flag(value: Any) -> bool | None:
    return value if isinstance(value, bool) else None


def _number(low: float, high: float) -> Callable[[Any], float | None]:
    def read(value: Any) -> float | None:
        good = isinstance(value, int | float) and not isinstance(value, bool) and low <= value <= high
        return value if good else None

    return read


def _text(value: Any) -> str | None:
    return value[:100] if isinstance(value, str) and value else None


def _time(value: Any) -> Any:
    when = dt_util.parse_datetime(value) if isinstance(value, str) else None
    return when if when and when.tzinfo else None


_PERCENT = _number(0, 100)
_FACTS: dict[str, Callable[[Any], Any]] = {
    "locked": _flag,
    "idle": _number(0, 10_000_000),
    "user": _text,
    "monitors": _flag,
    "full_screen": _flag,
    "cpu": _PERCENT,
    "gpu": _PERCENT,
    "memory": _PERCENT,
    "boot": _time,
    "battery": _PERCENT,
    "charging": _flag,
    "volume": _PERCENT,
    "muted": _flag,
}
DISK = "disk_"
# The sound devices that Windows tells apart, and the list each is chosen from
SOUND_USES = {
    "output": "outputs",
    "output_calls": "outputs",
    "input": "inputs",
    "input_calls": "inputs",
}
PICTURE = "picture_"
# How a picture can be set, with what. Windows has no vibrance.
WAYS = {
    "nvidia": ("brightness", "contrast", "gamma", "vibrance"),
    "windows": ("brightness", "contrast", "gamma"),
}
_GAMMA = _number(0.3, 2.8)
# Of a program in front, or something that plays, when there is none
NOTHING = "Nothing"
MAX_LISTED = 100
_ADAPTER = re.compile(r"(?:[0-9a-f]{2}:){5}[0-9a-f]{2}")
_MONITOR = re.compile(r"[a-z0-9_]{1,100}")
# What Home Assistant knows about a PC by itself
NOT_TOLD = {"connected", "timers", "wake"}


def _texts(value: Any) -> list[str]:
    texts = [_text(item) for item in value] if isinstance(value, list) else []
    return list(dict.fromkeys(text for text in texts if text))[:MAX_LISTED]


def _dict(value: Any) -> dict[str, Any]:
    return value if isinstance(value, dict) else {}


def _pictures(
    screens: Any,
) -> tuple[dict[str, Any], dict[str, Control], dict[str, Control], frozenset[str]]:
    """Return the values, the sliders, the lists of presets and the monitors.

    A slider is only for what the PC can follow: NVIDIA's may also be moved in its own Control Panel.
    """
    facts: dict[str, Any] = {}
    controls: dict[str, Control] = {}
    presets: dict[str, Control] = {}
    monitors = set()
    for screen in (screens if isinstance(screens, list) else [])[:16]:
        screen = _dict(screen)
        monitor, name = screen.get("id"), _text(screen.get("name"))
        if not isinstance(monitor, str) or not _MONITOR.fullmatch(monitor) or name is None:
            continue
        monitors.add(monitor)
        for way, settings in WAYS.items():
            levels = screen.get(way)
            if not isinstance(levels, dict):
                continue
            key = f"{PICTURE}{monitor}_{way}_preset"
            presets[key] = Control(monitor, name, way, "preset")
            # (none of them is set: that is known too)
            if (preset := _text(_dict(screen.get("presets")).get(way))) is not None:
                facts[key] = preset
            if way == "nvidia" and screen.get("followed") is not True:
                continue
            for what in settings:
                key = f"{PICTURE}{monitor}_{way}_{what}"
                facts[key] = (_GAMMA if what == "gamma" else _PERCENT)(levels.get(what))
                controls[key] = Control(monitor, name, way, what)
    return facts, controls, presets, frozenset(monitors)


def _more(told: dict[str, Any]) -> dict[str, Any]:
    """Read what consists of several values."""
    facts: dict[str, Any] = {}
    if "program" in told:
        facts["program"] = _text(told["program"]) or NOTHING
        facts["programs"] = _texts(told.get("programs"))
    if "media" in told:
        media = _dict(told["media"])
        facts["media"] = _text(media.get("title")) or NOTHING
        facts["media_artist"] = _text(media.get("artist"))
        facts["media_playing"] = media.get("playing") is True
    if isinstance(sound := told.get("sound"), dict):
        facts |= {key: _texts(sound.get(key)) for key in ("outputs", "inputs")}
        facts |= {key: _text(sound.get(key)) for key in SOUND_USES}
    if "presets" in told:
        facts |= {f"presets_{way}": _texts(_dict(told["presets"]).get(way)) for way in WAYS}
    if "adapters" in told:
        facts["adapters"] = [a for a in _texts(told["adapters"])[:8] if _ADAPTER.fullmatch(a)]
    countdown = _dict(told.get("countdown"))
    if (ends := _number(0, 2**33)(countdown.get("ends"))) is not None:
        facts["countdown"] = dt_util.utc_from_timestamp(ends)
        facts["countdown_action"] = _text(countdown.get("action"))
    return facts


def read_report(message: Mapping[str, Any], background: bool = False) -> Report:
    """Read a PC's message. What a newer app may tell beyond this is left out."""
    told, offers = message.get("facts"), message.get("can")
    told = told if isinstance(told, dict) else {}
    facts = {key: read(told[key]) for key, read in _FACTS.items() if key in told}
    disks = told.get("disks")
    for letter, free in (disks if isinstance(disks, dict) else {}).items():
        if len(letter) == 1 and "A" <= letter <= "Z":
            facts[DISK + letter.lower()] = _number(0, 10_000_000)(free)
    offered = {a for a in offers if isinstance(a, str)} if isinstance(offers, list) else set()
    can = (BACKGROUND_ACTIONS if background else ACTIONS) & offered
    pictures, controls, presets, monitors = _pictures(told.get("screens"))
    return Report(facts | _more(told) | pictures, can, controls, presets, monitors, background)


class PcEntity(Entity):
    """Something of a PC. Not available while the PC is not connected."""

    _attr_has_entity_name = True
    _attr_should_poll = False

    def __init__(self, hub: Hub, pc: ConfigSubentry, description: EntityDescription) -> None:
        """Belong to a PC."""
        self.entity_description = description
        self._hub = hub
        self._pc = pc.subentry_id
        pc_id = pc.data[CONF_PC_ID]
        self._attr_unique_id = f"{pc_id}_{description.key}"
        self._attr_device_info = DeviceInfo(
            identifiers={(DOMAIN, pc_id)}, name=name_of(pc), model="Windows PC"
        )

    @property
    def available(self) -> bool:
        """Whether the PC tells this at the moment."""
        report = self._hub.report(self._pc)
        return report is not None and report.has(self.entity_description.key)

    @property
    def fact(self) -> Any:
        """What the PC told."""
        report = self._hub.report(self._pc)
        return report.facts.get(self.entity_description.key) if report else None

    async def ask(self, action: str, **data: Any) -> None:
        """Have the PC do something."""
        await self._hub.ask(self._pc, action, data)

    async def async_added_to_hass(self) -> None:
        """Follow the PC."""
        self.async_on_remove(self._hub.listen(self.async_write_ha_state))


type Wanted = Callable[[Report], Mapping[str, EntityDescription]]
type Make = Callable[[Hub, ConfigSubentry, EntityDescription], PcEntity]


@callback
def follow_pcs(
    hass: HomeAssistant,
    entry: WindowsillConfigEntry,
    add: AddConfigEntryEntitiesCallback,
    platform: Platform,
    wanted: Wanted,
    make: Make,
) -> None:
    """Keep the entities of one platform in step with what the PCs offer."""
    hub = entry.runtime_data
    registry = er.async_get(hass)
    known: dict[str, set[str]] = {}
    looked_at: dict[str, tuple[frozenset[str], frozenset[str], bool]] = {}

    @callback
    def update() -> None:
        pcs = {pc.subentry_id: pc for pc in hub.pcs()}
        for gone in known.keys() - pcs.keys():
            del known[gone]
            looked_at.pop(gone, None)
        for sub, pc in pcs.items():
            if (report := hub.report(sub)) is None:
                continue
            offers = wanted(report)
            here = known.setdefault(sub, set())
            prefix = f"{pc.data[CONF_PC_ID]}_"
            ready = frozenset(k for k in offers if report.facts.get(k, True) is not None)
            now = (frozenset(offers), ready, report.background)
            if looked_at.get(sub) == now:
                continue
            looked_at[sub] = now
            # (the service offers less than the app: the rest is only away until somebody signs in)
            listed = [] if report.background else er.async_entries_for_config_entry(registry, entry.entry_id)
            for item in listed:
                if item.domain != platform or not item.unique_id.startswith(prefix):
                    continue
                key = item.unique_id.removeprefix(prefix)
                if key not in NOT_TOLD and key not in offers and not report.waits(key):
                    registry.async_remove(item.entity_id)
                    here.discard(key)
            # (without a first value there may never be one: a PC without a GPU to measure)
            new = [
                key
                for key in offers
                if key not in here
                and (key in ready or registry.async_get_entity_id(platform, DOMAIN, prefix + key))
            ]
            if new:
                here.update(new)
                add([make(hub, pc, offers[key]) for key in new], config_subentry_id=sub)

    entry.async_on_unload(hub.listen(update))
    update()
