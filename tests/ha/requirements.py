"""Prints the packages that the parts of Home Assistant used in the tests need.

Inside a container Home Assistant expects them to be there already, as in its own image.
"""

import json
from pathlib import Path

import homeassistant
from homeassistant import bootstrap

PARTS = Path(homeassistant.__file__).parent / "components"
# what Home Assistant starts by itself, and what configuration.yaml adds
todo = {
    *bootstrap.CORE_INTEGRATIONS,
    *bootstrap.DEFAULT_INTEGRATIONS,
    *bootstrap.FRONTEND_INTEGRATIONS,
    *bootstrap.DEFAULT_INTEGRATIONS_RECOVERY_MODE,
    *("config", "onboarding", "input_boolean", "input_number", "input_text", "template"),
    *("light", "switch", "binary_sensor", "ffmpeg", "camera", "tts", "infrared", "radio_frequency"),
    *("climate", "cover", "fan", "generic_thermostat", "input_select", "lock", "media_player", "scene"),
    *("script", "sensor", "universal", "vacuum", "recorder", "stream", "event"),
}
seen: set[str] = set()
packages: set[str] = set()
while todo:
    seen.add(part := todo.pop())
    manifest = json.loads((PARTS / part / "manifest.json").read_text())
    packages.update(manifest.get("requirements", []))
    todo |= set(manifest.get("dependencies", [])) - seen
print("\n".join(sorted(packages)))
