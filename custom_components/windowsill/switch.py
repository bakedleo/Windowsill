"""What can be turned on and off at a PC."""

from collections.abc import Mapping
from typing import Any

from homeassistant.components.switch import SwitchEntity, SwitchEntityDescription
from homeassistant.const import Platform
from homeassistant.core import HomeAssistant
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback

from .hub import WindowsillConfigEntry
from .pc import PcEntity, Report, follow_pcs

# by what the PC has to allow for it
SWITCHES = {
    "monitors": SwitchEntityDescription(key="monitors", translation_key="monitors"),
    "volume": SwitchEntityDescription(key="muted", translation_key="muted"),
}


def _wanted(report: Report) -> Mapping[str, SwitchEntityDescription]:
    return {d.key: d for action, d in SWITCHES.items() if action in report.can}


async def async_setup_entry(
    hass: HomeAssistant, entry: WindowsillConfigEntry, async_add_entities: AddConfigEntryEntitiesCallback
) -> None:
    """Add the switches of each PC."""
    follow_pcs(hass, entry, async_add_entities, Platform.SWITCH, _wanted, PcSwitch)


class PcSwitch(PcEntity, SwitchEntity):
    """A switch at a PC."""

    @property
    def is_on(self) -> bool | None:
        """What the PC told."""
        return self.fact

    async def async_turn_on(self, **kwargs: Any) -> None:
        """Turn it on."""
        await self.ask(self.entity_description.key, on=True)

    async def async_turn_off(self, **kwargs: Any) -> None:
        """Turn it off."""
        await self.ask(self.entity_description.key, on=False)
