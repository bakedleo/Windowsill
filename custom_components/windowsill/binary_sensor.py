"""Whether a PC is connected, and what it tells that is so or not."""

from collections.abc import Mapping

from homeassistant.components.binary_sensor import (
    BinarySensorDeviceClass,
    BinarySensorEntity,
    BinarySensorEntityDescription,
)
from homeassistant.config_entries import ConfigSubentry
from homeassistant.const import EntityCategory, Platform
from homeassistant.core import HomeAssistant, callback
from homeassistant.helpers.device_registry import DeviceInfo
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback

from .const import CONF_PC_ID, DOMAIN
from .hub import Hub, WindowsillConfigEntry
from .names import name_of
from .pc import PcEntity, Report, follow_pcs

SENSORS = {
    d.key: d
    for d in (
        BinarySensorEntityDescription(key="locked", translation_key="locked"),
        BinarySensorEntityDescription(key="full_screen", translation_key="full_screen"),
        BinarySensorEntityDescription(
            key="charging",
            translation_key="charging",
            device_class=BinarySensorDeviceClass.BATTERY_CHARGING,
        ),
        BinarySensorEntityDescription(key="monitors", translation_key="monitors"),
        BinarySensorEntityDescription(key="muted", translation_key="muted"),
    )
}
# These are switches where the PC allows this.
SWITCHES = {"monitors": "monitors", "muted": "volume"}


def _wanted(report: Report) -> Mapping[str, BinarySensorEntityDescription]:
    return {
        key: d for key, d in SENSORS.items() if key in report.facts and SWITCHES.get(key) not in report.can
    }


async def async_setup_entry(
    hass: HomeAssistant,
    entry: WindowsillConfigEntry,
    async_add_entities: AddConfigEntryEntitiesCallback,
) -> None:
    """Add the sensors of each PC, also of those that are paired later."""
    hub = entry.runtime_data
    known: set[str] = set()

    @callback
    def add_new() -> None:
        pcs = {pc.subentry_id: pc for pc in hub.pcs()}
        known.intersection_update(pcs)
        for pc in pcs.values():
            if pc.subentry_id not in known:
                known.add(pc.subentry_id)
                async_add_entities([ConnectedSensor(hub, pc)], config_subentry_id=pc.subentry_id)

    entry.async_on_unload(hub.listen(add_new))
    add_new()
    follow_pcs(hass, entry, async_add_entities, Platform.BINARY_SENSOR, _wanted, PcBinarySensor)


class ConnectedSensor(BinarySensorEntity):
    """On while the PC is connected."""

    _attr_device_class = BinarySensorDeviceClass.CONNECTIVITY
    _attr_entity_category = EntityCategory.DIAGNOSTIC
    _attr_has_entity_name = True
    _attr_should_poll = False
    _attr_translation_key = "connected"

    def __init__(self, hub: Hub, pc: ConfigSubentry) -> None:
        """Belong to a PC."""
        self._hub = hub
        self._pc = pc.subentry_id
        pc_id = pc.data[CONF_PC_ID]
        self._attr_unique_id = f"{pc_id}_connected"
        self._attr_device_info = DeviceInfo(
            identifiers={(DOMAIN, pc_id)}, name=name_of(pc), model="Windows PC"
        )

    @property
    def is_on(self) -> bool:
        """Whether the PC is connected."""
        return self._pc in self._hub.connections

    async def async_added_to_hass(self) -> None:
        """Follow the connections."""
        self.async_on_remove(self._hub.listen(self.async_write_ha_state))


class PcBinarySensor(PcEntity, BinarySensorEntity):
    """Something a PC tells that is so or not."""

    @property
    def is_on(self) -> bool | None:
        """What the PC told."""
        return self.fact
