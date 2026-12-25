"""Windowsill: rooms from Home Assistant on Windows PCs."""

from pathlib import Path

from homeassistant.components.http import StaticPathConfig
from homeassistant.const import EVENT_HOMEASSISTANT_STOP, Platform
from homeassistant.core import Event, HomeAssistant, callback
from homeassistant.helpers import config_validation as cv
from homeassistant.helpers.typing import ConfigType
from homeassistant.loader import async_get_integration

from . import actions
from .const import DOMAIN
from .http import PairView, SocketView
from .hub import Hub, WindowsillConfigEntry
from .names import list_well
from .notifications import register

CONFIG_SCHEMA = cv.config_entry_only_config_schema(DOMAIN)
CARDS = "/windowsill_cards/timers.js"
PLATFORMS = [
    Platform.BINARY_SENSOR,
    Platform.BUTTON,
    Platform.NOTIFY,
    Platform.NUMBER,
    Platform.SELECT,
    Platform.SENSOR,
    Platform.SWITCH,
]


async def async_setup(hass: HomeAssistant, config: ConfigType) -> bool:
    """Open the addresses for the app, and add the actions. Both work once the integration is added."""
    register(hass)
    actions.register(hass)
    hass.http.register_view(PairView())
    hass.http.register_view(SocketView())
    await _offer_cards(hass)
    return True


async def _offer_cards(hass: HomeAssistant) -> None:
    """Have dashboards know the card with the timers."""
    if "frontend" not in hass.config.components:
        return
    from homeassistant.components.frontend import add_extra_js_url  # noqa: PLC0415

    file = Path(__file__).parent / "www" / "timers.js"
    await hass.http.async_register_static_paths([StaticPathConfig(CARDS, str(file), cache_headers=True)])
    # (a browser keeps it for a month: a new version has to have a new address)
    version = (await async_get_integration(hass, DOMAIN)).version
    add_extra_js_url(hass, f"{CARDS}?{version}")


async def async_setup_entry(hass: HomeAssistant, entry: WindowsillConfigEntry) -> bool:
    """Start the integration."""
    list_well(hass, entry)
    integration = await async_get_integration(hass, DOMAIN)
    hub = Hub(hass, entry, str(integration.version))
    entry.runtime_data = hub
    await hass.config_entries.async_forward_entry_setups(entry, PLATFORMS)
    hub.start()

    @callback
    def stop(_event: Event) -> None:
        hub.stop()

    entry.async_on_unload(hass.bus.async_listen_once(EVENT_HOMEASSISTANT_STOP, stop))
    return True


async def async_unload_entry(hass: HomeAssistant, entry: WindowsillConfigEntry) -> bool:
    """Stop the integration."""
    entry.runtime_data.stop()
    return await hass.config_entries.async_unload_platforms(entry, PLATFORMS)
