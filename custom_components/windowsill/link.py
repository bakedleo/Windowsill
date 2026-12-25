"""What the two connections of a PC have in common: that of the app, and that of its background service."""

import asyncio
from typing import TYPE_CHECKING, Any

from aiohttp import WSMsgType, web
from homeassistant.core import HomeAssistant, callback
from homeassistant.exceptions import HomeAssistantError

from .const import LOGGER

if TYPE_CHECKING:
    from .hub import Hub
    from .pc import Report

SEND_TIMEOUT = 15
# How long a PC may take to say that it does what it was asked
ANSWER_TIMEOUT = 10


class PcLink:
    """A PC that tells about itself, and can be asked for something."""

    def __init__(self, hub: Hub, pc: str, name: str, ws: web.WebSocketResponse) -> None:
        """Take over a socket whose PC has shown its key."""
        self._hub = hub
        self._hass: HomeAssistant = hub.hass
        self.pc = pc
        self._name = name
        self._ws = ws
        self._replies: list[dict[str, Any]] = []
        self._wake = asyncio.Event()
        self._closing: str | None = None
        self.report: Report | None = None
        self._asked: dict[int, asyncio.Future[str | None]] = {}
        self._asked_last = 0

    @callback
    def close(self, reason: str) -> None:
        """End the connection."""
        self._closing = self._closing or reason
        self._wake.set()

    @callback
    def _say(self, message: dict[str, Any]) -> None:
        self._replies.append(message)
        self._wake.set()

    async def ask(self, action: str, data: dict[str, Any]) -> None:
        """Have the PC do something it offers. Returns once it says that it does."""
        if self.report is None or self._closing is not None:
            raise HomeAssistantError("The PC is not connected")
        self._asked_last += 1
        seq = self._asked_last
        answer = self._asked[seq] = self._hass.loop.create_future()
        self._say({"type": "pc_command", "seq": seq, "action": action, "data": data})
        try:
            async with asyncio.timeout(ANSWER_TIMEOUT):
                error = await answer
        except TimeoutError:
            error = "The PC does not answer"
        finally:
            del self._asked[seq]
        if error:
            raise HomeAssistantError(error)

    @callback
    def _answered(self, message: dict[str, Any]) -> None:
        seq = message.get("seq")
        answer = self._asked.get(seq) if type(seq) is int else None
        if answer is None or answer.done():
            return
        text = message.get("message")
        refused = text[:200] if isinstance(text, str) and text else "The PC did not do it"
        answer.set_result(None if message.get("ok") is True else refused)

    @callback
    def _give_up_asking(self) -> None:
        for answer in self._asked.values():
            if not answer.done():
                answer.set_result("The PC disconnected")


class Background(PcLink):
    """The service of a PC, which is there while nobody is signed in. It sees no devices at all."""

    async def run(self) -> None:
        """Serve it until either side ends the connection."""
        self._hub.background_connected(self)
        LOGGER.debug("The service of %s connected", self._name)
        reader = self._hass.async_create_background_task(self._read(), f"windowsill service {self._name}")
        reader.add_done_callback(lambda _: self._wake.set())
        try:
            while not reader.done():
                self._wake.clear()
                closing = self._closing
                messages, self._replies = self._replies, []
                if closing:
                    messages = [{"type": "bye", "reason": closing}]
                async with asyncio.timeout(SEND_TIMEOUT):
                    for message in messages:
                        await self._ws.send_json(message)
                if closing:
                    break
                await self._wake.wait()
        except TimeoutError, ConnectionError:
            pass
        finally:
            reader.cancel()
            self._give_up_asking()
            self._hub.background_disconnected(self)
            try:
                async with asyncio.timeout(5):
                    await self._ws.close()
            except TimeoutError, ConnectionError:
                pass
            LOGGER.debug("The service of %s disconnected", self._name)

    async def _read(self) -> None:
        # (.pc needs .hub, which needs this one)
        from .pc import read_report  # noqa: PLC0415

        async for msg in self._ws:
            if msg.type is not WSMsgType.TEXT:
                return
            try:
                message = msg.json()
            except ValueError:
                return
            if not isinstance(message, dict):
                return
            if message.get("type") == "pc":
                report = read_report(message, background=True)
                if report != self.report:
                    self.report = report
                    self._hub.background_reported(self)
            elif message.get("type") == "pc_result":
                self._answered(message)
