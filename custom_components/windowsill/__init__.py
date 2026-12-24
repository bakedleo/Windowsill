"""Windowsill: rooms from Home Assistant on Windows PCs."""

from homeassistant.const import EVENT_HOMEASSISTANT_STOP, Platform
from homeassistant.core import Event, HomeAssistant, callback
from homeassistant.helpers import config_validation as cv
from homeassistant.helpers.typing import ConfigType
from homeassistant.loader import async_get_integration

from .const import DOMAIN
from .http import PairView, SocketView
from .hub import Hub, WindowsillConfigEntry
from .notifications import register

CONFIG_SCHEMA = cv.config_entry_only_config_schema(DOMAIN)
PLATFORMS = [
    Platform.BINARY_SENSOR,
    Platform.BUTTON,
    Platform.NOTIFY,
    Platform.NUMBER,
    Platform.SENSOR,
    Platform.SWITCH,
]


async def async_setup(hass: HomeAssistant, config: ConfigType) -> bool:
    """Open the addresses for the app, and add the actions. Both work once the integration is added."""
    register(hass)
    hass.http.register_view(PairView())
    hass.http.register_view(SocketView())
    return True


async def async_setup_entry(hass: HomeAssistant, entry: WindowsillConfigEntry) -> bool:
    """Start the integration."""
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
