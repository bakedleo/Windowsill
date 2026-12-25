"""Turns text into sound for a PC, in the voice of Home Assistant's assistant."""

import asyncio

from homeassistant.core import HomeAssistant, callback
from homeassistant.exceptions import HomeAssistantError

from .const import LOGGER
from .video import Outbox

LONGEST = 2000
TIMEOUT = 60
MAX_SOUND = 40_000_000
MAX_RUNNING = 5
# Kinds of messages, beside those of video.py. The second ends it: 1 when everything was said, 0 when not.
SOUND, OVER = 4, 5


@callback
def has_voice(hass: HomeAssistant) -> bool:
    """Return whether the assistant has a voice."""
    if "assist_pipeline" not in hass.config.components:
        return False
    from homeassistant.components.assist_pipeline import (  # noqa: PLC0415
        PipelineNotFound,
        async_get_pipeline,
    )

    try:
        return async_get_pipeline(hass).tts_engine is not None
    except PipelineNotFound:
        return False


class Speech:
    """What a connected PC wants read out."""

    def __init__(self, hass: HomeAssistant, outbox: Outbox) -> None:
        """Say nothing yet."""
        self._hass = hass
        self._outbox = outbox
        self._running: dict[int, asyncio.Task[None]] = {}

    @callback
    def say(self, seq: int, text: str) -> None:
        """Send the sound of a text."""
        if seq in self._running or len(self._running) >= MAX_RUNNING:
            self.refuse(seq)
            return
        task = self._hass.async_create_background_task(self._run(seq, text), "windowsill speech")
        self._running[seq] = task
        task.add_done_callback(lambda _: self._running.pop(seq, None))

    @callback
    def refuse(self, seq: int) -> None:
        """Say that there is no sound."""
        self._outbox.put(seq, OVER, b"\x00")

    @callback
    def stop(self, seq: int | None = None) -> None:
        """Give up on a text, or on all of them."""
        for one in list(self._running) if seq is None else [seq]:
            if task := self._running.pop(one, None):
                task.cancel()
                self._outbox.forget(one)

    async def _run(self, seq: int, text: str) -> None:
        try:
            async with asyncio.timeout(TIMEOUT):
                await self._speak(seq, text)
        except Exception as err:  # noqa: BLE001 - any voice's code runs here
            LOGGER.warning("Home Assistant could not say something: %s", err or type(err).__name__)
            self.refuse(seq)
        else:
            self._outbox.put(seq, OVER, b"\x01")

    async def _speak(self, seq: int, text: str) -> None:
        from homeassistant.components import tts  # noqa: PLC0415
        from homeassistant.components.assist_pipeline import async_get_pipeline  # noqa: PLC0415

        pipeline = async_get_pipeline(self._hass)
        if pipeline.tts_engine is None:
            raise HomeAssistantError("the assistant has no voice")
        options = {tts.ATTR_PREFERRED_FORMAT: "wav"}
        if pipeline.tts_voice is not None:
            options[tts.ATTR_VOICE] = pipeline.tts_voice
        stream = tts.async_create_stream(self._hass, pipeline.tts_engine, pipeline.tts_language, options)
        stream.async_set_message(text)
        sent = 0
        async for piece in stream.async_stream_result():
            sent += len(piece)
            if sent > MAX_SOUND:
                raise HomeAssistantError("it takes too long")
            self._outbox.put(seq, SOUND, piece)
        if not sent:
            raise HomeAssistantError("the voice made no sound")
