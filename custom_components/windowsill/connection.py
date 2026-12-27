"""The private connection between Home Assistant and one PC."""

import asyncio
import base64
from collections.abc import Callable, Coroutine
import contextlib
from typing import Any

from aiohttp import WSMsgType, web
from homeassistant.components.media_player import DATA_COMPONENT as MEDIA_PLAYERS
from homeassistant.const import ATTR_ENTITY_ID
from homeassistant.core import (
    Context,
    Event,
    EventStateChangedData,
    callback,
)
from homeassistant.exceptions import HomeAssistantError
from homeassistant.helpers import entity_registry as er
from homeassistant.helpers.event import async_track_state_change_event

from .assist import LONGEST_QUESTION, Talk, offers
from .const import LOGGER
from .forecast import forecast
from .history import last_day
from .hub import Hub
from .kinds import KINDS, BadCommand, describe, service_call, when
from .link import SEND_TIMEOUT, PcLink
from .music import describe_group, group_call, with_age
from .pc import read_report
from .sharing import HELPERS, SharedDevice, SharedRoom, area_name, device_name, lendable, resolve, rooms_for
from .speech import LONGEST as LONGEST_SPEECH, Speech, has_voice
from .video import Outbox, Watches, still
from .words import load_icons

MAX_RUNNING_COMMANDS = 20
# (a media player or a sensor is in none of these)
LASTING = {"open", "unlocked", "on"}
# (a cover is a few dozen KB; one far larger is not worth the wait)
MAX_PICTURE = 2_000_000
# So many devices that are not shared stay within reach after the assistant has set them.
MOST_LENT = 100


