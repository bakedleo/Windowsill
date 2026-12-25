"""A weather service that tells days and nights apart, and hours that are over."""

from datetime import timedelta

from homeassistant.components.weather import WeatherEntity, WeatherEntityFeature
from homeassistant.const import UnitOfSpeed, UnitOfTemperature
from homeassistant.util import dt as dt_util


async def async_setup_platform(hass, config, async_add_entities, discovery_info=None) -> None:
    """Add the only one."""
    async_add_entities([Outside()])


class Outside(WeatherEntity):
    """Always the same day."""

    _attr_name = "Outside"
    _attr_unique_id = "outside"
    _attr_condition = "partlycloudy"
    _attr_native_temperature = 4.5
    _attr_native_temperature_unit = UnitOfTemperature.CELSIUS
    _attr_native_wind_speed = 20
    _attr_native_wind_speed_unit = UnitOfSpeed.KILOMETERS_PER_HOUR
    _attr_humidity = 53
    _attr_supported_features = (
        WeatherEntityFeature.FORECAST_HOURLY | WeatherEntityFeature.FORECAST_TWICE_DAILY
    )

    async def async_forecast_hourly(self):
        """Two hours that are over, and thirty from now on."""
        start = dt_util.utcnow().replace(minute=0, second=0, microsecond=0)
        return [
            {
                "datetime": (start + timedelta(hours=h)).isoformat(),
                "condition": "sunny",
                "native_temperature": h,
                "precipitation_probability": 10,
            }
            for h in range(-2, 30)
        ]

    async def async_forecast_twice_daily(self):
        """Tonight, and nine days with their nights."""
        today = dt_util.start_of_local_day()
        out = [
            {
                "datetime": today.replace(hour=18).isoformat(),
                "is_daytime": False,
                "condition": "cloudy",
                "native_temperature": -3,
            }
        ]
        for d in range(1, 10):
            for hour, day, warm, rain in ((6, True, 10, 20), (18, False, 2, 60)):
                at = (today + timedelta(days=d)).replace(hour=hour)
                out.append(
                    {
                        "datetime": at.isoformat(),
                        "is_daytime": day,
                        "condition": "rainy" if day else "clear-night",
                        "native_temperature": warm,
                        "precipitation_probability": rain,
                    }
                )
        return out
