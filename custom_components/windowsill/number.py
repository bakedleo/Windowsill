"""The volume of a PC."""

from collections.abc import Mapping

from homeassistant.components.number import NumberEntity, NumberEntityDescription, NumberMode
from homeassistant.const import PERCENTAGE, Platform
from homeassistant.core import HomeAssistant
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback

from .hub import WindowsillConfigEntry
from .pc import PcEntity, Report, follow_pcs

VOLUME = NumberEntityDescription(
    key="volume",
    translation_key="volume",
    native_min_value=0,
    native_max_value=100,
    native_step=1,
    native_unit_of_measurement=PERCENTAGE,
    mode=NumberMode.SLIDER,
)


def _wanted(report: Report) -> Mapping[str, NumberEntityDescription]:
    return {VOLUME.key: VOLUME} if "volume" in report.can else {}


async def async_setup_entry(
    hass: HomeAssistant, entry: WindowsillConfigEntry, async_add_entities: AddConfigEntryEntitiesCallback
) -> None:
    """Add the volume of each PC."""
    follow_pcs(hass, entry, async_add_entities, Platform.NUMBER, _wanted, PcVolume)


class PcVolume(PcEntity, NumberEntity):
    """The volume of a PC."""

    @property
    def native_value(self) -> float | None:
        """What the PC told."""
        return self.fact

    async def async_set_native_value(self, value: float) -> None:
        """Set the volume."""
        await self.ask("volume", level=round(value))
