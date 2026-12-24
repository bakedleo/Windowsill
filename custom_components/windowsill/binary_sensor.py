"""Shows which PCs are connected."""

from homeassistant.components.binary_sensor import (
    BinarySensorDeviceClass,
    BinarySensorEntity,
)
from homeassistant.config_entries import ConfigSubentry
from homeassistant.const import EntityCategory
from homeassistant.core import HomeAssistant, callback
from homeassistant.helpers.device_registry import DeviceInfo
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback

from .const import CONF_PC_ID, DOMAIN
from .hub import Hub, WindowsillConfigEntry


async def async_setup_entry(
    hass: HomeAssistant,
    entry: WindowsillConfigEntry,
    async_add_entities: AddConfigEntryEntitiesCallback,
) -> None:
    """Add a sensor for each PC, also for those that are paired later."""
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
        self._attr_device_info = DeviceInfo(identifiers={(DOMAIN, pc_id)}, name=pc.title, model="Windows PC")

    @property
    def is_on(self) -> bool:
        """Whether the PC is connected."""
        return self._pc in self._hub.connections

    async def async_added_to_hass(self) -> None:
        """Follow the connections."""
        self.async_on_remove(self._hub.listen(self.async_write_ha_state))
