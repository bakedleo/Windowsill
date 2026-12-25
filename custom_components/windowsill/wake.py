"""Waking a PC through the network. Home Assistant does it by itself: the PC is off."""

import asyncio
import socket

from homeassistant.components import network
from homeassistant.core import HomeAssistant, callback
from homeassistant.exceptions import HomeAssistantError

from .const import CONF_ADAPTERS
from .hub import Hub

PORT = 9
EVERYBODY = "255.255.255.255"


@callback
def adapters(hub: Hub, pc: str) -> list[str]:
    """Return the addresses of the network adapters the PC told while it was on."""
    subentry = hub.entry.subentries.get(pc)
    return list(subentry.data.get(CONF_ADAPTERS, ())) if subentry else []


def packet(adapter: str) -> bytes:
    """Return the "magic packet" that a network adapter waits for."""
    return b"\xff" * 6 + bytes.fromhex(adapter.replace(":", "")) * 16


def _send(addresses: list[str], where: list[str]) -> bool:
    sent = False
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sender:
        sender.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
        for address in addresses:
            for network_address in where:
                try:
                    sender.sendto(packet(address), (network_address, PORT))
                except OSError:
                    # (a network that is down; another may do)
                    continue
                sent = True
    return sent


async def wake(hass: HomeAssistant, hub: Hub, pc: str) -> None:
    """Wake a PC. Whether it does nobody knows until it connects."""
    if not (known := adapters(hub, pc)):
        raise HomeAssistantError(
            'The PC has not told how to wake it. Turn on "Wake this PC" there, in Windowsill under'
            " Settings > This PC, while it is connected"
        )
    where = {str(address) for address in await network.async_get_ipv4_broadcast_addresses(hass)}
    places = sorted(where | {EVERYBODY})
    # (nobody confirms such a packet, and one may get lost)
    for again in range(3):
        if again:
            await asyncio.sleep(0.2)
        if not await hass.async_add_executor_job(_send, known, places):
            raise HomeAssistantError("Home Assistant cannot reach its network")
