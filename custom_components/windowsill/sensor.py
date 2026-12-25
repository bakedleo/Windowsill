"""What a PC measures and knows about itself."""

from collections.abc import Mapping
from datetime import datetime
from typing import Any

from homeassistant.components.sensor import (
    SensorDeviceClass,
    SensorEntity,
    SensorEntityDescription,
    SensorStateClass,
)
from homeassistant.config_entries import ConfigSubentry
from homeassistant.const import (
    PERCENTAGE,
    EntityCategory,
    Platform,
    UnitOfInformation,
    UnitOfTime,
)
from homeassistant.core import HomeAssistant, callback
from homeassistant.helpers import entity_registry as er
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback
from homeassistant.helpers.typing import StateType

from .const import CONF_PC_ID, DOMAIN
from .hub import Hub, WindowsillConfigEntry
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
PROGRAM = SensorEntityDescription(key="program", translation_key="program")
MEDIA = SensorEntityDescription(key="media", translation_key="media")
COUNTDOWN = SensorEntityDescription(
    key="countdown", translation_key="countdown", device_class=SensorDeviceClass.TIMESTAMP
)
VOLUME = _percent("volume")
TIMERS = SensorEntityDescription(
    key="timers", translation_key="timers", device_class=SensorDeviceClass.TIMESTAMP
)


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
    offers |= {d.key: d for d in (PROGRAM, MEDIA) if d.key in report.facts}
    if "cancel" in report.can:
        offers[COUNTDOWN.key] = COUNTDOWN
    # (a slider shows it already where the volume can be set)
    if "volume" in report.facts and "volume" not in report.can:
        offers["volume"] = VOLUME
    return offers


async def async_setup_entry(
    hass: HomeAssistant, entry: WindowsillConfigEntry, async_add_entities: AddConfigEntryEntitiesCallback
) -> None:
    """Add the sensors of each PC."""
    follow_pcs(hass, entry, async_add_entities, Platform.SENSOR, _wanted, _make)
    hub = entry.runtime_data
    registry = er.async_get(hass)
    here: set[str] = set()

    @callback
    def follow_timers() -> None:
        """Only PCs that may use the assistant have timers."""
        pcs = {pc.subentry_id: pc for pc in hub.pcs()}
        here.intersection_update(pcs)
        for sub, pc in pcs.items():
            if not hub.may_use_assistant(sub):
                unique = f"{pc.data[CONF_PC_ID]}_{TIMERS.key}"
                if gone := registry.async_get_entity_id(Platform.SENSOR, DOMAIN, unique):
                    registry.async_remove(gone)
                here.discard(sub)
            elif sub not in here:
                here.add(sub)
                async_add_entities([TimersSensor(hub, pc, TIMERS)], config_subentry_id=sub)

    entry.async_on_unload(hub.listen(follow_timers))
    follow_timers()


class PcSensor(PcEntity, SensorEntity):
    """A value from a PC."""

    @property
    def native_value(self) -> StateType:
        """What the PC told."""
        return self.fact


class ProgramSensor(PcSensor):
    """The program in front, and those that have a window."""

    # (the list is long and changes often)
    _unrecorded_attributes = frozenset({"programs"})

    @property
    def extra_state_attributes(self) -> dict[str, Any]:
        """All of them by name."""
        report = self._hub.report(self._pc)
        return {"programs": report.facts.get("programs", [])} if report else {}


class MediaSensor(PcSensor):
    """What plays."""

    @property
    def extra_state_attributes(self) -> dict[str, Any]:
        """Who made it, and whether it is paused."""
        facts = report.facts if (report := self._hub.report(self._pc)) else {}
        return {"artist": facts.get("media_artist"), "playing": facts.get("media_playing", False)}


class CountdownSensor(PcSensor):
    """When a shutdown or the like happens, unless somebody cancels it."""

    @property
    def extra_state_attributes(self) -> dict[str, Any]:
        """What happens then."""
        report = self._hub.report(self._pc)
        return {"action": report.facts.get("countdown_action") if report else None}


KINDS = {"program": ProgramSensor, "media": MediaSensor, "countdown": CountdownSensor}


def _make(hub: Hub, pc: ConfigSubentry, description: SensorEntityDescription) -> PcSensor:
    return KINDS.get(description.key, PcSensor)(hub, pc, description)


class TimersSensor(PcEntity, SensorEntity):
    """When the next timer of a PC ends, and all of them for the card on a dashboard."""

    _unrecorded_attributes = frozenset({"timers"})

    @property
    def available(self) -> bool:
        """Home Assistant counts, also while the PC is off."""
        return True

    @property
    def native_value(self) -> datetime | None:
        """Nothing while none runs."""
        return min((t["ends"] for t in self._hub.timers.shown(self._pc) if t["ends"]), default=None)

    @property
    def extra_state_attributes(self) -> dict[str, Any]:
        """Every timer."""
        return {
            "timers": [
                {**t, "ends": t["ends"].isoformat() if t["ends"] else None}
                for t in self._hub.timers.shown(self._pc)
            ]
        }