class Connection(PcLink):
    """One connected PC. It sees the devices shared with it, those its assistant has set, and nothing else."""

    def __init__(self, hub: Hub, pc: str, name: str, ws: web.WebSocketResponse) -> None:
        """Take over a socket whose PC has shown its key."""
        super().__init__(hub, pc, name, ws)
        self._rooms: list[SharedRoom] = []
        self._devices: dict[str, SharedDevice] = {}
        # What the assistant has set for this PC without being shared with it, the latest last.
        self._lent: dict[str, SharedDevice] = {}
        self._by_entity: dict[str, str] = {}
        self._untrack: Callable[[], None] | None = None
        # What still has to be sent. A device that changes ten times before it is sent goes out once.
        self._rooms_due = True
        self._devices_due: dict[str, None] = {}
        self._commands: set[asyncio.Task[None]] = set()
        self._talk = Talk(self._hass, self._say, self._lend)
        self._outbox = Outbox(self._wake.set)
        self._watches = Watches(self._hass, self._outbox, self._say)
        self._speech = Speech(self._hass, self._outbox)
        self._assist_due = True
        self._assist_sent: dict[str, Any] | None = None

    async def run(self) -> None:
        """Serve the PC until either side ends the connection."""
        await load_icons(self._hass)
        self._share()
        self._hub.connected(self)
        self.timers([])
        LOGGER.debug("%s connected", self._name)
        reader = self._hass.async_create_background_task(self._read(), f"windowsill read {self._name}")
        try:
            await self._write(reader)
        finally:
            reader.cancel()
            for task in list(self._commands):
                task.cancel()
            self._talk.stop()
            self._speech.stop()
            self._watches.keep(())
            self._give_up_asking()
            if self._untrack:
                self._untrack()
            self._hub.disconnected(self)
            with contextlib.suppress(TimeoutError, ConnectionError):
                async with asyncio.timeout(5):
                    await self._ws.close()
            LOGGER.debug("%s disconnected", self._name)

    @callback
    def close(self, reason: str) -> None:
        """End the connection. From here on, nothing the PC asks for is done."""
        super().close(reason)
        self._devices = {}
        self._lent = {}
        self._rooms = []
        self._talk.stop()
        self._speech.stop()
        self._watches.keep(())

    @callback
    def timers(self, done: list[str]) -> None:
        """Tell the PC about its timers. `done`: those that just ended."""
        if self._closing is None:
            self._say(self._hub.timers.message(self.pc, done))

    @callback
    def camera(self, entity_id: str) -> str | None:
        """Return what the PC calls a camera, if it is shared with it."""
        shared = (d for d in self._devices.values() if d.kind == "camera" and d.entity_id == entity_id)
        return next((d.ref for d in shared), None)

    @callback
    def refresh(self) -> None:
        """Look again at what is shared with this PC."""
        if self._closing is None:
            if not self._hub.may_use_assistant(self.pc):
                self._lent = {}
                self._talk.stop()
                self._speech.stop()
            self._share()
            self._assist_due = True

    @callback
    def _device(self, ref: Any) -> SharedDevice | None:
        """Return a device that this PC may see and set."""
        return (self._devices.get(ref) or self._lent.get(ref)) if isinstance(ref, str) else None

    @callback
    def _lend(self, entities: list[str], named: list[str]) -> list[str]:
        """Let the PC set what its assistant has just set. Return what it calls those devices.

        `named`: those the assistant says it has set, and not only what changed along with them.
        """
        shared = {d.entity_id: d for d in self._devices.values()}
        if self._closing is not None or not self._hub.may_use_assistant(self.pc):
            return []
        found = [d for e in entities if (d := shared.get(e) or lendable(self._hass, e))]
        # (a group stands for what is in it)
        states = [self._hass.states.get(d.entity_id) for d in found]
        inside = {e for s in states if s for e in s.attributes.get(ATTR_ENTITY_ID) or ()}
        found = [d for d in found if d.entity_id in shared or d.entity_id not in inside]
        # (nor what a device is built on)
        behind = [
            d for d in found if d.kind in HELPERS and d.entity_id not in shared and d.entity_id not in named
        ]
        if len(behind) < len(found):
            found = [d for d in found if d not in behind]
        for d in found:
            if d.entity_id not in shared:
                self._lent.pop(d.ref, None)
                self._lent[d.ref] = d
                self._devices_due[d.ref] = None
        for ref in list(self._lent)[:-MOST_LENT]:
            del self._lent[ref]
        self._track()
        return [d.ref for d in found]

    @callback
    def _track(self) -> None:
        """Listen to the devices this PC knows."""
        entities = {d.entity_id: ref for ref, d in (self._lent | self._devices).items()}
        if entities == self._by_entity:
            return
        if self._untrack:
            self._untrack()
        self._untrack = (
            async_track_state_change_event(self._hass, list(entities), self._state_changed)
            if entities
            else None
        )
        self._by_entity = entities

    @callback
    def _share(self) -> None:
        rooms = rooms_for(self._hass, self._hub.entry, self.pc)
        devices = {d.ref: d for room in rooms for d in room.devices}
        registry = er.async_get(self._hass)
        # (one may have been shared, renamed or removed since)
        self._lent = {ref: d for ref in self._lent if ref not in devices and (d := resolve(registry, ref))}
        if rooms != self._rooms:
            self._rooms_due = True
        else:
            # a name may be new
            self._devices_due.update(dict.fromkeys((*devices, *self._lent)))
        self._rooms, self._devices = rooms, devices
        self._track()
        self._watches.keep(devices)
        self._wake.set()

    @callback
    def _state_changed(self, event: Event[EventStateChangedData]) -> None:
        if ref := self._by_entity.get(event.data["entity_id"]):
            self._devices_due[ref] = None
            if ref in self._devices and self._devices[ref].kind == "media_player":
                # who can play with whom may have changed
                self._devices_due.update(
                    {r: None for r, d in self._devices.items() if d.kind == "media_player"}
                )
            self._wake.set()

    def _describe(self, device: SharedDevice) -> dict[str, Any]:
        out = describe(
            self._hass,
            device.kind,
            device_name(self._hass, device.entity_id),
            self._hass.states.get(device.entity_id),
        )
        state = self._hass.states.get(device.entity_id)
        if state and state.state in LASTING:
            # since when it is open, for a card that says so
            out["since"] = state.last_changed.timestamp()
        if device.kind == "event" and (rang := when(state)):
            out["since"] = rang
        if device.ref not in self._devices:
            # (no shared room says where it is)
            if room := area_name(self._hass, device.entity_id):
                out["room"] = room
        elif device.kind == "media_player":
            out |= describe_group(self._hass, device, self._devices)
        return out

    def _next_messages(self, sent: dict[str, dict[str, Any]]) -> list[dict[str, Any]]:
        """Take what is due. `sent`: what the PC knows already."""
        out: list[dict[str, Any]] = []
        if self._rooms_due:
            sent.clear()
            sent.update({ref: self._describe(d) for ref, d in (self._devices | self._lent).items()})
            out.append(
                {
                    "type": "rooms",
                    "rooms": [
                        {
                            "id": r.room_id,
                            "name": r.name,
                            "icon": r.icon,
                            "devices": [d.ref for d in r.devices],
                        }
                        for r in self._rooms
                    ],
                    "devices": {ref: with_age(d) for ref, d in sent.items()},
                }
            )
        else:
            for ref in self._devices_due:
                if (device := self._device(ref)) is None:
                    continue
                now = self._describe(device)
                if sent.get(ref) != now:
                    sent[ref] = now
                    out.append({"type": "state", "id": ref, "device": with_age(now)})
        self._rooms_due = False
        self._devices_due = {}
        # (after the devices: an answer of the assistant is about how they are now)
        out += self._replies
        self._replies = []
        if self._assist_due:
            self._assist_due = False
            may = self._hub.may_use_assistant(self.pc)
            typed, spoken = offers(self._hass) if may else (False, False)
            now = {"type": "assist", "on": typed, "voice": spoken, "speaks": may and has_voice(self._hass)}
            if self._assist_sent != now:
                self._assist_sent = now
                out.append(now)
        return out

    async def _write(self, reader: asyncio.Task[None]) -> None:
        sent: dict[str, dict[str, Any]] = {}
        reader.add_done_callback(lambda _: self._wake.set())
        while not reader.done():
            self._wake.clear()
            closing = self._closing
            messages = [{"type": "bye", "reason": closing}] if closing else self._next_messages(sent)
            try:
                async with asyncio.timeout(SEND_TIMEOUT):
                    for message in messages:
                        await self._ws.send_json(message)
                # (video piece by piece, so that everything else goes before the next one)
                if not closing and (piece := self._outbox.take()):
                    async with asyncio.timeout(SEND_TIMEOUT):
                        await self._ws.send_bytes(piece)
                    continue
            except TimeoutError, ConnectionError:
                return
            if closing:
                return
            await self._wake.wait()

    async def _read(self) -> None:
        async for msg in self._ws:
            if msg.type is WSMsgType.BINARY:
                self._talk.sound(msg.data)
                continue
            if msg.type is not WSMsgType.TEXT:
                return
            try:
                message = msg.json()
            except ValueError:
                return
            if not isinstance(message, dict):
                return
            # an unknown message is from a newer app: not for us
            if message.get("type") == "command":
                self._start(message)
            elif message.get("type") == "picture" and len(self._commands) < MAX_RUNNING_COMMANDS:
                self._run(self._picture(message.get("id")))
            elif message.get("type") == "history" and len(self._commands) < MAX_RUNNING_COMMANDS:
                self._run(self._history(message.get("id")))
            elif message.get("type") == "forecast" and len(self._commands) < MAX_RUNNING_COMMANDS:
                self._run(self._forecast(message.get("id")))
            elif message.get("type") == "watch":
                self._watch(message)
            elif message.get("type") == "pc":
                report = read_report(message)
                if report != self.report:
                    self.report = report
                    self._hub.reported(self)
            elif message.get("type") == "pc_result":
                self._answered(message)
            elif message.get("type") == "notification_answer":
                self._notification_answer(message)
            elif message.get("type") == "assist":
                self._assist(message)
            elif message.get("type") == "speak":
                self._speak(message)
            elif message.get("type") == "timer" and len(self._commands) < MAX_RUNNING_COMMANDS:
                self._run(self._hub.timers.do(self.pc, message))

    @callback
    def _watch(self, message: dict[str, Any]) -> None:
        """Show a shared camera, or no longer."""
        seq, ref = message.get("seq"), message.get("id")
        if type(seq) is not int or not 0 <= seq < 2**32:
            return
        if message.get("stop") is True:
            self._watches.stop(seq)
            return
        device = self._devices.get(ref) if isinstance(ref, str) else None
        if device is None or device.kind != "camera":
            self._say({"type": "watch_over", "seq": seq})
            return
        self._watches.start(seq, device.ref, device.entity_id, message.get("video") is not False)

    @callback
    def _speak(self, message: dict[str, Any]) -> None:
        """Send the sound of a text, in the voice of the assistant."""
        seq, text = message.get("seq"), message.get("text")
        if type(seq) is not int or not 0 <= seq < 2**32:
            return
        if message.get("stop") is True:
            self._speech.stop(seq)
        elif (
            self._closing is None
            and self._hub.may_use_assistant(self.pc)
            and isinstance(text, str)
            and 0 < len(text) <= LONGEST_SPEECH
        ):
            self._speech.say(seq, text)
        else:
            self._speech.refuse(seq)

    @callback
    def _assist(self, message: dict[str, Any]) -> None:
        """Pass a question on to the assistant. Without a number, the PC only wants to know what there is."""
        seq, text = message.get("seq"), message.get("text")
        if type(seq) is not int:
            # (Home Assistant does not tell when its assistant is changed)
            self._assist_due = True
            self._wake.set()
        elif message.get("stop") is True:
            self._talk.stop(seq)
        elif self._closing is not None or not self._hub.may_use_assistant(self.pc):
            refused = "The assistant is not turned on for this PC in Home Assistant"
            self._say({"type": "assist_event", "seq": seq, "event": "failed", "text": refused})
        elif text is None or (isinstance(text, str) and 0 < len(text) <= LONGEST_QUESTION):
            device = self._hub.device_id(self.pc)
            self._talk.ask(seq, text, device, fresh=message.get("fresh") is True)

    @callback
    def _notification_answer(self, message: dict[str, Any]) -> None:
        seq = message.get("seq")
        if type(seq) is not int or self._closing is not None:
            return
        if self._hub.notification_answered(self.pc, message):
            self._reply(seq)
        else:
            self._reply(seq, "refused", "Home Assistant no longer knows this notification")

    @callback
    def _start(self, message: dict[str, Any]) -> None:
        seq = message.get("seq")
        if type(seq) is not int:
            return
        if len(self._commands) >= MAX_RUNNING_COMMANDS:
            self._reply(seq, "busy", "Home Assistant is still busy with earlier requests")
            return
        self._run(self._command(seq, message))

    @callback
    def _run(self, job: Coroutine[Any, Any, None]) -> None:
        task = self._hass.async_create_background_task(job, f"windowsill command {self._name}")
        self._commands.add(task)
        task.add_done_callback(self._commands.discard)

    async def _picture(self, ref: Any) -> None:
        """Send the cover of what a shared media player plays, or what a shared camera sees."""
        device = self._devices.get(ref) if isinstance(ref, str) else None
        if device is not None and device.kind == "camera":
            await self._still(device)
            return
        if device is None or device.kind != "media_player":
            return
        mark = self._describe(device).get("picture")
        component = self._hass.data.get(MEDIA_PLAYERS)
        player = component.get_entity(device.entity_id) if component else None
        if mark is None or player is None:
            return
        data: bytes | None = None
        try:
            async with asyncio.timeout(20):
                data, _ = await player.async_get_media_image()
        except Exception as err:  # noqa: BLE001 - any integration's code runs here
            LOGGER.debug("No picture of %s: %s", device.entity_id, err)
        if data and len(data) <= MAX_PICTURE and ref in self._devices:
            encoded = base64.b64encode(data).decode()
            self._replies.append({"type": "picture", "id": ref, "picture": mark, "data": encoded})
            self._wake.set()

    async def _still(self, device: SharedDevice) -> None:
        data = None
        try:
            data = await still(self._hass, device.entity_id)
        except Exception as err:  # noqa: BLE001 - any integration's code runs here
            LOGGER.debug("No picture of %s: %s", device.entity_id, err or type(err).__name__)
        if device.ref in self._devices:
            encoded = base64.b64encode(data).decode() if data else ""
            self._say({"type": "picture", "id": device.ref, "picture": "camera", "data": encoded})

    async def _history(self, ref: Any) -> None:
        """Send the last day of a shared sensor that shows a number."""
        device = self._devices.get(ref) if isinstance(ref, str) else None
        if device is None or device.kind != "sensor":
            return
        points = None
        try:
            points = await last_day(self._hass, device.entity_id)
        except Exception:  # noqa: BLE001 - the graph is not worth the connection
            LOGGER.exception("No history of %s", device.entity_id)
        if ref in self._devices:
            self._replies.append({"type": "history", "id": ref, "points": points})
            self._wake.set()

    async def _forecast(self, ref: Any) -> None:
        """Send what a shared weather service expects."""
        device = self._devices.get(ref) if isinstance(ref, str) else None
        if device is None or device.kind != "weather":
            return
        found: dict[str, Any] = {"hours": [], "days": []}
        if state := self._hass.states.get(device.entity_id):
            try:
                found = await forecast(self._hass, state)
            except Exception as err:  # noqa: BLE001 - any weather service's code runs here
                LOGGER.warning("No forecast of %s: %s", device.entity_id, err or type(err).__name__)
        if ref in self._devices:
            self._replies.append({"type": "forecast", "id": ref, **found})
            self._wake.set()

    @callback
    def _reply(self, seq: int, error: str | None = None, text: str = "") -> None:
        reply: dict[str, Any] = {"type": "result", "seq": seq, "ok": error is None}
        if error:
            reply |= {"error": error, "message": text}
        self._replies.append(reply)
        self._wake.set()

    async def _command(self, seq: int, message: dict[str, Any]) -> None:
        try:
            calls = self._calls(message)
        except BadCommand as err:
            LOGGER.warning("Refused a request from %s: %s", self._name, err)
            self._reply(seq, "refused", str(err))
            return
        context = Context()
        try:
            for domain, service, data in calls:
                await self._hass.services.async_call(domain, service, data, blocking=True, context=context)
        except HomeAssistantError as err:
            self._reply(seq, "failed", str(err) or "the device did not answer")
        except Exception:  # noqa: BLE001 - any integration's code runs here
            LOGGER.exception("A request from %s failed", self._name)
            self._reply(seq, "failed", "the device did not answer")
        else:
            self._reply(seq)

    def _calls(self, message: dict[str, Any]) -> list[tuple[str, str, dict[str, Any]]]:
        """Return the service calls for a request, all of them on devices this PC may set."""
        action = message.get("action")
        if action == "all_off":
            room = next((r for r in self._rooms if r.room_id == message.get("room")), None)
            if room is None:
                raise BadCommand("no such room")
            by_service: dict[tuple[str, str], list[str]] = {}
            for d in room.devices:
                state = self._hass.states.get(d.entity_id)
                if (
                    (off := KINDS[d.kind].off)
                    and state
                    and self._describe(d).get("on")
                    and (service := off(state))
                ):
                    by_service.setdefault((d.kind, service), []).append(d.entity_id)
            return [(*to, {ATTR_ENTITY_ID: ids}) for to, ids in by_service.items()]
        device = self._device(message.get("id"))
        if device is None:
            raise BadCommand("no such device")
        if device.kind == "media_player" and action == "group" and device.ref in self._devices:
            service, data = group_call(self._hass, device, self._devices, message.get("data", {}))
            return [(device.kind, service, data)]
        service, data = service_call(
            device.kind, self._hass.states.get(device.entity_id), action, message.get("data", {})
        )
        return [(device.kind, service, {**data, ATTR_ENTITY_ID: device.entity_id})]
