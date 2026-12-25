"""What a notification on a PC can have, and what comes back of it."""

import base64
from collections.abc import Mapping
from dataclasses import dataclass
from datetime import timedelta
from typing import Any
import uuid

from homeassistant.const import Platform
from homeassistant.core import HomeAssistant, callback
from homeassistant.exceptions import HomeAssistantError
from homeassistant.helpers import config_validation as cv
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.service import async_register_platform_entity_service
import probatio

from .const import DOMAIN, LOGGER
from .sharing import rooms_for

SEND = "send_notification"
CLEAR = "clear_notification"
ANNOUNCE = "announce"
SHUT_DOWN = "shut_down"
# Fired when a button is pressed on a PC, or a reply is sent
EVENT_ACTION = "windowsill_notification_action"
REPLY = "reply"
PROGRESS = ("progress", "progress_left", "progress_right")
SOUNDS = ["default", "message", "mail", "reminder", "none"]
# (more do not fit, and the button that sends a reply is one of them)
MAX_BUTTONS = 5
MAX_PICTURE = 5_000_000
MAX_REPLY = 2000
PICTURE_TIMEOUT = 15


def _link(value: Any) -> str:
    """Accept a web address, or a page of Home Assistant that starts with a slash."""
    text = cv.string(value).strip()
    if text.startswith("/") and not text.startswith("//"):
        return text
    if text.lower().startswith(("http://", "https://")):
        return text
    raise probatio.Invalid("has to start with https://, http:// or /")


def _picture(value: Any) -> str:
    """Accept a camera, an image or a web address."""
    text = cv.string(value).strip()
    if text.lower().startswith(("http://", "https://")):
        return text
    if text.startswith(("camera.", "image.")):
        return cv.entity_id(text)
    raise probatio.Invalid("has to be a camera, an image or an address that starts with https:// or http://")


def _few_enough(data: dict[str, Any]) -> dict[str, Any]:
    room = MAX_BUTTONS - (REPLY in data)
    if len(data.get("buttons", [])) > room:
        raise probatio.Invalid(f"There can be {room} buttons at most here")
    return data


def _live_is_whole(data: dict[str, Any]) -> dict[str, Any]:
    if data.get("live") and "tag" not in data:
        raise probatio.Invalid("A live notification needs a tag, by which it is changed and taken away")
    if not data.get("live") and any(key in data for key in PROGRESS):
        raise probatio.Invalid("Only a live notification shows progress")
    return data


_BUTTON = probatio.Schema({probatio.Required("action"): cv.string, probatio.Required("title"): cv.string})
_TAG = probatio.All(cv.string, probatio.Length(min=1, max=200))
SEND_SCHEMA = probatio.All(
    cv.make_entity_service_schema(
        {
            probatio.Required("message"): cv.string,
            probatio.Optional("title"): cv.string,
            probatio.Optional("picture"): _picture,
            probatio.Optional("buttons"): probatio.All(cv.ensure_list, [_BUTTON]),
            probatio.Optional(REPLY): cv.string,
            probatio.Optional("url"): _link,
            probatio.Optional("room"): cv.string,
            probatio.Optional("tag"): _TAG,
            probatio.Optional("sound"): probatio.In(SOUNDS),
            probatio.Optional("icon"): cv.icon,
            probatio.Optional("live", default=False): cv.boolean,
            probatio.Optional("progress"): probatio.All(
                probatio.Coerce(float), probatio.Range(min=0, max=100)
            ),
            probatio.Optional("progress_left"): cv.string,
            probatio.Optional("progress_right"): cv.string,
            probatio.Optional("critical", default=False): cv.boolean,
            probatio.Optional("aloud", default=False): cv.boolean,
        }
    ),
    _few_enough,
    _live_is_whole,
)
ANNOUNCE_SCHEMA = {
    probatio.Required("message"): cv.string,
    probatio.Optional("chime", default=True): cv.boolean,
    probatio.Optional("critical", default=False): cv.boolean,
}
SHUT_DOWN_SCHEMA = {
    probatio.Optional("warning", default=timedelta(minutes=10)): probatio.All(
        cv.time_period, probatio.Range(min=timedelta(minutes=1), max=timedelta(hours=1))
    )
}
CLEAR_SCHEMA = {probatio.Required("tag"): _TAG}


