"""The last day of a sensor, as Home Assistant's own history remembers it."""

from collections.abc import Iterable
from datetime import timedelta
import math

from homeassistant.core import HomeAssistant, State
from homeassistant.util import dt as dt_util

SPAN = timedelta(hours=24)
# A graph on a PC is a few hundred pixels wide. Of each part of the day it gets the lowest and the highest.
PARTS = 144

# Seconds ago, and the number. None: there was none from then on.
type Point = tuple[int, float | None]


def _number(state: str) -> float | None:
    try:
        value = float(state)
    except ValueError:
        return None
    return value if math.isfinite(value) else None


def thin(points: Iterable[Point], span: float = SPAN.total_seconds(), parts: int = PARTS) -> list[Point]:
    """Leave out what would not be seen. `points`: the oldest first."""
    out: list[Point] = []
    part: list[Point] = []

    def close() -> None:
        numbers = [p for p in part if p[1] is not None]
        keep = {part[-1]}
        if numbers:
            keep |= {min(numbers, key=lambda p: p[1]), max(numbers, key=lambda p: p[1])}
        out.extend(p for p in dict.fromkeys(part) if p in keep)

    now = None
    for point in points:
        at = int(point[0] * parts / span)
        if part and at != now:
            close()
            part = []
        now = at
        part.append(point)
    if part:
        close()
    return out


async def last_day(hass: HomeAssistant, entity_id: str) -> list[Point] | None:
    """Return the numbers of the last 24 hours. None: this Home Assistant keeps no history."""
    if "recorder" not in hass.config.components:
        return None
    # (it need not be there, and brings a database with it)
    from homeassistant.components.recorder import get_instance, history  # noqa: PLC0415

    end = dt_util.utcnow()

    def read() -> list[State]:
        found = history.state_changes_during_period(
            hass, end - SPAN, end, entity_id, no_attributes=True, include_start_time_state=True
        )
        return found.get(entity_id, [])

    states = await get_instance(hass).async_add_executor_job(read)
    longest = int(SPAN.total_seconds())
    now = end.timestamp()
    return thin(
        (min(longest, max(0, round(now - s.last_updated_timestamp))), _number(s.state)) for s in states
    )
