"""The setup dialogs: add Windowsill, add a PC, share a room."""

import asyncio
from typing import Any, override

from homeassistant.config_entries import (
    ConfigEntry,
    ConfigEntryState,
    ConfigFlow,
    ConfigFlowResult,
    ConfigSubentryFlow,
    SubentryFlowResult,
)
from homeassistant.const import CONF_NAME
from homeassistant.core import callback
from homeassistant.helpers import area_registry as ar, entity_registry as er
from homeassistant.helpers.selector import (
    AreaSelector,
    BooleanSelector,
    EntitySelector,
    EntitySelectorConfig,
    IconSelector,
    NumberSelector,
    NumberSelectorConfig,
    NumberSelectorMode,
    SelectOptionDict,
    SelectSelector,
    SelectSelectorConfig,
    SelectSelectorMode,
    TextSelector,
)
import probatio

from .const import (
    CONF_AREA,
    CONF_ASSISTANT,
    CONF_DEVICES,
    CONF_ICON,
    CONF_PCS,
    CONF_POSITION,
    DOMAIN,
    SUBENTRY_PC,
    SUBENTRY_ROOM,
)
from .kinds import KINDS
from .names import name_of, title_of
from .pairing import PairingCode, PairResult
from .sharing import SharedDevice, device_label, device_ref, resolve, suggested_devices, ticked

CONF_MORE = "more_devices"


class WindowsillConfigFlow(ConfigFlow, domain=DOMAIN):
    """Adds the integration itself."""

    VERSION = 1

    async def async_step_user(self, user_input: dict[str, Any] | None = None) -> ConfigFlowResult:
        """Ask once, then add it."""
        if user_input is None:
            return self.async_show_form(step_id="user")
        return self.async_create_entry(title="Windowsill", data={})

    @classmethod
    @callback
    @override
    def async_get_supported_subentry_types(
        cls, config_entry: ConfigEntry
    ) -> dict[str, type[ConfigSubentryFlow]]:
        """PCs and rooms are added to the one entry."""
        return {SUBENTRY_PC: PcFlow, SUBENTRY_ROOM: RoomFlow}


class PcFlow(ConfigSubentryFlow):
    """Shows a one-time code until a PC has used it."""

    _code: PairingCode | None = None
    _waiting: asyncio.Task[PairResult] | None = None

    async def async_step_user(self, user_input: dict[str, Any] | None = None) -> SubentryFlowResult:
        """Show the code and wait."""
        entry = self._get_entry()
        if self._code is None or self._waiting is None:
            if entry.state is not ConfigEntryState.LOADED:
                return self.async_abort(reason="not_loaded")
            self._code = entry.runtime_data.pairing.start()
            self._waiting = self.hass.async_create_background_task(
                self._code.wait(), "windowsill pairing code"
            )
        if not self._waiting.done():
            return self.async_show_progress(
                step_id="user",
                progress_action="wait_for_pc",
                description_placeholders={"code": self._code.shown},
                progress_task=self._waiting,
            )
        return self.async_show_progress_done(next_step_id="finish")

    async def async_step_finish(self, user_input: dict[str, Any] | None = None) -> SubentryFlowResult:
        """Say how it ended. (The PC was added when it showed the code.)"""
        assert self._code is not None and self._waiting is not None
        return self.async_abort(
            reason=self._waiting.result(),
            description_placeholders={"pc": self._code.pc_name},
        )

    @callback
    @override
    def async_remove(self) -> None:
        """A closed dialog takes its code with it."""
        if self._code is not None:
            self._code.finish(PairResult.CANCELLED)

    async def async_step_reconfigure(self, user_input: dict[str, Any] | None = None) -> SubentryFlowResult:
        """Change a PC's name, and whether it may use the assistant."""
        pc = self._get_reconfigure_subentry()
        if user_input is not None and (name := user_input[CONF_NAME].strip()):
            data = {**pc.data, CONF_ASSISTANT: user_input[CONF_ASSISTANT]}
            return self.async_update_and_abort(
                self._get_entry(), pc, title=title_of(SUBENTRY_PC, name), data=data
            )
        return self.async_show_form(
            step_id="reconfigure",
            data_schema=probatio.Schema(
                {
                    probatio.Required(CONF_NAME, default=name_of(pc)): TextSelector(),
                    probatio.Required(
                        CONF_ASSISTANT, default=pc.data.get(CONF_ASSISTANT, False)
                    ): BooleanSelector(),
                }
            ),
        )