@dataclass(frozen=True)
class Sent:
    """What a PC may answer to a notification."""

    tag: str | None
    actions: frozenset[str]
    reply: bool

    def allows(self, action: Any, reply: Any) -> bool:
        """Whether this is one of the answers that were offered."""
        if reply is not None:
            return self.reply and action == REPLY and isinstance(reply, str)
        return isinstance(action, str) and action in self.actions


@callback
def register(hass: HomeAssistant) -> None:
    """Add the actions."""

    async def send(entity: Any, call: Any) -> None:
        await entity.async_send(call)

    async def clear(entity: Any, call: Any) -> None:
        await entity.async_clear(call)

    async def announce(entity: Any, call: Any) -> None:
        await entity.async_announce(call)

    async def shut_down(entity: Any, call: Any) -> None:
        await entity.async_shut_down(call)

    async_register_platform_entity_service(
        hass, DOMAIN, SHUT_DOWN, entity_domain=Platform.BUTTON, schema=SHUT_DOWN_SCHEMA, func=shut_down
    )
    actions = ((SEND, SEND_SCHEMA, send), (CLEAR, CLEAR_SCHEMA, clear), (ANNOUNCE, ANNOUNCE_SCHEMA, announce))
    for name, schema, func in actions:
        async_register_platform_entity_service(
            hass, DOMAIN, name, entity_domain=Platform.NOTIFY, schema=schema, func=func
        )


async def build(
    hass: HomeAssistant, hub: Any, pc: str, wanted: Mapping[str, Any]
) -> tuple[dict[str, Any], Sent]:
    """Return the message for a PC, and what it may answer."""
    buttons = [dict(b) for b in wanted.get("buttons", [])]
    data: dict[str, Any] = {
        "id": uuid.uuid4().hex,
        "message": wanted["message"],
        "buttons": buttons,
        "sound": wanted.get("sound", "default"),
        "critical": wanted.get("critical", False),
    }
    if wanted.get("aloud"):
        data["aloud"] = True
    if wanted.get("live"):
        # (one that is there already changes without a sound, unless one was asked for)
        data |= {"live": True, "ring": "sound" in wanted}
    data |= {
        key: wanted[key]
        for key in ("title", REPLY, "url", "tag", "icon", *PROGRESS)
        if wanted.get(key) is not None
    }
    if name := wanted.get("room"):
        rooms = rooms_for(hass, hub.entry, pc)
        room = next((r for r in rooms if r.name.casefold() == name.strip().casefold()), None)
        if room:
            data["room"] = room.room_id
        else:
            LOGGER.warning("A notification should open the room %s, which this PC does not have", name)
    if source := wanted.get("picture"):
        try:
            data["picture"] = base64.b64encode(await _fetch(hass, source)).decode()
        except Exception as err:  # noqa: BLE001 - any integration's code runs here
            # (better without the picture than not at all)
            LOGGER.warning("A notification goes out without its picture: %s", err or type(err).__name__)
    sent = Sent(wanted.get("tag"), frozenset(b["action"] for b in buttons), REPLY in data)
    return data, sent


async def _fetch(hass: HomeAssistant, source: str) -> bytes:
    kind = source.split(".")[0]
    if kind in ("camera", "image"):
        if kind not in hass.config.components:
            raise HomeAssistantError(f"there is no {source}")
        # (only now: they bring more along than most homes need for Windowsill)
        if kind == "camera":
            from homeassistant.components.camera import async_get_image  # noqa: PLC0415
        else:
            from homeassistant.components.image import async_get_image  # noqa: PLC0415
        content = (await async_get_image(hass, source, timeout=PICTURE_TIMEOUT)).content
    else:
        session = async_get_clientsession(hass)
        async with session.get(source, timeout=PICTURE_TIMEOUT) as answer:
            answer.raise_for_status()
            content = b""
            async for chunk in answer.content.iter_chunked(65536):
                content += chunk
                if len(content) > MAX_PICTURE:
                    break
    if len(content) > MAX_PICTURE:
        raise HomeAssistantError("the picture is too large")
    return content
