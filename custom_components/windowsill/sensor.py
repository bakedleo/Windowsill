"""What a PC measures and knows about itself."""

from collections.abc import Mapping

from homeassistant.components.sensor import (
    SensorDeviceClass,
    SensorEntity,
    SensorEntityDescription,
    SensorStateClass,
)
from homeassistant.const import (
    PERCENTAGE,
    EntityCategory,
    Platform,
    UnitOfInformation,
    UnitOfTime,
)
from homeassistant.core import HomeAssistant
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback
from homeassistant.helpers.typing import StateType

from .hub import WindowsillConfigEntry
from .pc import DISK, PcEntity, Report, follow_pcs


def _percent(key: str, **more) -> SensorEntityDescription:
    return SensorEntityDescription(
        key=key,
        translation_key=key,
        native_unit_of_measurement=PERCENTAGE,
        state_class=SensorStateClass.MEASUREMENT,
        suggested_display_precision=0,
        **more,
    )


SENSORS = {
    d.key: d
    for d in (
        SensorEntityDescription(
            key="idle",
            translation_key="idle",
            device_class=SensorDeviceClass.DURATION,
            native_unit_of_measurement=UnitOfTime.MINUTES,
            state_class=SensorStateClass.MEASUREMENT,
            suggested_display_precision=0,
        ),
        SensorEntityDescription(key="user", translation_key="user"),
        _percent("cpu"),
        _percent("gpu"),
        _percent("memory"),
        _percent("battery", device_class=SensorDeviceClass.BATTERY),
        SensorEntityDescription(
            key="boot",
            translation_key="boot",
            device_class=SensorDeviceClass.TIMESTAMP,
            entity_category=EntityCategory.DIAGNOSTIC,
        ),
    )
}
VOLUME = _percent("volume")


def _disk(key: str) -> SensorEntityDescription:
    return SensorEntityDescription(
        key=key,
        translation_key="disk",
        translation_placeholders={"drive": key.removeprefix(DISK).upper() + ":"},
        device_class=SensorDeviceClass.DATA_SIZE,
        native_unit_of_measurement=UnitOfInformation.GIGABYTES,
        state_class=SensorStateClass.MEASUREMENT,
        suggested_display_precision=0,
    )


def _wanted(report: Report) -> Mapping[str, SensorEntityDescription]:
    offers = {key: d for key, d in SENSORS.items() if key in report.facts}
    offers |= {key: _disk(key) for key in report.facts if key.startswith(DISK)}
    # (a slider shows it already where the volume can be set)
    if "volume" in report.facts and "volume" not in report.can:
        offers["volume"] = VOLUME
    return offers


async def async_setup_entry(
    hass: HomeAssistant, entry: WindowsillConfigEntry, async_add_entities: AddConfigEntryEntitiesCallback
) -> None:
    """Add the sensors of each PC."""
    follow_pcs(hass, entry, async_add_entities, Platform.SENSOR, _wanted, PcSensor)


class PcSensor(PcEntity, SensorEntity):
    """A value from a PC."""

    @property
    def native_value(self) -> StateType:
        """What the PC told."""
        return self.fact
