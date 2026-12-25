"""Says everything as the same short tone."""

import io
import math
import struct
import wave

from homeassistant.components.tts import Provider


async def async_get_engine(hass, config, discovery_info=None) -> Provider:
    """Return the only one."""
    return Mouth()


class Mouth(Provider):
    """Beeps, or fails when it is asked to."""

    name = "Mouth"
    default_language = "en"
    supported_languages = ["en"]
    supported_options = ["voice"]

    def get_tts_audio(self, message, language, options):
        """Return a second of sound."""
        if message == "fail":
            return None, None
        tone = [int(9000 * math.sin(i / 8)) for i in range(16000)]
        with wave.open(out := io.BytesIO(), "wb") as sound:
            sound.setnchannels(1)
            sound.setsampwidth(2)
            sound.setframerate(16000)
            sound.writeframes(struct.pack(f"<{len(tone)}h", *tone))
        return "wav", out.getvalue()
