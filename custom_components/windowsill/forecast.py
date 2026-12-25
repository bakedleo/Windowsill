"""The forecast of a weather service: the next hours, and the next days."""

from collections.abc import Mapping
from datetime import datetime
import math
from typing import Any

from homeassistant.components.weather import DOMAIN, WeatherEntityFeature
from homeassistant.const import ATTR_ENTITY_ID, ATTR_SUPPORTED_FEATURES
from homeassistant.core import HomeAssistant, State
from homeassistant.util import dt as dt_util

HOURS = 24
DAYS = 7


def _number(value: Any) -> float | None:
    return value if type(value) in (int, float) and math.isfinite(value) else None


def _when(entry: Mapping[str, Any]) -> datetime | None:
    at = dt_util.parse_datetime(str(entry.get("datetime")))
    # (some give a time without a zone, and mean their own)
    return dt_util.as_local(at) if at else None


def _sky(entry: Mapping[str, Any]) -> str:
    return str(entry.get("condition") or "")[:40]


def hours(entries: list[Mapping[str, Any]], now: datetime) -> list[dict[str, Any]]:
    """Return the hours that are not over yet."""
    out = []
    for e in entries:
        at = _when(e)
        if at is None or (now - at).total_seconds() >= 3600:
            continue
        out.append(
            {
                "at": round(at.timestamp()),
                "sky": _sky(e),
                "temp": _number(e.get("temperature")),
                "rain": _number(e.get("precipitation_probability")),
            }
        )
    return out[:HOURS]


def days(entries: list[Mapping[str, Any]], now: datetime) -> list[dict[str, Any]]:
    """Return one line for each day, also from a service that tells days and nights apart."""
    today = dt_util.as_local(now).date()
    out: dict[str, dict[str, Any]] = {}
    for e in entries:
        at = _when(e)
        if at is None or at.date() < today:
            continue
        night = e.get("is_daytime") is False
        temp, low = _number(e.get("temperature")), _number(e.get("templow"))
        day = out.setdefault(
            at.date().isoformat(),
            {"day": at.date().isoformat(), "sky": _sky(e), "high": None, "low": None, "rain": None},
        )
        if night:
            day["low"] = temp
        else:
            day |= {"sky": _sky(e), "high": temp}
            if low is not None:
                day["low"] = low
        if (rain := _number(e.get("precipitation_probability"))) is not None:
            day["rain"] = max(rain, day["rain"] or 0)
    return [out[d] for d in sorted(out)][:DAYS]


async def forecast(hass: HomeAssistant, state: State) -> dict[str, Any]:
    """Return what the service knows about the next time. An empty list: nothing."""
    can = int(state.attributes.get(ATTR_SUPPORTED_FEATURES) or 0)

    async def ask(kind: str) -> list[Mapping[str, Any]]:
        got = await hass.services.async_call(
            DOMAIN,
            "get_forecasts",
            {ATTR_ENTITY_ID: state.entity_id, "type": kind},
            blocking=True,
            return_response=True,
        )
        return ((got or {}).get(state.entity_id) or {}).get("forecast") or []

    F = WeatherEntityFeature
    now = dt_util.utcnow()
    by_day = "daily" if can & F.FORECAST_DAILY else "twice_daily" if can & F.FORECAST_TWICE_DAILY else None
    return {
        "hours": hours(await ask("hourly"), now) if can & F.FORECAST_HOURLY else [],
        "days": days(await ask(by_day), now) if by_day else [],
    }
