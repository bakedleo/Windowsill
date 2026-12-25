"""Which sound devices a PC uses, and the presets for the picture of its monitors."""

from collections.abc import Mapping

from homeassistant.components.select import SelectEntity, SelectEntityDescription
from homeassistant.config_entries import ConfigSubentry
from homeassistant.const import EntityCategory, Platform
from homeassistant.core import HomeAssistant
from homeassistant.exceptions import HomeAssistantError
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback

from .hub import Hub, WindowsillConfigEntry
from .pc import SOUND_USES, Control, PcEntity, Report, follow_pcs

SELECTS = {key: SelectEntityDescription(key=key, translation_key=key) for key in SOUND_USES}


def _wanted(report: Report) -> Mapping[str, SelectEntityDescription]:
    offers = dict(SELECTS) if "sound" in report.can else {}
    if "picture" in report.can:
        offers |= {key: _preset(key, control) for key, control in report.presets.items()}
    return offers


def _preset(key: str, control: Control) -> SelectEntityDescription:
    return SelectEntityDescription(
        key=key,
        translation_key=f"{control.way}_preset",
        translation_placeholders={"monitor": control.name},
        entity_category=EntityCategory.CONFIG,
    )


def _make(hub: Hub, pc: ConfigSubentry, description: SelectEntityDescription) -> PcEntity:
    return (PcSelect if description.key in SELECTS else PcPreset)(hub, pc, description)


async def async_setup_entry(
    hass: HomeAssistant, entry: WindowsillConfigEntry, async_add_entities: AddConfigEntryEntitiesCallback
) -> None:
    """Add the lists of each PC."""
    follow_pcs(hass, entry, async_add_entities, Platform.SELECT, _wanted, _make)


class PcSelect(PcEntity, SelectEntity):
    """One of the sound devices of a PC."""

    @property
    def options(self) -> list[str]:
        """What is plugged in."""
        report = self._hub.report(self._pc)
        return report.facts.get(SOUND_USES[self.entity_description.key], []) if report else []

    @property
    def current_option(self) -> str | None:
        """What the PC told."""
        return self.fact if self.fact in self.options else None

    async def async_select_option(self, option: str) -> None:
        """Use another."""
        await self.ask("sound", use=self.entity_description.key, device=option)


class PcPreset(PcEntity, SelectEntity):
    """The presets for the picture of one monitor. Its state is the one that is set now, if any."""

    @property
    def _control(self) -> Control | None:
        report = self._hub.report(self._pc)
        return report.presets.get(self.entity_description.key) if report else None

    @property
    def available(self) -> bool:
        """Not while the monitor is off or unplugged."""
        return self._control is not None

    @property
    def options(self) -> list[str]:
        """What is saved in the app."""
        report, control = self._hub.report(self._pc), self._control
        return report.facts.get(f"presets_{control.way}", []) if report and control else []

    @property
    def current_option(self) -> str | None:
        """What the PC told."""
        return self.fact if self.fact in self.options else None

    async def async_select_option(self, option: str) -> None:
        """Set it."""
        if (control := self._control) is None:
            raise HomeAssistantError("The monitor is not connected")
        await self.ask("picture", monitor=control.monitor, way=control.way, preset=option)
