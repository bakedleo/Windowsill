"""Remembers which automation or script is behind a change."""

from collections import OrderedDict
from dataclasses import dataclass
import re
from typing import Any
from urllib.parse import quote

from homeassistant.const import ATTR_ENTITY_ID, ATTR_NAME
from homeassistant.core import CALLBACK_TYPE, Context, Event, HomeAssistant, callback

from .sharing import device_name

AUTOMATION = "automation_triggered"
SCRIPT = "script_started"
# Runs that may still change something
MOST = 500
LONGEST = 80

_STATE = re.compile(r"(?:numeric )?state of (\w+\.\w+)")
_WORDS = {
    "time": "At a set time",
    "time pattern": "At regular times",
    "Home Assistant starting": "Home Assistant starts",
    "Home Assistant stopping": "Home Assistant stops",
}


@dataclass(frozen=True)
class Cause:
    """One run of an automation or a script."""

    run: str
    entity_id: str
    name: str
    # What started it, in words
    source: str
    # Where to change it in Home Assistant
    page: str

    def as_message(self, ref: str, turned: bool) -> dict[str, Any]:
        """Say that it changed this device. `turned`: its state, and not only something about it."""
        return {
            "type": "cause",
            "id": ref,
            "turned": turned,
            "run": self.run,
            "by": self.entity_id,
            "name": self.name,
            "source": self.source,
            "page": self.page,
        }


class Causes:
    """The last runs. All that a run changes has its context."""

    def __init__(self, hass: HomeAssistant) -> None:
        """Start without any."""
        self._hass = hass
        self._runs: OrderedDict[str, Cause] = OrderedDict()

    @callback
    def listen(self) -> CALLBACK_TYPE:
        """Follow them. Returns what ends it."""
        ends = [self._hass.bus.async_listen(event, self._started) for event in (AUTOMATION, SCRIPT)]

        @callback
        def end() -> None:
            for one in ends:
                one()

        return end

    @callback
    def of(self, context: Context) -> Cause | None:
        """Return what is behind a change."""
        return self._runs.get(context.id)

    @callback
    def _started(self, event: Event) -> None:
        # (a script that an automation calls has the same context: the automation is behind it)
        if event.context.id in self._runs:
            return
        entity_id = str(event.data.get(ATTR_ENTITY_ID) or "")
        kind = "automation" if event.event_type == AUTOMATION else "script"
        item = event.data.get("item_id")
        self._runs[event.context.id] = Cause(
            run=event.context.id,
            entity_id=entity_id,
            name=str(event.data.get(ATTR_NAME) or entity_id)[:LONGEST],
            source=self._in_words(event.data.get("source")) if kind == "automation" else "The script is run",
            page=f"/config/{kind}/edit/{quote(str(item), safe='')}" if item else f"/config/{kind}/dashboard",
        )
        while len(self._runs) > MOST:
            self._runs.popitem(last=False)

    def _in_words(self, source: Any) -> str:
        """Say what started an automation. Home Assistant has "state of binary_sensor.door"."""
        text = str(source or "")
        if found := _STATE.match(text):
            text = f"{device_name(self._hass, found[1])} changes"
        text = _WORDS.get(text, text) or "It is started by hand"
        return (text[0].upper() + text[1:])[:LONGEST]
