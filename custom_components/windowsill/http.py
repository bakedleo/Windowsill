"""The two addresses the Windows app talks to."""

import asyncio
from http import HTTPStatus
import re
from typing import Any

from aiohttp import WSMsgType, web
from homeassistant.config_entries import ConfigEntryState
from homeassistant.core import HomeAssistant, callback
from homeassistant.helpers.http import KEY_HASS, HomeAssistantView

from .connection import Connection
from .const import DOMAIN, LOGGER, PROTOCOL
from .hub import Hub
from .link import Background
from .names import name_of

AUTH_TIMEOUT = 10
MAX_MESSAGE = 16 * 1024
PC_ID = re.compile(r"[0-9a-f]{32}")
# How the service of a PC says hello. Up to 0.16 nothing answers to it, so it can never push the app out.
SERVICE = "auth_service"
CODE = re.compile(r"[0-9]{6}")


@callback
def _hub(hass: HomeAssistant) -> Hub | None:
    for entry in hass.config_entries.async_entries(DOMAIN):
        if entry.state is ConfigEntryState.LOADED:
            return entry.runtime_data
    return None


def _clean_name(name: Any) -> str | None:
    if not isinstance(name, str):
        return None
    name = "".join(c for c in name if c.isprintable()).strip()[:64]
    return name or None


class PairView(HomeAssistantView):
    """Trades a one-time code for a key."""

    url = "/api/windowsill/pair"
    name = "api:windowsill:pair"
    requires_auth = False
    max_body_size = 4096

    async def post(self, request: web.Request) -> web.Response:
        """Handle a PC that shows a code."""
        if (hub := _hub(request.app[KEY_HASS])) is None:
            return self._refuse("not_ready", HTTPStatus.SERVICE_UNAVAILABLE)
        try:
            body = await request.json()
        except ValueError:
            return self._refuse("bad_request", HTTPStatus.BAD_REQUEST)
        if not isinstance(body, dict):
            return self._refuse("bad_request", HTTPStatus.BAD_REQUEST)
        if body.get("protocol") != PROTOCOL:
            return self._refuse("version", HTTPStatus.CONFLICT, integration_version=hub.version)
        pc_id, name, code = body.get("pc_id"), _clean_name(body.get("name")), body.get("code")
        if (
            not isinstance(pc_id, str)
            or not PC_ID.fullmatch(pc_id)
            or name is None
            or not isinstance(code, str)
            or not CODE.fullmatch(code)
        ):
            return self._refuse("bad_request", HTTPStatus.BAD_REQUEST)
        if (pairing := hub.pairing.redeem(code)) is None:
            LOGGER.warning("A wrong or expired pairing code came from %s", request.remote)
            return self._refuse("bad_code", HTTPStatus.FORBIDDEN)
        key = hub.pair(pairing, pc_id, name)
        return self.json(
            {
                "key": key,
                "home": hub.hass.config.location_name,
                "protocol": PROTOCOL,
                "integration_version": hub.version,
            }
        )

    def _refuse(self, error: str, status: HTTPStatus, **more: str) -> web.Response:
        return self.json({"error": error, **more}, status)


class SocketView(HomeAssistantView):
    """The connection a paired PC keeps open."""

    url = "/api/windowsill/ws"
    name = "api:windowsill:ws"
    requires_auth = False

    async def get(self, request: web.Request) -> web.WebSocketResponse:
        """Let a PC in when it shows its key."""
        ws = web.WebSocketResponse(heartbeat=25, max_msg_size=MAX_MESSAGE)
        await ws.prepare(request)
        hub = _hub(request.app[KEY_HASS])
        hello = await self._first_message(ws)
        if hello is None:
            await ws.close()
            return ws
        if hub is None:
            return await self._refuse(ws, "not_ready", None)
        if hello.get("protocol") != PROTOCOL:
            return await self._refuse(ws, "version", hub)
        pc_id, key = hello.get("pc_id"), hello.get("key")
        pc = hub.authenticate(pc_id, key) if isinstance(pc_id, str) and isinstance(key, str) else None
        if pc is None:
            LOGGER.warning("A PC with an unknown key tried to connect from %s", request.remote)
            return await self._refuse(ws, "not_paired", hub)
        kind = Background if hello["type"] == SERVICE else Connection
        connection = kind(hub, pc.subentry_id, name_of(pc), ws)
        try:
            await ws.send_json(
                {
                    "type": "auth_ok",
                    "protocol": PROTOCOL,
                    "integration_version": hub.version,
                    "home": hub.hass.config.location_name,
                    "pc_name": name_of(pc),
                }
            )
        except ConnectionError:
            return ws
        # The PC may have been removed, or the integration stopped, while that was sent.
        if _hub(hub.hass) is hub and hub.authenticate(pc_id, key) is not None:
            await connection.run()
        else:
            await ws.close()
        return ws

    async def _first_message(self, ws: web.WebSocketResponse) -> dict[str, Any] | None:
        try:
            async with asyncio.timeout(AUTH_TIMEOUT):
                msg = await ws.receive()
            hello = msg.json() if msg.type is WSMsgType.TEXT else None
        except TimeoutError, ValueError:
            return None
        if not isinstance(hello, dict) or hello.get("type") not in ("auth", SERVICE):
            return None
        return hello

    async def _refuse(self, ws: web.WebSocketResponse, reason: str, hub: Hub | None) -> web.WebSocketResponse:
        try:
            await ws.send_json(
                {
                    "type": "auth_invalid",
                    "reason": reason,
                    "protocol": PROTOCOL,
                    "integration_version": hub.version if hub else None,
                }
            )
            await ws.close()
        except ConnectionError:
            pass
        return ws
