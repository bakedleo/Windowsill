"""Two cameras: one with video, one with pictures only."""

from fractions import Fraction
from pathlib import Path
from typing import override

from homeassistant.components.camera import Camera, CameraEntityFeature

SECONDS = 40
FPS = 10


def make_video(path: Path) -> bytes:
    """Write a film of a bar that moves, and return its first picture."""
    import av  # noqa: PLC0415
    import numpy as np  # noqa: PLC0415

    first = b""
    with av.open(str(path), "w", format="mpegts") as film:
        track = film.add_stream("libx264", rate=FPS, options={"g": str(FPS), "preset": "ultrafast"})
        track.width, track.height, track.pix_fmt = 320, 180, "yuv420p"
        for n in range(SECONDS * FPS):
            picture = np.full((180, 320, 3), (40, 90, 160), np.uint8)
            left = n * 4 % 300
            picture[60:120, left : left + 20] = (250, 200, 60)
            frame = av.VideoFrame.from_ndarray(picture, format="rgb24")
            if not first:
                jpeg = av.CodecContext.create("mjpeg", "w")
                jpeg.width, jpeg.height, jpeg.pix_fmt, jpeg.time_base = 320, 180, "yuvj420p", Fraction(1)
                first = b"".join(bytes(p) for p in jpeg.encode(frame.reformat(format="yuvj420p")))
            film.mux(track.encode(frame))
        film.mux(track.encode(None))
    return first


async def async_setup_platform(hass, config, async_add_entities, discovery_info=None) -> None:
    """Add the cameras."""
    path = Path(hass.config.path("film.ts"))
    picture = await hass.async_add_executor_job(make_video, path)
    async_add_entities([Eye("Driveway", picture, str(path)), Eye("Attic", picture, None)])


class Eye(Camera):
    """Shows the film again and again."""

    def __init__(self, name, picture, film) -> None:
        """Take the film, if there is one."""
        super().__init__()
        self._attr_name = name
        self._attr_unique_id = name.lower()
        self._picture = picture
        self._film = film
        if film:
            self._attr_supported_features = CameraEntityFeature.STREAM

    @override
    async def async_camera_image(self, width=None, height=None):
        """Return a picture."""
        return self._picture

    @override
    async def stream_source(self):
        """Return where the film is."""
        return self._film
