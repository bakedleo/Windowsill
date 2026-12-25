"""What a shared camera sees, for as long as a PC looks at it."""

import asyncio
from collections import deque
from collections.abc import Callable
import contextlib
import struct
from typing import TYPE_CHECKING, Any

from homeassistant.core import HomeAssistant, callback
from homeassistant.exceptions import HomeAssistantError

from .const import LOGGER

if TYPE_CHECKING:
    from homeassistant.components.stream import Stream

# Of one PC at a time
MAX_WATCHES = 3
# What a piece of a message holds: its kind and the number of the watch come before it
HEAD = struct.Struct("<BI")
INIT, PART, PICTURE = 1, 2, 3
# (more of the same message follows)
MORE = 0x80
# Small enough that a slow connection still gets each through in time, and that a command goes in between
PIECE = 64 * 1024
# So much waits for a slow connection; then the video jumps to the next whole picture
MAX_WAITING = 8_000_000
MAX_STILL = 5_000_000
STILL_WIDTH, STILL_HEIGHT = 1280, 720
STILL_TIMEOUT = 10
# How long the video may take to begin, and to go on
PATIENCE = 12
# At least so long from one picture to the next
STILL_EVERY = 1.0
STILL_TRIES = 3


async def still(hass: HomeAssistant, entity_id: str) -> bytes:
    """Return one picture of a camera."""
    # (only now: it brings more along than most homes need for Windowsill)
    from homeassistant.components.camera import async_get_image  # noqa: PLC0415

    if "camera" not in hass.config.components:
        raise HomeAssistantError("there are no cameras")
    image = await async_get_image(hass, entity_id, STILL_TIMEOUT, STILL_WIDTH, STILL_HEIGHT)
    if len(image.content) > MAX_STILL:
        raise HomeAssistantError("the picture is too large")
    return image.content


class Outbox:
    """Video that waits to be sent, in pieces."""

    def __init__(self, wake: Callable[[], None]) -> None:
        """Start empty. `wake` is called when there is something to send."""
        self._wake = wake
        self._pieces: deque[tuple[int, bytes]] = deque()
        self._waiting = 0

    @callback
    def put(self, seq: int, kind: int, data: bytes) -> None:
        """Queue a message."""
        for at in range(0, len(data), PIECE):
            more = MORE if at + PIECE < len(data) else 0
            piece = HEAD.pack(kind | more, seq) + data[at : at + PIECE]
            self._pieces.append((seq, piece))
            self._waiting += len(piece)
        self._wake()

    @property
    def full(self) -> bool:
        """Whether the connection cannot keep up."""
        return self._waiting > MAX_WAITING

    @callback
    def take(self) -> bytes | None:
        """Return the next piece to send."""
        if not self._pieces:
            return None
        _, piece = self._pieces.popleft()
        self._waiting -= len(piece)
        return piece

    @callback
    def forget(self, seq: int) -> None:
        """Drop what waits of a watch that is over."""
        self._pieces = deque(p for p in self._pieces if p[0] != seq)
        self._waiting = sum(len(p[1]) for p in self._pieces)


