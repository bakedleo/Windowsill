"""Names shared by the parts of the Windowsill integration."""

import logging

DOMAIN = "windowsill"
LOGGER = logging.getLogger(__package__)

# Version of the messages between the integration and the Windows app.
# Raised only when an old app and a new integration can no longer talk.
PROTOCOL = 1

SUBENTRY_PC = "pc"
SUBENTRY_ROOM = "room"

# A PC's subentry
CONF_PC_ID = "pc_id"
CONF_KEY_HASH = "key_hash"
CONF_ASSISTANT = "assistant"
CONF_ADAPTERS = "adapters"

# A room's subentry
CONF_AREA = "area"
CONF_ICON = "icon"
CONF_POSITION = "position"
CONF_DEVICES = "devices"
CONF_PCS = "pcs"

# In front of the names on the integration's page: it is sorted by name, and so shows all PCs before all rooms
PREFIXES = {SUBENTRY_PC: "PC: ", SUBENTRY_ROOM: "Room: "}
