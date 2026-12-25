"""Plays the same song for ever."""

import base64
from typing import ClassVar

from homeassistant.components.media_player import (
    MediaPlayerEntity,
    MediaPlayerEntityFeature as Can,
    MediaPlayerState,
)
from homeassistant.util.dt import utcnow

# 2 x 2 pixels, red
COVER = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEElEQVR4nGP4z8AARAwQCgAf7gP9i18U1AAAAABJRU5ErkJggg=="
)


async def async_setup_platform(hass, config, async_add_entities, discovery_info=None) -> None:
    """Add the player."""
    async_add_entities([Player(), Speaker("Patio"), Speaker("Porch")])


class Speaker(MediaPlayerEntity):
    """Can play with others like it."""

    _attr_should_poll = False
    _attr_volume_level = 0.3
    _attr_supported_features = Can.PLAY | Can.PAUSE | Can.VOLUME_SET | Can.GROUPING
    all: ClassVar[dict[str, Speaker]] = {}

    def __init__(self, name) -> None:
        """Start silent and alone."""
        self._attr_name = name
        self._attr_unique_id = name.lower()
        self._attr_state = MediaPlayerState.IDLE

    async def async_added_to_hass(self) -> None:
        """Be known to the others."""
        self.all[self.entity_id] = self

    def _now(self, **values) -> None:
        for name, value in values.items():
            setattr(self, "_attr_" + name, value)
        self.async_write_ha_state()

    async def async_media_play(self) -> None:
        """Play a song from its second minute on."""
        self._now(
            state=MediaPlayerState.PLAYING,
            media_title="Slow Orchard",
            media_artist="June Avenue",
            media_duration=187,
            media_position=60,
            media_position_updated_at=utcnow(),
        )

    async def async_media_pause(self) -> None:
        """Pause."""
        self._now(state=MediaPlayerState.PAUSED)

    async def async_set_volume_level(self, volume) -> None:
        """Louder or quieter."""
        self._now(volume_level=volume)

    async def async_join_players(self, group_members) -> None:
        """Lead them."""
        members = [self.entity_id, *group_members]
        for member in members:
            self.all[member]._now(group_members=members)

    async def async_unjoin_player(self) -> None:
        """Leave, which ends a group of two."""
        for member in self._attr_group_members or []:
            self.all[member]._now(group_members=[member])


class Player(MediaPlayerEntity):
    """Always playing, until it is turned off."""

    _attr_name = "Hi-Fi"
    _attr_unique_id = "hi_fi"
    _attr_should_poll = False
    _attr_state = MediaPlayerState.PLAYING
    _attr_media_title = "Harbor Lights"
    _attr_media_artist = "The Piers"
    _attr_media_image_hash = "abc"
    _attr_is_volume_muted = False
    _attr_volume_level = 0.5
    _attr_supported_features = (
        Can.TURN_ON
        | Can.TURN_OFF
        | Can.PLAY
        | Can.PAUSE
        | Can.NEXT_TRACK
        | Can.PREVIOUS_TRACK
        | Can.VOLUME_SET
        | Can.VOLUME_MUTE
    )

    async def async_get_media_image(self):
        """Return the cover."""
        return COVER, "image/png"

    def _now(self, **values) -> None:
        for name, value in values.items():
            setattr(self, "_attr_" + name, value)
        self.async_write_ha_state()

    async def async_turn_on(self) -> None:
        """Turn on."""
        self._now(state=MediaPlayerState.PLAYING)

    async def async_turn_off(self) -> None:
        """Turn off."""
        self._now(state=MediaPlayerState.OFF)

    async def async_media_play(self) -> None:
        """Play."""
        self._now(state=MediaPlayerState.PLAYING)

    async def async_media_pause(self) -> None:
        """Pause."""
        self._now(state=MediaPlayerState.PAUSED)

    async def async_media_next_track(self) -> None:
        """Another song."""
        self._now(media_title="Paper Planes")

    async def async_media_previous_track(self) -> None:
        """The first song."""
        self._now(media_title="Harbor Lights")

    async def async_set_volume_level(self, volume) -> None:
        """Louder or quieter."""
        self._now(volume_level=volume)

    async def async_mute_volume(self, mute) -> None:
        """Silent or not."""
        self._now(is_volume_muted=mute)
