"""One PC's talk with Home Assistant's own assistant, typed or spoken.

The assistant reaches whatever Home Assistant lets it reach, not only what is shared with the PC. So a PC
may use it only after that was turned on for the PC, in Home Assistant.
"""

import asyncio
from collections.abc import AsyncGenerator, Callable
from typing import Any

from homeassistant.const import EVENT_STATE_CHANGED
from homeassistant.core import Context, Event, EventStateChangedData, HomeAssistant, callback
from homeassistant.helpers import chat_session
from homeassistant.loader import IntegrationNotLoaded, async_get_loaded_integration

from .const import LOGGER

LONGEST_QUESTION = 2000
# Asking an assistant on the internet that looks at a few things first takes a while.
TIMEOUT = 180
# 16-bit numbers, 16000 a second. Nobody gives a command for longer than this.
MOST_SOUND = 60 * 32_000
# While somebody speaks, what was said so far is turned into text again and again, with such a pause. One
# that takes longer than SLOW seconds was the last: this Home Assistant has enough to do with the question.
PAUSE = 0.7
SLOW = 1.5

_TROUBLE = {
    "stt-no-text-recognized": "Nothing was understood",
    "stt-provider-missing": "Home Assistant cannot turn speech into text at the moment",
    "stt-stream-failed": "Home Assistant could not turn the speech into text",
    "intent-not-supported": "The assistant chosen in Home Assistant is not there",
    "intent-agent-not-found": "The assistant chosen in Home Assistant is not there",
}
_NO_ANSWER = "The assistant did not answer"

type Send = Callable[[dict[str, Any]], None]
# What a PC calls those of these entities that it can set, now that the assistant has set them for it. The
# second list: those of them that the assistant names itself. (The others changed along with them.)
type Lend = Callable[[list[str], list[str]], list[str]]


@callback
def offers(hass: HomeAssistant) -> tuple[bool, bool]:
    """Return whether there is an assistant to type to, and whether it understands speech."""
    if "assist_pipeline" not in hass.config.components:
        return False, False
    # (Home Assistant need not have it)
    from homeassistant.components.assist_pipeline import (  # noqa: PLC0415
        PipelineNotFound,
        async_get_pipeline,
    )

    try:
        return True, async_get_pipeline(hass).stt_engine is not None
    except PipelineNotFound:
        return False, False


@callback
def _local_engine(hass: HomeAssistant, engine_id: str) -> Any:
    """Return what turns speech into text, unless it works on the internet: each try may cost money there."""
    from homeassistant.components import stt  # noqa: PLC0415

    engine = stt.async_get_speech_to_text_engine(hass, engine_id)
    platform = getattr(engine, "platform", None)
    # (an old-style one goes by the name of its integration)
    domain = engine_id if platform is None else platform.platform_name
    try:
        works = async_get_loaded_integration(hass, domain).iot_class or ""
    except IntegrationNotLoaded:
        return None
    return engine if works.startswith("local") else None


@callback
def _acted_on(response: Any) -> list[str]:
    """Return the entities that an answer of Home Assistant's own commands says it has set."""
    if not isinstance(response, dict) or response.get("response_type") != "action_done":
        return []
    data = response.get("data")
    done = data.get("success") if isinstance(data, dict) else None
    targets = [t for t in done or () if isinstance(t, dict) and t.get("type") == "entity"]
    return [t["id"] for t in targets if isinstance(t.get("id"), str)]


async def _pieces(sound: bytes) -> AsyncGenerator[bytes]:
    for at in range(0, len(sound), 32_000):
        yield sound[at : at + 32_000]


