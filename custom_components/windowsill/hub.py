"""Keeps the connected PCs in step with Home Assistant."""

from collections.abc import Callable
from types import MappingProxyType
from typing import TYPE_CHECKING

from homeassistant.config_entries import ConfigEntry, ConfigSubentry
from homeassistant.core import Event, HomeAssistant, callback
from homeassistant.helpers import device_registry as dr, entity_registry as er

from .const import CONF_KEY_HASH, CONF_PC_ID, DOMAIN, SUBENTRY_PC
from .pairing import Pairing, PairingCode, PairResult, hash_key, key_matches, new_key

if TYPE_CHECKING:
    from .connection import Connection
    from .pc import Report

type WindowsillConfigEntry = ConfigEntry[Hub]


class Hub:
    """The running integration."""

    def __init__(self, hass: HomeAssistant, entry: WindowsillConfigEntry, version: str) -> None:
        """Start without connections."""
        self.hass = hass
        self.entry = entry
        self.version = version
        self.pairing = Pairing(hass)
        self.connections: dict[str, Connection] = {}
        self._listeners: list[Callable[[], None]] = []

    @callback
    def start(self) -> None:
        """Follow changes of the setup and of the entities."""
        self.entry.async_on_unload(self.entry.add_update_listener(self._entry_changed))
        self.entry.async_on_unload(
            self.hass.bus.async_listen(er.EVENT_ENTITY_REGISTRY_UPDATED, self._registry_changed)
        )

    @callback
    def stop(self) -> None:
        """Let go of every PC."""
        self.pairing.stop()
        for connection in list(self.connections.values()):
            connection.close("stopping")

    @callback
    def pcs(self) -> list[ConfigSubentry]:
        """Return the paired PCs."""
        return [s for s in self.entry.subentries.values() if s.subentry_type == SUBENTRY_PC]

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
            if connection := self.connections.get(pc.subentry_id):
                connection.close("replaced")
            entries.async_update_subentry(self.entry, pc, data=data)
        else:
            pc = ConfigSubentry(
                data=MappingProxyType(data),
                subentry_type=SUBENTRY_PC,
                title=name,
                unique_id=pc_id,
            )
            entries.async_add_subentry(self.entry, pc)
        code.pc_name = pc.title
        code.finish(PairResult.PAIRED)
        return key

    @callback
    def connected(self, connection: Connection) -> None:
        """Take on a connection. A PC has one: a newer one takes the older one's place."""
        if old := self.connections.get(connection.pc):
            old.close("replaced")
        self.connections[connection.pc] = connection
        self._tell()

    @callback
    def disconnected(self, connection: Connection) -> None:
        """Forget a connection."""
        if self.connections.get(connection.pc) is connection:
            del self.connections[connection.pc]
            self._tell()

    @callback
    def report(self, pc: str) -> Report | None:
        """Return what a connected PC told about itself."""
        connection = self.connections.get(pc)
        return connection.report if connection else None

    @callback
    def reported(self, connection: Connection) -> None:
        """Pass on that a PC told something new."""
        if self.connections.get(connection.pc) is connection:
            self._tell()

    @callback
    def listen(self, listener: Callable[[], None]) -> Callable[[], None]:
        """Call `listener` when PCs come, go, connect, disconnect or tell something."""
        self._listeners.append(listener)
        return lambda: self._listeners.remove(listener)

    @callback
    def _tell(self) -> None:
        for listener in list(self._listeners):
            listener()

    async def _entry_changed(self, _hass: HomeAssistant, _entry: ConfigEntry) -> None:
        for pc, connection in list(self.connections.items()):
            if pc not in self.entry.subentries:
                connection.close("removed")
            else:
                connection.refresh()
        registry = dr.async_get(self.hass)
        for pc in self.pcs():
            device = registry.async_get_device_by_identifier(
                (DOMAIN, pc.data[CONF_PC_ID]), self.entry.entry_id
            )
            if device and device.name != pc.title:
                registry.async_update_device(device.id, name=pc.title)
        self._tell()

    @callback
    def _registry_changed(self, _event: Event[er.EventEntityRegistryUpdatedData]) -> None:
        for connection in self.connections.values():
            connection.refresh()
