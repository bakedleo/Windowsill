"""Notifications on the PCs: a plain message for each PC."""

from collections.abc import Mapping
import uuid

from homeassistant.components.notify import (
    NotifyEntity,
    NotifyEntityDescription,
    NotifyEntityFeature,
)
from homeassistant.const import Platform
from homeassistant.core import HomeAssistant, ServiceCall
from homeassistant.exceptions import ServiceValidationError
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback

from .hub import WindowsillConfigEntry
from .notifications import build
from .pc import PcEntity, Report, follow_pcs

NOTIFY = NotifyEntityDescription(key="notify", translation_key="notify")


def _wanted(report: Report) -> Mapping[str, NotifyEntityDescription]:
    return {NOTIFY.key: NOTIFY} if "notify" in report.can else {}


async def async_setup_entry(
    hass: HomeAssistant, entry: WindowsillConfigEntry, async_add_entities: AddConfigEntryEntitiesCallback
) -> None:
    """Add the notifications of each PC."""
    follow_pcs(hass, entry, async_add_entities, Platform.NOTIFY, _wanted, PcNotify)


class PcNotify(PcEntity, NotifyEntity):
    """Notifications on a PC."""

    _attr_supported_features = NotifyEntityFeature.TITLE

    async def async_send_message(self, message: str, title: str | None = None) -> None:
        """Show a plain message."""
        await self._send({"message": message, "title": title})

    async def async_send(self, call: ServiceCall) -> None:
        """Show a notification with everything the action offers."""
        await self._send(call.data)
        self._async_record_notification()

    async def async_clear(self, call: ServiceCall) -> None:
        """Take a notification away again."""
        await self.ask("clear_notification", tag=call.data["tag"])

    async def async_announce(self, call: ServiceCall) -> None:
        """Have the PC say something."""
        report = self._hub.report(self._pc)
        if report is not None and "speak" not in report.can:
            raise ServiceValidationError(
                "This PC does not read anything out. That is turned off there, or Windowsill on it is too old"
            )
        data = {key: call.data[key] for key in ("message", "chime", "critical")}
        await self.ask("notify", id=uuid.uuid4().hex, aloud=True, only_aloud=True, **data)
        self._async_record_notification()

    async def _send(self, wanted: Mapping) -> None:
        data, sent = await build(self.hass, self._hub, self._pc, wanted)
        # (before the PC has it: the answer may be quick)
        self._hub.remember(self._pc, data["id"], sent)
        await self.ask("notify", **data)
