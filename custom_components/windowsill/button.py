"""What a PC can be asked to do."""

from collections.abc import Mapping

from homeassistant.components.button import ButtonEntity, ButtonEntityDescription
from homeassistant.const import Platform
from homeassistant.core import HomeAssistant
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback

from .hub import WindowsillConfigEntry
from .pc import PcEntity, Report, follow_pcs

BUTTONS = {
    key: ButtonEntityDescription(key=key, translation_key=key)
    for key in ("lock", "sleep", "shut_down", "restart", "hibernate", "sign_out")
}


def _wanted(report: Report) -> Mapping[str, ButtonEntityDescription]:
    return {key: d for key, d in BUTTONS.items() if key in report.can}


async def async_setup_entry(
    hass: HomeAssistant, entry: WindowsillConfigEntry, async_add_entities: AddConfigEntryEntitiesCallback
) -> None:
    """Add the buttons of each PC."""
    follow_pcs(hass, entry, async_add_entities, Platform.BUTTON, _wanted, PcButton)


class PcButton(PcEntity, ButtonEntity):
    """A button that asks the PC for something."""

    async def async_press(self) -> None:
        """Ask for it. The PC may count down first."""
        await self.ask(self.entity_description.key)