class RoomFlow(ConfigSubentryFlow):
    """Picks a room, its devices, and the PCs that show it."""

    _area: str | None = None

    async def async_step_user(self, user_input: dict[str, Any] | None = None) -> SubentryFlowResult:
        """Ask for the area to start from."""
        if not self._pcs():
            return self.async_abort(reason="no_pcs")
        if user_input is not None:
            self._area = user_input.get(CONF_AREA)
            return await self.async_step_room()
        return self.async_show_form(
            step_id="user",
            data_schema=probatio.Schema({probatio.Optional(CONF_AREA): AreaSelector()}),
        )

    async def async_step_reconfigure(self, user_input: dict[str, Any] | None = None) -> SubentryFlowResult:
        """Change a room."""
        self._area = self._get_reconfigure_subentry().data.get(CONF_AREA)
        return await self.async_step_room()

    async def async_step_room(self, user_input: dict[str, Any] | None = None) -> SubentryFlowResult:
        """Ask for the devices and PCs, and save."""
        saved = None if self.source == "user" else self._get_reconfigure_subentry()
        registry = er.async_get(self.hass)
        suggested = suggested_devices(self.hass, self._area) if self._area else []
        errors: dict[str, str] = {}

        if user_input is not None:
            chosen = [
                *user_input.get(CONF_DEVICES, []),
                *(device_ref(registry, e) for e in user_input.get(CONF_MORE, [])),
            ]
            name = user_input[CONF_NAME].strip()
            devices = [r for r in dict.fromkeys(chosen) if resolve(registry, r)]
            if not name:
                errors[CONF_NAME] = "no_name"
            elif not devices:
                errors["base"] = "no_devices"
            else:
                title = title_of(SUBENTRY_ROOM, name)
                data = {
                    CONF_AREA: self._area,
                    CONF_ICON: user_input.get(CONF_ICON),
                    CONF_POSITION: int(user_input[CONF_POSITION]),
                    CONF_DEVICES: devices,
                    CONF_PCS: user_input.get(CONF_PCS, []),
                }
                if saved:
                    return self.async_update_and_abort(self._get_entry(), saved, title=title, data=data)
                return self.async_create_entry(title=title, data=data)

        values = user_input or self._defaults(registry, suggested)
        return self.async_show_form(
            step_id="room",
            data_schema=self.add_suggested_values_to_schema(self._schema(suggested), values),
            errors=errors,
        )

    def _pcs(self) -> list[SelectOptionDict]:
        return [
            SelectOptionDict(value=s.subentry_id, label=name_of(s))
            for s in self._get_entry().subentries.values()
            if s.subentry_type == SUBENTRY_PC
        ]

    def _defaults(self, registry: er.EntityRegistry, suggested: list[SharedDevice]) -> dict[str, Any]:
        """Return what the form starts with: the saved room, or a proposal."""
        pcs = {pc["value"] for pc in self._pcs()}
        if self.source != "user":
            room = self._get_reconfigure_subentry()
            listed = {d.ref for d in suggested}
            shared = room.data[CONF_DEVICES]
            others = (resolve(registry, r) for r in shared if r not in listed)
            return {
                CONF_NAME: name_of(room),
                CONF_ICON: room.data.get(CONF_ICON),
                CONF_POSITION: room.data[CONF_POSITION],
                CONF_DEVICES: [r for r in shared if r in listed],
                CONF_MORE: [d.entity_id for d in others if d],
                CONF_PCS: [p for p in room.data[CONF_PCS] if p in pcs],
            }
        area = ar.async_get(self.hass).async_get_area(self._area) if self._area else None
        rooms = [s for s in self._get_entry().subentries.values() if s.subentry_type == SUBENTRY_ROOM]
        return {
            CONF_NAME: area.name if area else "",
            CONF_ICON: area.icon if area else None,
            CONF_POSITION: max((s.data[CONF_POSITION] for s in rooms), default=0) + 1,
            CONF_DEVICES: [d.ref for d in suggested if ticked(self.hass, d)],
            CONF_MORE: [],
            CONF_PCS: list(pcs) if len(pcs) == 1 else [],
        }

    def _schema(self, suggested: list[SharedDevice]) -> probatio.Schema:
        fields: dict[Any, Any] = {
            probatio.Required(CONF_NAME): TextSelector(),
            probatio.Optional(CONF_ICON): IconSelector(),
        }
        if suggested:
            fields[probatio.Optional(CONF_DEVICES)] = SelectSelector(
                SelectSelectorConfig(
                    options=[
                        SelectOptionDict(
                            value=d.ref,
                            label=device_label(self.hass, d),
                        )
                        for d in suggested
                    ],
                    multiple=True,
                    mode=SelectSelectorMode.LIST,
                )
            )
        fields[probatio.Optional(CONF_MORE)] = EntitySelector(
            EntitySelectorConfig(
                multiple=True,
                filter={"domain": list(KINDS)},
                exclude_entities=[d.entity_id for d in suggested],
            )
        )
        fields[probatio.Optional(CONF_PCS)] = SelectSelector(
            SelectSelectorConfig(options=self._pcs(), multiple=True, mode=SelectSelectorMode.LIST)
        )
        fields[probatio.Required(CONF_POSITION)] = NumberSelector(
            NumberSelectorConfig(min=1, max=99, step=1, mode=NumberSelectorMode.BOX)
        )
        return probatio.Schema(fields)
