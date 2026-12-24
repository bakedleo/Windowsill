"""Which rooms and devices each PC gets. This is the only place that decides it."""

from collections.abc import Iterable
from dataclasses import dataclass

from homeassistant.config_entries import ConfigEntry
from homeassistant.core import HomeAssistant, callback
from homeassistant.helpers import entity_registry as er

from .const import CONF_DEVICES, CONF_ICON, CONF_PCS, CONF_POSITION, SUBENTRY_ROOM
from .kinds import KINDS, kind_of


@dataclass(frozen=True)
class SharedDevice:
    """A device in a shared room."""

    ref: str
    entity_id: str
    kind: str


@dataclass(frozen=True)
class SharedRoom:
    """A room a PC may show."""

    room_id: str
    name: str
    icon: str | None
    devices: tuple[SharedDevice, ...]


@callback
def device_ref(registry: er.EntityRegistry, entity_id: str) -> str:
    """Return what is stored for a device.

    The registry id where there is one: it follows the entity when it is renamed, and does not pass
    on to another entity that takes the old name.
    """
    entry = registry.async_get(entity_id)
    return entry.id if entry else entity_id


@callback
def resolve(registry: er.EntityRegistry, ref: str) -> SharedDevice | None:
    """Return the device behind a stored reference, if it is there and of a known kind."""
    entity_id = er.async_resolve_entity_id(registry, ref)
    if entity_id is None or (kind := kind_of(entity_id)) is None:
        return None
    return SharedDevice(ref, entity_id, kind)


@callback
def rooms_for(hass: HomeAssistant, entry: ConfigEntry, pc: str) -> list[SharedRoom]:
    """Return the rooms shared with a PC (named by its subentry)."""
    registry = er.async_get(hass)
    rooms = sorted(
        (s for s in entry.subentries.values() if s.subentry_type == SUBENTRY_ROOM and pc in s.data[CONF_PCS]),
        key=lambda s: (s.data.get(CONF_POSITION, 0), s.title.casefold()),
    )
    return [
        SharedRoom(
            room_id=s.subentry_id,
            name=s.title,
            icon=s.data.get(CONF_ICON),
            devices=tuple(d for ref in s.data[CONF_DEVICES] if (d := resolve(registry, ref))),
        )
        for s in rooms
    ]


@callback
def device_name(hass: HomeAssistant, entity_id: str) -> str:
    """Return the name people know a device by."""
    if state := hass.states.get(entity_id):
        return state.name
    if entry := er.async_get(hass).async_get(entity_id):
        return entry.name or entry.original_name or entity_id
    return entity_id


@callback
def suggested_devices(hass: HomeAssistant, area_id: str) -> list[SharedDevice]:
    """Return the devices of an area worth sharing: no settings, no hidden or disabled ones."""
    registry = er.async_get(hass)
    found: Iterable[er.RegistryEntry] = (
        e
        for e in registry.entities.values()
        if kind_of(e.entity_id)
        and not e.disabled_by
        and not e.hidden_by
        and e.entity_category is None
        and er.async_get_effective_area_id(hass, e) == area_id
    )
    order = list(KINDS)
    return sorted(
        (SharedDevice(e.id, e.entity_id, kind_of(e.entity_id) or "") for e in found),
        key=lambda d: (order.index(d.kind), device_name(hass, d.entity_id).casefold()),
    )
