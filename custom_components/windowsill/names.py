"""The names of PCs and rooms, and how they are listed on the page of the integration."""

from homeassistant.config_entries import ConfigEntry, ConfigSubentry
from homeassistant.core import HomeAssistant, callback

from .const import PREFIXES


def title_of(kind: str, name: str) -> str:
    """Return how a PC or a room is listed: "Room: Office"."""
    return PREFIXES.get(kind, "") + name


def name_of(subentry: ConfigSubentry) -> str:
    """Return the name alone."""
    return subentry.title.removeprefix(PREFIXES.get(subentry.subentry_type, "")).strip() or subentry.title


@callback
def list_well(hass: HomeAssistant, entry: ConfigEntry) -> None:
    """Mend the titles: of older versions, and after a new name was given on that page."""
    for subentry in list(entry.subentries.values()):
        title = title_of(subentry.subentry_type, name_of(subentry))
        if title != subentry.title:
            hass.config_entries.async_update_subentry(entry, subentry, title=title)
