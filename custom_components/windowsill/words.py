"""Home Assistant's own words and icons for states, in its language."""

from typing import Any

from homeassistant.const import ATTR_DEVICE_CLASS
from homeassistant.core import HomeAssistant, State
from homeassistant.helpers import entity_registry as er
from homeassistant.helpers.icon import async_get_icons
from homeassistant.helpers.translation import (
    async_get_cached_translations,
    async_translate_state,
)
from homeassistant.util.hass_dict import HassKey

ICONS: HassKey[dict[str, dict[str, Any]]] = HassKey("windowsill_icons")


async def load_icons(hass: HomeAssistant) -> None:
    """Read the icons of everything that is loaded by now."""
    hass.data[ICONS] = {
        category: await async_get_icons(hass, category) for category in ("entity", "entity_component")
    }


def text_of(hass: HomeAssistant, state: State, value: str | None = None, attribute: str | None = None) -> str:
    """Return a state, or the value of an attribute, as Home Assistant's own pages show it."""
    value = state.state if value is None else value
    entry = er.async_get(hass).async_get(state.entity_id)
    if attribute is None:
        found = async_translate_state(
            hass,
            value,
            state.domain,
            entry.platform if entry else None,
            entry.translation_key if entry else None,
            state.attributes.get(ATTR_DEVICE_CLASS),
        )
        # a word like "heat_cool" is only for programs; a number or a time stays as it is
        return (
            found if found != value or state.domain in ("sensor", "select", "input_select") else _words(value)
        )
    if entry and entry.translation_key:
        words = async_get_cached_translations(hass, hass.config.language, "entity", entry.platform)
        key = f"component.{entry.platform}.entity.{state.domain}.{entry.translation_key}"
        if found := words.get(f"{key}.state_attributes.{attribute}.state.{value}"):
            return found
    words = async_get_cached_translations(hass, hass.config.language, "entity_component", state.domain)
    key = f"component.{state.domain}.entity_component._.state_attributes.{attribute}.state.{value}"
    return words.get(key) or (value if attribute == "source" else _words(value))


def _words(value: str) -> str:
    text = value.replace("_", " ")
    return text[:1].upper() + text[1:]


def icon_of(hass: HomeAssistant, state: State) -> str | None:
    """Return the icon Home Assistant shows for an entity that has none of its own."""
    icons = hass.data.get(ICONS)
    if icons is None:
        return None
    entry = er.async_get(hass).async_get(state.entity_id)
    of_domain = icons["entity_component"].get(state.domain, {})
    choices = [
        icons["entity"].get(entry.platform, {}).get(state.domain, {}).get(entry.translation_key)
        if entry and entry.translation_key
        else None,
        of_domain.get(state.attributes.get(ATTR_DEVICE_CLASS)),
        of_domain.get("_"),
    ]
    for icon in choices:
        if icon and (found := icon.get("state", {}).get(state.state) or icon.get("default")):
            return found
    return None
