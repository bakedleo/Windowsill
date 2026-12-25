"""What a PC can be asked to do."""

from collections.abc import Mapping

from homeassistant.components.button import ButtonEntity, ButtonEntityDescription
from homeassistant.const import Platform
from homeassistant.core import HomeAssistant, callback
from homeassistant.helpers import entity_registry as er
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback

from .const import CONF_PC_ID, DOMAIN
from .hub import WindowsillConfigEntry
from .pc import PcEntity, Report, follow_pcs
from .wake import adapters, wake

BUTTONS = {
    key: ButtonEntityDescription(key=key, translation_key=key)
    for key in ("lock", "sleep", "shut_down", "restart", "hibernate", "sign_out", "cancel")
}
# By what the PC has to allow for it, with what to ask for
OTHERS = {
    "play_pause": ("media", {"key": "play_pause"}),
    "next": ("media", {"key": "next"}),
    "previous": ("media", {"key": "previous"}),
    "reset_picture": ("picture", {"normal": True}),
}
WAKE = ButtonEntityDescription(key="wake", translation_key="wake")


def _wanted(report: Report) -> Mapping[str, ButtonEntityDescription]:
    offers = {key: d for key, d in BUTTONS.items() if key in report.can}
    return offers | {
        key: ButtonEntityDescription(key=key, translation_key=key)
        for key, (needs, _) in OTHERS.items()
        if needs in report.can
    }


async def async_setup_entry(
    hass: HomeAssistant, entry: WindowsillConfigEntry, async_add_entities: AddConfigEntryEntitiesCallback
) -> None:
    """Add the buttons of each PC."""
    follow_pcs(hass, entry, async_add_entities, Platform.BUTTON, _wanted, PcButton)
    hub = entry.runtime_data
    registry = er.async_get(hass)
    here: set[str] = set()

    @callback
    def follow_wake() -> None:
        """Only PCs that told how have it, also while they are off."""
        pcs = {pc.subentry_id: pc for pc in hub.pcs()}
        here.intersection_update(pcs)
        for sub, pc in pcs.items():
            if not adapters(hub, sub):
                unique = f"{pc.data[CONF_PC_ID]}_{WAKE.key}"
                if gone := registry.async_get_entity_id(Platform.BUTTON, DOMAIN, unique):
                    registry.async_remove(gone)
                here.discard(sub)
            elif sub not in here:
                here.add(sub)
                async_add_entities([WakeButton(hub, pc, WAKE)], config_subentry_id=sub)

    entry.async_on_unload(hub.listen(follow_wake))
    follow_wake()


class PcButton(PcEntity, ButtonEntity):
    """A button that asks the PC for something."""

    async def async_press(self) -> None:
        """Ask for it. The PC may count down first."""
        key = self.entity_description.key
        action, data = OTHERS.get(key, (key, {}))
        await self.ask(action, **data)


class WakeButton(PcEntity, ButtonEntity):
    """Wakes a PC that is off or asleep."""

    @property
    def available(self) -> bool:
        """Most of all while the PC is not there."""
        return True

    async def async_press(self) -> None:
        """Wake it."""
        await wake(self.hass, self._hub, self._pc)
