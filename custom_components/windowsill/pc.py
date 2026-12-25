"""The PC as a device: what it tells about itself, and the entities made of that.

The PC decides what it tells and what it lets Home Assistant do (Settings > This PC in the app).
Entities follow: they appear with the first value, and go when the PC no longer offers them.
"""

from collections.abc import Callable, Mapping
from dataclasses import dataclass
from typing import Any

from homeassistant.config_entries import ConfigSubentry
from homeassistant.const import Platform
from homeassistant.core import HomeAssistant, callback
from homeassistant.exceptions import HomeAssistantError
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
    }
)


@dataclass(frozen=True)
class Report:
    """What a PC told last. A fact that is None is not known at the moment."""

    facts: Mapping[str, Any]
    can: frozenset[str]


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
# What Home Assistant knows about a PC by itself
NOT_TOLD = {"connected", "timers"}


def read_report(message: Mapping[str, Any]) -> Report:
    """Read a PC's message. What a newer app may tell beyond this is left out."""
    told, can = message.get("facts"), message.get("can")
    told = told if isinstance(told, dict) else {}
    facts = {key: read(told[key]) for key, read in _FACTS.items() if key in told}
    disks = told.get("disks")
    for letter, free in (disks if isinstance(disks, dict) else {}).items():
        if len(letter) == 1 and "A" <= letter <= "Z":
            facts[DISK + letter.lower()] = _number(0, 10_000_000)(free)
    offered = {a for a in can if isinstance(a, str)} if isinstance(can, list) else set()
    return Report(facts, ACTIONS & offered)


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
        """Whether the PC tells anything at the moment."""
        return self._hub.report(self._pc) is not None

    @property
    def fact(self) -> Any:
        """What the PC told."""
        report = self._hub.report(self._pc)
        return report.facts.get(self.entity_description.key) if report else None

    async def ask(self, action: str, **data: Any) -> None:
        """Have the PC do something."""
        if (connection := self._hub.connections.get(self._pc)) is None:
            raise HomeAssistantError("The PC is not connected")
        await connection.ask(action, data)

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
    looked_at: dict[str, tuple[frozenset[str], frozenset[str]]] = {}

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
            now = (frozenset(offers), ready)
            if looked_at.get(sub) == now:
                continue
            looked_at[sub] = now
            for item in er.async_entries_for_config_entry(registry, entry.entry_id):
                if item.domain != platform or not item.unique_id.startswith(prefix):
                    continue
                key = item.unique_id.removeprefix(prefix)
                if key not in NOT_TOLD and key not in offers:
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
