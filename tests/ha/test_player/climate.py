"""A thermostat that heats and cools, with one temperature or two, as an ecobee has them."""

from homeassistant.components.climate import (
    ClimateEntity,
    ClimateEntityFeature as Can,
    HVACAction,
    HVACMode,
)
from homeassistant.const import UnitOfTemperature


async def async_setup_platform(hass, config, async_add_entities, discovery_info=None) -> None:
    """Add the thermostat."""
    async_add_entities([Thermostat()])


class Thermostat(ClimateEntity):
    """Only remembers what it is told."""

    _attr_name = "Hallway"
    _attr_unique_id = "hallway"
    _attr_should_poll = False
    _attr_temperature_unit = UnitOfTemperature.CELSIUS
    _attr_current_temperature = 21
    _attr_target_temperature_step = 0.5
    _attr_hvac_modes = [HVACMode.HEAT_COOL, HVACMode.HEAT, HVACMode.COOL, HVACMode.OFF]
    _attr_hvac_mode = HVACMode.HEAT
    _attr_fan_modes = ["auto", "on"]
    _attr_fan_mode = "auto"
    _attr_preset_modes = ["none", "away"]
    _attr_preset_mode = "none"
    _attr_supported_features = (
        Can.TARGET_TEMPERATURE | Can.TARGET_TEMPERATURE_RANGE | Can.FAN_MODE | Can.PRESET_MODE
    )

    def __init__(self) -> None:
        """Start with what it is set to."""
        self._one = {HVACMode.HEAT: 21, HVACMode.COOL: 24}
        self._two = (20, 24)

    @property
    def hvac_action(self):
        """It heats all the time, and has nothing to cool."""
        return {HVACMode.HEAT: HVACAction.HEATING, HVACMode.OFF: HVACAction.OFF}.get(
            self.hvac_mode, HVACAction.IDLE
        )

    @property
    def target_temperature(self):
        """There is one while it only heats or only cools."""
        return self._one.get(self.hvac_mode)

    @property
    def target_temperature_low(self):
        """There are two while it does both."""
        return self._two[0] if self.hvac_mode == HVACMode.HEAT_COOL else None

    @property
    def target_temperature_high(self):
        """The upper one."""
        return self._two[1] if self.hvac_mode == HVACMode.HEAT_COOL else None

    async def async_set_hvac_mode(self, hvac_mode) -> None:
        """Change the mode."""
        self._attr_hvac_mode = hvac_mode
        self.async_write_ha_state()

    async def async_set_fan_mode(self, fan_mode) -> None:
        """Change how the fan runs."""
        self._attr_fan_mode = fan_mode
        self.async_write_ha_state()

    async def async_set_preset_mode(self, preset_mode) -> None:
        """Change the preset."""
        self._attr_preset_mode = preset_mode
        self.async_write_ha_state()

    async def async_set_temperature(self, **kwargs) -> None:
        """Change what the mode has."""
        if self.hvac_mode == HVACMode.HEAT_COOL:
            self._two = (kwargs["target_temp_low"], kwargs["target_temp_high"])
        else:
            self._one[self.hvac_mode] = kwargs["temperature"]
        self.async_write_ha_state()