class Watches:
    """The cameras a PC looks at right now."""

    def __init__(self, hass: HomeAssistant, outbox: Outbox, say: Callable[[dict[str, Any]], None]) -> None:
        """Look at nothing yet."""
        self._hass = hass
        self._outbox = outbox
        self._say = say
        self._running: dict[int, tuple[str, asyncio.Task[None]]] = {}

    @callback
    def start(self, seq: int, ref: str, entity_id: str, video: bool) -> None:
        """Send what a camera sees. Without `video`, only one picture after the other."""
        if seq in self._running or len(self._running) >= MAX_WATCHES:
            self._over(seq)
            return
        task = self._hass.async_create_background_task(
            self._watch(seq, entity_id, video), f"windowsill watch {entity_id}"
        )
        self._running[seq] = (ref, task)

    @callback
    def stop(self, seq: int) -> None:
        """Look at a camera no longer."""
        if found := self._running.pop(seq, None):
            found[1].cancel()
            self._outbox.forget(seq)

    @callback
    def keep(self, refs: Any) -> None:
        """Stop with every camera that is not among these."""
        for seq in [seq for seq, (ref, _) in self._running.items() if ref not in refs]:
            self.stop(seq)
            self._over(seq)

    @callback
    def _over(self, seq: int) -> None:
        self._say({"type": "watch_over", "seq": seq})

    async def _watch(self, seq: int, entity_id: str, video: bool) -> None:
        try:
            if video and (stream := await self._open(entity_id)):
                await self._video(seq, stream)
                LOGGER.debug("No video of %s: going on with pictures", entity_id)
            await self._stills(seq, entity_id)
        except Exception as err:  # noqa: BLE001 - any integration's code runs here
            LOGGER.debug("Cannot watch %s: %s", entity_id, err or type(err).__name__)
        # (a watch that was stopped does not come here)
        self._running.pop(seq, None)
        self._over(seq)

    async def _open(self, entity_id: str) -> Stream | None:
        """Return a stream of our own, which ends when the PC looks away. None: this camera has only pictures."""
        if not {"camera", "stream"} <= self._hass.config.components:
            return None
        from homeassistant.components.camera import (  # noqa: PLC0415
            CameraEntityFeature,
            DynamicStreamSettings,
        )
        from homeassistant.components.camera.helper import get_camera_from_entity_id  # noqa: PLC0415
        from homeassistant.components.stream import create_stream  # noqa: PLC0415

        try:
            camera = get_camera_from_entity_id(self._hass, entity_id)
            if CameraEntityFeature.STREAM not in camera.supported_features:
                return None
            async with asyncio.timeout(PATIENCE):
                source = await camera.stream_source()
            if not source:
                return None
            return create_stream(
                self._hass, source, camera.stream_options, DynamicStreamSettings(), f"{entity_id}.windowsill"
            )
        except Exception as err:  # noqa: BLE001 - any integration's code runs here
            LOGGER.debug("No video of %s: %s", entity_id, err or type(err).__name__)
            return None

    async def _video(self, seq: int, stream: Stream) -> None:
        """Send the video. Returns when none comes."""
        output = stream.add_provider("hls")
        try:
            await stream.start()
            # the number of a segment, how many of its parts are sent, and what they began with
            at, sent, init = -1, 0, None
            behind = False
            while True:
                for segment in list(output.get_segments()):
                    if segment.sequence < at:
                        continue
                    if segment.sequence > at:
                        at, sent = segment.sequence, 0
                    for part in segment.parts[sent:]:
                        sent += 1
                        if (behind or init is None) and not part.has_keyframe:
                            continue
                        behind = self._outbox.full
                        if behind:
                            continue
                        if (start := (segment.stream_id, segment.init)) != init:
                            init = start
                            self._outbox.put(seq, INIT, segment.init)
                        self._outbox.put(seq, PART, part.data)
                # (anything that came since the look above has woken nobody: hence only a moment)
                began = self._hass.loop.time()
                while not self._news(output, at, sent):
                    if self._hass.loop.time() - began > PATIENCE:
                        return
                    await output.part_recv(timeout=1)
        finally:
            # (also when this is cancelled)
            self._hass.async_create_task(stream.stop(), "windowsill stop watching")

    @staticmethod
    def _news(output: Any, at: int, sent: int) -> bool:
        last = output.last_segment
        return last is not None and (last.sequence > at and bool(last.parts) or len(last.parts) > sent)

    async def _stills(self, seq: int, entity_id: str) -> None:
        failed = 0
        while failed < STILL_TRIES:
            began = self._hass.loop.time()
            data = None
            with contextlib.suppress(HomeAssistantError, TimeoutError):
                data = await still(self._hass, entity_id)
            failed = 0 if data else failed + 1
            if data and not self._outbox.full:
                self._outbox.put(seq, PICTURE, data)
            await asyncio.sleep(max(0.1, STILL_EVERY - (self._hass.loop.time() - began)))
