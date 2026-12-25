"""Timers set by voice or text on a PC. Home Assistant counts, and the PC shows them and rings."""

from collections.abc import Callable
import contextlib
from datetime import timedelta
import time
from typing import TYPE_CHECKING, Any
import uuid

from homeassistant.core import HomeAssistant, callback
from homeassistant.exceptions import HomeAssistantError
from homeassistant.util import dt as dt_util

if TYPE_CHECKING:
    from homeassistant.components.intent.timers import TimerInfo, TimerManager

    from .hub import Hub

LONGEST = 24 * 3600


class Timers:
    """The timers of all PCs that may use the assistant."""

    def __init__(self, hass: HomeAssistant, hub: Hub) -> None:
        """Start without PCs."""
        self._hass = hass
        self._hub = hub
        # Home Assistant forgets its timers when it restarts. By this a PC knows that it did.
        self.run = hass.data.setdefault("windowsill_run", uuid.uuid4().hex)
        self._devices: dict[str, tuple[str, Callable[[], None]]] = {}
        # As they were when one changed last. (Worked out anew each time, the ends would tremble.)
        self._shown: dict[str, list[dict[str, Any]]] = {}

    @property
    def _manager(self) -> TimerManager | None:
        if "intent" not in self._hass.config.components:
            return None
        from homeassistant.components.intent.const import TIMER_DATA  # noqa: PLC0415

        return self._hass.data.get(TIMER_DATA)

    @callback
    def sync(self) -> None:
        """Take timers for the PCs that may use the assistant now, also while they are not connected."""
        if (manager := self._manager) is None:
            return
        wanted = {
            pc.subentry_id: device
            for pc in self._hub.pcs()
            if self._hub.may_use_assistant(pc.subentry_id) and (device := self._hub.device_id(pc.subentry_id))
        }
        for pc, (device, _) in list(self._devices.items()):
            if wanted.get(pc) != device:
                self._forget(pc)
        for pc, device in wanted.items():
            if pc not in self._devices:
                self._devices[pc] = device, manager.register_handler(device, self._handler(pc))
                self._look(pc)

    @callback
    def stop(self) -> None:
        """Take no more timers."""
        for pc in list(self._devices):
            self._forget(pc)

    @callback
    def _forget(self, pc: str) -> None:
        # (something else may have taken its place)
        self._shown.pop(pc, None)
        with contextlib.suppress(KeyError):
            self._devices.pop(pc)[1]()

    def _handler(self, pc: str) -> Callable[[Any, TimerInfo], None]:
        @callback
        def happened(event: Any, timer: TimerInfo) -> None:
            if connection := self._hub.connections.get(pc):
                connection.timers([timer.id] if event == "finished" else [])
            self._look(pc)
            self._hub.timers_changed()

        return happened

    def _of(self, pc: str) -> list[TimerInfo]:
        manager = self._manager
        if manager is None or pc not in self._devices:
            return []
        device = self._devices[pc][0]
        # (one with a command is a delayed command: nothing rings)
        return [t for t in manager.timers.values() if t.device_id == device and not t.conversation_command]

    @callback
    def _look(self, pc: str) -> None:
        now, ticks = dt_util.utcnow(), time.monotonic_ns()
        self._shown[pc] = [
            {
                "id": t.id,
                "name": t.name or "",
                "total": t.created_seconds,
                "left": t.seconds_left,
                "ends": now + timedelta(seconds=t.seconds - (ticks - t.updated_at) / 1e9)
                if t.is_active
                else None,
            }
            for t in self._of(pc)
        ]

    @callback
    def shown(self, pc: str) -> list[dict[str, Any]]:
        """Return the timers of a PC for a dashboard. One without an end is paused."""
        return self._shown.get(pc, [])

    @callback
    def message(self, pc: str, done: list[str]) -> dict[str, Any]:
        """Return what a PC is told. `done`: those that just ended."""
        timers = [
            {
                "id": t.id,
                "name": t.name or "",
                "total": t.created_seconds,
                "left": t.seconds_left,
                "paused": not t.is_active,
            }
            for t in self._of(pc)
        ]
        return {"type": "timers", "run": self.run, "timers": timers, "done": done}

    async def do(self, pc: str, message: dict[str, Any]) -> None:
        """Do what a PC asks for with one of its own timers."""
        if (manager := self._manager) is None or pc not in self._devices:
            return
        what, seconds = message.get("do"), message.get("seconds")
        good = type(seconds) is int and 0 < seconds <= LONGEST
        if what == "start":
            name = message.get("name")
            name = name[:100] if isinstance(name, str) and name else None
            if good:
                manager.start_timer(
                    self._devices[pc][0], None, None, seconds, self._hass.config.language, name
                )
            return
        timer = next((t for t in self._of(pc) if t.id == message.get("id")), None)
        if timer is None:
            return
        # (it may end at this very moment)
        with contextlib.suppress(HomeAssistantError):
            if what == "cancel":
                await manager.async_cancel_timer(timer.id)
            elif what == "pause":
                await manager.async_pause_timer(timer.id)
            elif what == "resume":
                await manager.async_unpause_timer(timer.id)
            elif what == "add" and good:
                await manager.async_add_time(timer.id, timedelta(seconds=seconds))
