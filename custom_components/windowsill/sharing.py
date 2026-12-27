"""Which rooms and devices each PC gets. This is the only place that decides it."""

from collections.abc import Iterable
from dataclasses import dataclass

from homeassistant.config_entries import ConfigEntry
from homeassistant.const import ATTR_DEVICE_CLASS
from homeassistant.core import HomeAssistant, callback
from homeassistant.helpers import area_registry as ar, entity_registry as er

from .const import CONF_DEVICES, CONF_ICON, CONF_PCS, CONF_POSITION, SUBENTRY_ROOM
from .kinds import KINDS, SUGGESTED_CLASSES, kind_of
from .names import name_of

ORDER = list(KINDS)
# Other devices may be built on these: they change along with them.
HELPERS = {"input_boolean", "input_number", "input_select"}
# These have nothing to set, or are over as soon as they have begun. (And a camera is only seen where it is shared.)
NOT_LENT = {
    "binary_sensor",
    "button",
    "camera",
    "event",
    "input_button",
    "scene",
    "script",
    "sensor",
    "weather",
}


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
        key=lambda s: (s.data.get(CONF_POSITION, 0), name_of(s).casefold()),
    )
    return [
        SharedRoom(
            room_id=s.subentry_id,
            name=name_of(s),
            icon=s.data.get(CONF_ICON),
            devices=tuple(
                sorted(
                    (d for ref in s.data[CONF_DEVICES] if (d := resolve(registry, ref))),
                    key=lambda d: ORDER.index(d.kind),
                )
            ),
        )
        for s in rooms
    ]


@callback
def lendable(hass: HomeAssistant, entity_id: str) -> SharedDevice | None:
    """Return a device that a PC may set after its assistant did, although it is not shared with it."""
    registry = er.async_get(hass)
    device = resolve(registry, device_ref(registry, entity_id))
    if device is None or device.kind in NOT_LENT or hass.states.get(entity_id) is None:
        return None
    # (the hidden half of another one)
    entry = registry.async_get(entity_id)
    return None if entry and entry.hidden_by else device


@callback
def area_name(hass: HomeAssistant, entity_id: str) -> str | None:
    """Return the name of the area a device is in."""
    entry = er.async_get(hass).async_get(entity_id)
    area_id = er.async_get_effective_area_id(hass, entry) if entry else None
    area = ar.async_get(hass).async_get_area(area_id) if area_id else None
    return area.name if area else None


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
    return sorted(
        (SharedDevice(e.id, e.entity_id, kind_of(e.entity_id) or "") for e in found),
        key=lambda d: (ORDER.index(d.kind), device_name(hass, d.entity_id).casefold()),
    )


@callback
def device_class(hass: HomeAssistant, entity_id: str) -> str | None:
    """Return the device class of an entity, such as temperature."""
    if (state := hass.states.get(entity_id)) and (found := state.attributes.get(ATTR_DEVICE_CLASS)):
        return str(found)
    entry = er.async_get(hass).async_get(entity_id)
    return (entry.device_class or entry.original_device_class) if entry else None


@callback
def ticked(hass: HomeAssistant, device: SharedDevice) -> bool:
    """Return whether a device is proposed for a new room, not only listed."""
    return (
        KINDS[device.kind].suggested
        or (device.kind, device_class(hass, device.entity_id)) in SUGGESTED_CLASSES
    )


@callback
def device_label(hass: HomeAssistant, device: SharedDevice) -> str:
    """Return the name and kind of a device, for the setup dialog."""
    kind = KINDS[device.kind].label
    if device.kind in ("sensor", "binary_sensor") and (of := device_class(hass, device.entity_id)):
        kind = of.replace("_", " ").capitalize()
    return f"{device_name(hass, device.entity_id)} ({kind})"
