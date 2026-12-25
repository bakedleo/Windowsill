"""Understands one sentence, whatever is said. Only silence is nothing."""

from homeassistant.components.stt import (
    AudioBitRates,
    AudioChannels,
    AudioCodecs,
    AudioFormats,
    AudioSampleRates,
    Provider,
    SpeechResult,
    SpeechResultState,
)


async def async_get_engine(hass, config, discovery_info=None) -> Provider:
    """Return the only one."""
    return Ears()


class Ears(Provider):
    """Hears that the heater should be turned on."""

    name = "Ears"
    supported_languages = ["en"]
    supported_formats = [AudioFormats.WAV]
    supported_codecs = [AudioCodecs.PCM]
    supported_bit_rates = [AudioBitRates.BITRATE_16]
    supported_sample_rates = [AudioSampleRates.SAMPLERATE_16000]
    supported_channels = [AudioChannels.CHANNEL_MONO]

    async def async_process_audio_stream(self, metadata, stream) -> SpeechResult:
        """Listen to the end."""
        heard = b"".join([piece async for piece in stream])
        return SpeechResult("Turn on the heater" if any(heard) else "", SpeechResultState.SUCCESS)
