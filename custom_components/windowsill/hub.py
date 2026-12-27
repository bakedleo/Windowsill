"""Keeps the connected PCs in step with Home Assistant."""

from collections.abc import Callable, Mapping
from dataclasses import replace
from types import MappingProxyType
from typing import TYPE_CHECKING, Any

from homeassistant.config_entries import ConfigEntry, ConfigSubentry
from homeassistant.core import Event, HomeAssistant, callback
from homeassistant.exceptions import HomeAssistantError
from homeassistant.helpers import device_registry as dr, entity_registry as er

from .causes import Causes
from .const import CONF_ADAPTERS, CONF_ASSISTANT, CONF_KEY_HASH, CONF_PC_ID, DOMAIN, SUBENTRY_PC
from .names import list_well, name_of, title_of
from .notifications import EVENT_ACTION, MAX_REPLY, Sent
from .pairing import Pairing, PairingCode, PairResult, hash_key, key_matches, new_key
from .timers import Timers

if TYPE_CHECKING:
    from .connection import Connection
    from .link import Background, PcLink
    from .pc import Report

# Notifications of a PC that may still be answered
MAX_SENT = 100

type WindowsillConfigEntry = ConfigEntry[Hub]


class Hub:
    """The running integration."""

    def __init__(self, hass: HomeAssistant, entry: WindowsillConfigEntry, version: str) -> None:
        """Start without connections."""
        self.hass = hass
        self.entry = entry
        self.version = version
        self.pairing = Pairing(hass)
        self.timers = Timers(hass, self)
        self.causes = Causes(hass)
        self.connections: dict[str, Connection] = {}
        # the services of the PCs: each takes over while its app is not connected
        self.background: dict[str, Background] = {}
        self._listeners: list[Callable[[], None]] = []
        self._sent: dict[str, dict[str, Sent]] = {}

    @callback
    def start(self) -> None:
        """Follow changes of the setup and of the entities."""
        self.timers.sync()
        self.entry.async_on_unload(self.causes.listen())
        self.entry.async_on_unload(self.entry.add_update_listener(self._entry_changed))
        self.entry.async_on_unload(
            self.hass.bus.async_listen(er.EVENT_ENTITY_REGISTRY_UPDATED, self._registry_changed)
        )

    @callback
    def stop(self) -> None:
        """Let go of every PC."""
        self.pairing.stop()
        self.timers.stop()
        for link in [*self.connections.values(), *self.background.values()]:
            link.close("stopping")

    @callback
    def pcs(self) -> list[ConfigSubentry]:
        """Return the paired PCs."""
        return [s for s in self.entry.subentries.values() if s.subentry_type == SUBENTRY_PC]

    @callback
    def may_use_assistant(self, pc: str) -> bool:
        """Return whether that was turned on for this PC."""
        subentry = self.entry.subentries.get(pc)
        return subentry is not None and subentry.data.get(CONF_ASSISTANT) is True

    @callback
    def device_id(self, pc: str) -> str | None:
        """Return Home Assistant's own id of the PC's device."""
        if (subentry := self.entry.subentries.get(pc)) is None:
            return None
        device = dr.async_get(self.hass).async_get_device_by_identifier(
            (DOMAIN, subentry.data[CONF_PC_ID]), self.entry.entry_id
        )
        return device.id if device else None

    def _pc_by_id(self, pc_id: str) -> ConfigSubentry | None:
        return next((s for s in self.pcs() if s.data[CONF_PC_ID] == pc_id), None)

    @callback
    def authenticate(self, pc_id: str, key: str) -> ConfigSubentry | None:
        """Return the PC when its key is right."""
        pc = self._pc_by_id(pc_id)
        if pc is None or not key_matches(key, pc.data[CONF_KEY_HASH]):
            return None
        return pc

    @callback
    def pair(self, code: PairingCode, pc_id: str, name: str) -> str:
        """Add the PC, or give one that was paired before a new key. Returns the key."""
        key = new_key()
        data = {CONF_PC_ID: pc_id, CONF_KEY_HASH: hash_key(key)}
        entries = self.hass.config_entries
        if pc := self._pc_by_id(pc_id):
            for links in (self.connections, self.background):
                if link := links.get(pc.subentry_id):
                    link.close("replaced")
            entries.async_update_subentry(self.entry, pc, data={**pc.data, **data})
        else:
            pc = ConfigSubentry(
                data=MappingProxyType(data),
                subentry_type=SUBENTRY_PC,
                title=title_of(SUBENTRY_PC, name),
                unique_id=pc_id,
            )
            entries.async_add_subentry(self.entry, pc)
        code.pc_name = name_of(pc)
        code.finish(PairResult.PAIRED)
        return key

    @callback
    def connected(self, connection: Connection) -> None:
        """Take on a connection. A PC has one: a newer one takes the older one's place."""
        if old := self.connections.get(connection.pc):
            old.close("replaced")
        self.connections[connection.pc] = connection
        self._tell()
        self.timers.sync()

    @callback
    def disconnected(self, connection: Connection) -> None:
        """Forget a connection."""
        if self.connections.get(connection.pc) is connection:
            del self.connections[connection.pc]
            self._tell()

    @callback
    def report(self, pc: str) -> Report | None:
        """Return what a connected PC told about itself."""
        link, service = self.link(pc), self.background.get(pc)
        if link is None or link.report is None:
            return None
        waiting = service.report if service and service is not link else None
        if waiting and "countdown" in waiting.facts and "countdown" not in link.report.facts:
            # (somebody signed in while the service counted down: that goes on)
            also = {key: waiting.facts[key] for key in ("countdown", "countdown_action")}
            return replace(link.report, facts={**link.report.facts, **also})
        return link.report

    @callback
    def link(self, pc: str) -> PcLink | None:
        """Return who speaks for a PC: the app once it has told something, and until then the service."""
        app, service = self.connections.get(pc), self.background.get(pc)
        if service and service.report and (app is None or app.report is None):
            return service
        return app

    @callback
    def is_connected(self, pc: str) -> bool:
        """Return whether the app or the service of a PC is there."""
        return pc in self.connections or pc in self.background

    async def ask(self, pc: str, action: str, data: dict[str, Any]) -> None:
        """Have a PC do something."""
        link, service = self.link(pc), self.background.get(pc)
        if link is None:
            raise HomeAssistantError("The PC is not connected")
        if action == "cancel" and service and service is not link:
            if service.report and "countdown" in service.report.facts:
                await service.ask(action, data)
        await link.ask(action, data)

    @callback
    def background_connected(self, service: Background) -> None:
        """Take on the service of a PC. A newer one takes the older one's place."""
        if old := self.background.get(service.pc):
            old.close("replaced")
        self.background[service.pc] = service
        self._tell()

    @callback
    def background_disconnected(self, service: Background) -> None:
        """Forget the service of a PC."""
        if self.background.get(service.pc) is service:
            del self.background[service.pc]
            self._tell()

    @callback
    def background_reported(self, service: Background) -> None:
        """Pass on that a service told something new."""
        if self.background.get(service.pc) is service:
            self._tell()

    @callback
    def reported(self, connection: Connection) -> None:
        """Pass on that a PC told something new."""
        if self.connections.get(connection.pc) is connection:
            self._note_adapters(connection)
            self._tell()

    @callback
    def _note_adapters(self, connection: Connection) -> None:
        """Keep how to wake a PC: once it is off it cannot be asked."""
        pc, report = self.entry.subentries.get(connection.pc), connection.report
        if pc is None or report is None:
            return
        known = pc.data.get(CONF_ADAPTERS)
        told = report.facts.get("adapters") if "wake" in report.can else None
        # (a PC that has just started may not know them yet)
        if told == known or ("wake" in report.can and not told):
            return
        data = {key: value for key, value in pc.data.items() if key != CONF_ADAPTERS}
        if told:
            data[CONF_ADAPTERS] = told
        self.hass.config_entries.async_update_subentry(self.entry, pc, data=data)

    @callback
    def listen(self, listener: Callable[[], None]) -> Callable[[], None]:
        """Call `listener` when PCs come, go, connect, disconnect or tell something."""
        self._listeners.append(listener)
        return lambda: self._listeners.remove(listener)

    @callback
    def remember(self, pc: str, notification: str, sent: Sent) -> None:
        """Note what a PC may answer to a notification."""
        if not sent.actions and not sent.reply:
            return
        waiting = self._sent.setdefault(pc, {})
        waiting[notification] = sent
        while len(waiting) > MAX_SENT:
            del waiting[next(iter(waiting))]

    @callback
    def notification_answered(self, pc: str, message: Mapping[str, Any]) -> bool:
        """Pass on a pressed button or a reply. Only what was offered to this PC counts, and once."""
        waiting = self._sent.get(pc, {})
        notification, action, reply = (message.get(key) for key in ("id", "action", "reply"))
        sent = waiting.get(notification) if isinstance(notification, str) else None
        subentry = self.entry.subentries.get(pc)
        if sent is None or subentry is None or not sent.allows(action, reply):
            return False
        del waiting[notification]
        data = {
            "action": action,
            "reply": None if reply is None else reply[:MAX_REPLY],
            "tag": sent.tag,
            "pc": name_of(subentry),
            "device_id": self.device_id(pc),
        }
        self.hass.bus.async_fire(EVENT_ACTION, data)
        return True

    @callback
    def timers_changed(self) -> None:
        """Show the timers as they are now."""
        self._tell()

    @callback
    def _tell(self) -> None:
        for listener in list(self._listeners):
            listener()

    async def _entry_changed(self, _hass: HomeAssistant, _entry: ConfigEntry) -> None:
        list_well(self.hass, self.entry)
        self.timers.sync()
        for pc, connection in list(self.connections.items()):
            if pc not in self.entry.subentries:
                connection.close("removed")
                self._sent.pop(pc, None)
            else:
                connection.refresh()
                connection.timers([])
        for pc, service in list(self.background.items()):
            if pc not in self.entry.subentries:
                service.close("removed")
        registry = dr.async_get(self.hass)
        for pc in self.pcs():
            device = registry.async_get_device_by_identifier(
                (DOMAIN, pc.data[CONF_PC_ID]), self.entry.entry_id
            )
            if device and device.name != name_of(pc):
                registry.async_update_device(device.id, name=name_of(pc))
        self._tell()

    @callback
    def _registry_changed(self, _event: Event[er.EventEntityRegistryUpdatedData]) -> None:
        for connection in self.connections.values():
            connection.refresh()
