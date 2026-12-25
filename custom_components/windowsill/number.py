"""The volume of a PC, and the picture of its monitors."""

from collections.abc import Mapping

from homeassistant.components.number import NumberEntity, NumberEntityDescription, NumberMode
from homeassistant.config_entries import ConfigSubentry
from homeassistant.const import PERCENTAGE, EntityCategory, Platform
from homeassistant.core import HomeAssistant
from homeassistant.exceptions import HomeAssistantError
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback

from .hub import Hub, WindowsillConfigEntry
from .pc import Control, PcEntity, Report, follow_pcs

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
    offers = {VOLUME.key: VOLUME} if "volume" in report.can else {}
    if "picture" in report.can:
        offers |= {key: _picture(key, control) for key, control in report.pictures.items()}
    return offers


def _picture(key: str, control: Control) -> NumberEntityDescription:
    gamma = control.what == "gamma"
    return NumberEntityDescription(
        key=key,
        translation_key=f"{control.way}_{control.what}",
        translation_placeholders={"monitor": control.name},
        entity_category=EntityCategory.CONFIG,
        native_min_value=0.3 if gamma else 0,
        native_max_value=2.8 if gamma else 100,
        native_step=0.01 if gamma else 1,
        native_unit_of_measurement=None if gamma else PERCENTAGE,
        mode=NumberMode.SLIDER,
    )


def _make(hub: Hub, pc: ConfigSubentry, description: NumberEntityDescription) -> PcEntity:
    return (PcVolume if description.key == VOLUME.key else PcPicture)(hub, pc, description)


async def async_setup_entry(
    hass: HomeAssistant, entry: WindowsillConfigEntry, async_add_entities: AddConfigEntryEntitiesCallback
) -> None:
    """Add the sliders of each PC."""
    follow_pcs(hass, entry, async_add_entities, Platform.NUMBER, _wanted, _make)


class PcVolume(PcEntity, NumberEntity):
    """The volume of a PC."""

    @property
    def native_value(self) -> float | None:
        """What the PC told."""
        return self.fact

    async def async_set_native_value(self, value: float) -> None:
        """Set the volume."""
        await self.ask("volume", level=round(value))


class PcPicture(PcEntity, NumberEntity):
    """Brightness, contrast, gamma or vibrance of one monitor."""

    @property
    def _control(self) -> Control | None:
        report = self._hub.report(self._pc)
        return report.pictures.get(self.entity_description.key) if report else None

    @property
    def available(self) -> bool:
        """Not while the monitor is off or unplugged."""
        return self._control is not None

    @property
    def native_value(self) -> float | None:
        """What the PC told."""
        return self.fact

    async def async_set_native_value(self, value: float) -> None:
        """Set it."""
        if (control := self._control) is None:
            raise HomeAssistantError("The monitor is not connected")
        level = round(value, 2) if control.what == "gamma" else round(value)
        await self.ask("picture", monitor=control.monitor, way=control.way, **{control.what: level})