class Talk:
    """What a connected PC says to the assistant. One question at a time: a new one ends the one before."""

    def __init__(self, hass: HomeAssistant, send: Send, lend: Lend) -> None:
        """Start without a conversation."""
        self._hass = hass
        self._send = send
        self._lend = lend
        self._conversation: str | None = None
        self._seq = 0
        self._task: asyncio.Task[None] | None = None
        self._sound: asyncio.Queue[bytes] | None = None
        self._heard = bytearray()

    @callback
    def ask(self, seq: int, text: str | None, device_id: str | None, fresh: bool) -> None:
        """Pass on a question. Without a text it is spoken, and `sound` brings it."""
        self.stop()
        if fresh:
            self._conversation = None
        self._seq = seq
        sound = None
        if text is None:
            sound = self._sound = asyncio.Queue()
            self._heard = bytearray()
        self._task = self._hass.async_create_background_task(
            self._run(seq, text, sound, device_id), "windowsill assistant"
        )

    @callback
    def sound(self, data: bytes) -> None:
        """Take a piece of what is spoken. An empty one is the end."""
        if self._sound is None:
            return
        self._heard += data
        if len(self._heard) > MOST_SOUND:
            data = b""
        self._sound.put_nowait(data)
        if not data:
            self._sound = None

    @callback
    def stop(self, seq: int | None = None) -> None:
        """Give up on the question, or on this one if it is still the last."""
        if self._task is None or (seq is not None and seq != self._seq):
            return
        self._task.cancel()
        self._task = None
        self._sound = None

    async def _run(
        self, seq: int, text: str | None, sound: asyncio.Queue[bytes] | None, device_id: str | None
    ) -> None:
        over = False

        def say(event: str, **more: Any) -> None:
            nonlocal over
            if not over and seq == self._seq:
                over = event in ("answer", "failed")
                self._send({"type": "assist_event", "seq": seq, "event": event, **more})

        try:
            async with asyncio.timeout(TIMEOUT):
                await self._pipeline(say, text, sound, device_id)
            say("failed", text=_NO_ANSWER)
        except TimeoutError:
            say("failed", text=_NO_ANSWER)
        except Exception:  # noqa: BLE001 - any assistant's code runs here
            LOGGER.exception("The assistant failed")
            say("failed", text=_NO_ANSWER)

    async def _hear(self, say: Callable[..., None], heard: bytearray, engine_id: str, metadata: Any) -> None:
        """Say what was understood so far, until this is cancelled. The pipeline says it only at the end."""
        engine = _local_engine(self._hass, engine_id)
        if engine is None:
            return
        loop = self._hass.loop
        known, last, pause = 0, "", PAUSE
        while True:
            await asyncio.sleep(pause)
            if len(heard) == known:
                continue
            known = len(heard)
            begun = loop.time()
            try:
                result = await engine.async_process_audio_stream(metadata, _pieces(bytes(heard)))
            except Exception as err:  # noqa: BLE001 - the question itself goes on
                LOGGER.debug("No text while somebody speaks: %s", err)
                return
            took = loop.time() - begun
            text = (result.text or "").strip()
            if text and text != last:
                last = text
                say("hearing", text=text)
            if took > SLOW:
                LOGGER.debug("Text while somebody speaks takes too long: %.1f s", took)
                return
            pause = max(PAUSE, took * 2)

    async def _pipeline(
        self,
        say: Callable[..., None],
        text: str | None,
        sound: asyncio.Queue[bytes] | None,
        device_id: str | None,
    ) -> None:
        from homeassistant.components import stt  # noqa: PLC0415
        from homeassistant.components.assist_pipeline import (  # noqa: PLC0415
            AudioSettings,
            PipelineEvent,
            PipelineEventType as Event,
            PipelineInput,
            PipelineRun,
            PipelineStage,
            async_get_pipeline,
        )

        async def stream() -> AsyncGenerator[bytes]:
            while sound is not None and (piece := await sound.get()):
                yield piece

        hearing: asyncio.Task[None] | None = None
        context = Context()
        # The devices the assistant has set, in this order. (A script it runs has the same context.)
        changed: dict[str, None] = {}
        named: dict[str, None] = {}

        @callback
        def set_by_it(event: Event[EventStateChangedData]) -> None:
            if event.context.id == context.id:
                changed[event.data["entity_id"]] = None

        @callback
        def listened() -> None:
            self._sound = None
            if hearing is not None:
                hearing.cancel()

        @callback
        def happened(event: PipelineEvent) -> None:
            data = event.data or {}
            if event.type is Event.STT_VAD_END:
                listened()
                say("listened")
            elif event.type is Event.STT_END:
                listened()
                say("heard", text=data["stt_output"]["text"])
            elif event.type is Event.INTENT_PROGRESS:
                delta = data.get("chat_log_delta") or {}
                if delta.get("role") == "tool_result":
                    result = delta.get("result")
                    named.update(
                        dict.fromkeys(_acted_on(result.get("data") if isinstance(result, dict) else None))
                    )
                    changed.update(named)
                if delta.get("role") == "assistant":
                    say("part", text="", first=True)
                if isinstance(delta.get("content"), str) and delta.get("role", "assistant") == "assistant":
                    say("part", text=delta["content"], first=False)
            elif event.type is Event.INTENT_END:
                output = data["intent_output"]
                self._conversation = output.get("conversation_id")
                speech = output["response"].get("speech", {}).get("plain", {}).get("speech") or ""
                named.update(dict.fromkeys(_acted_on(output["response"])))
                changed.update(named)
                say(
                    "answer",
                    text=speech,
                    more=output.get("continue_conversation") is True,
                    changed=self._lend(list(changed), list(named)),
                )
            elif event.type is Event.ERROR:
                LOGGER.debug("The assistant: %s", data)
                say("failed", text=_TROUBLE.get(data.get("code", ""), _NO_ANSWER))

        pipeline = async_get_pipeline(self._hass)
        spoken: dict[str, Any] = {"intent_input": text}
        if text is None:
            metadata = stt.SpeechMetadata(
                language=pipeline.stt_language or pipeline.language,
                format=stt.AudioFormats.WAV,
                codec=stt.AudioCodecs.PCM,
                bit_rate=stt.AudioBitRates.BITRATE_16,
                sample_rate=stt.AudioSampleRates.SAMPLERATE_16000,
                channel=stt.AudioChannels.CHANNEL_MONO,
            )
            spoken = {"stt_stream": stream(), "stt_metadata": metadata}
            if pipeline.stt_engine is not None:
                hearing = self._hass.async_create_background_task(
                    self._hear(say, self._heard, pipeline.stt_engine, metadata), "windowsill hearing"
                )
        unlisten = self._hass.bus.async_listen(EVENT_STATE_CHANGED, set_by_it)
        try:
            with chat_session.async_get_chat_session(self._hass, self._conversation, context=None) as session:
                run = PipelineRun(
                    self._hass,
                    context=context,
                    pipeline=pipeline,
                    start_stage=PipelineStage.INTENT if text is not None else PipelineStage.STT,
                    end_stage=PipelineStage.INTENT,
                    event_callback=happened,
                    audio_settings=AudioSettings(),
                )
                await PipelineInput(run=run, session=session, device_id=device_id, **spoken).execute(
                    validate=True
                )
        finally:
            unlisten()
            if hearing is not None:
                hearing.cancel()
