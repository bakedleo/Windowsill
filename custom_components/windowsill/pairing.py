"""One-time codes that let a PC get its own key."""

import asyncio
from enum import StrEnum
import hashlib
import hmac
import secrets

from homeassistant.core import HomeAssistant, callback

CODE_LIFETIME = 10 * 60
MAX_WRONG_CODES = 5


class PairResult(StrEnum):
    """How a code came to its end."""

    PAIRED = "pc_added"
    EXPIRED = "code_expired"
    TOO_MANY = "too_many_attempts"
    REPLACED = "code_replaced"
    CANCELLED = "code_cancelled"


def new_key() -> str:
    """Make a key for a PC."""
    return secrets.token_urlsafe(32)


def hash_key(key: str) -> str:
    """Return what is stored of a key. (It is random and long, so a plain hash is enough.)"""
    return hashlib.sha256(key.encode()).hexdigest()


def key_matches(key: str, key_hash: str) -> bool:
    """Check a key without giving away how much of it was right."""
    return hmac.compare_digest(hash_key(key), key_hash)


class PairingCode:
    """A code shown in the Add PC dialog."""

    def __init__(self, hass: HomeAssistant) -> None:
        """Make the code and start its ten minutes."""
        self.code = f"{secrets.randbelow(1_000_000):06}"
        self.pc_name = ""
        self._wrong = 0
        self._done: asyncio.Future[PairResult] = hass.loop.create_future()
        self._timer = hass.loop.call_later(CODE_LIFETIME, self.finish, PairResult.EXPIRED)

    @property
    def shown(self) -> str:
        """The code as people read it."""
        return f"{self.code[:3]} {self.code[3:]}"

    @property
    def active(self) -> bool:
        """Whether the code can still be used."""
        return not self._done.done()

    @callback
    def finish(self, result: PairResult) -> None:
        """End the code. Only the first end counts."""
        self._timer.cancel()
        if not self._done.done():
            self._done.set_result(result)

    @callback
    def redeem(self, code: str) -> bool:
        """Use up the code. A few wrong tries end it too."""
        if not self.active:
            return False
        if hmac.compare_digest(code.encode(), self.code.encode()):
            return True
        self._wrong += 1
        if self._wrong >= MAX_WRONG_CODES:
            self.finish(PairResult.TOO_MANY)
        return False

    async def wait(self) -> PairResult:
        """Wait for the end of the code."""
        return await asyncio.shield(self._done)


class Pairing:
    """Keeps the one code that is valid now."""

    def __init__(self, hass: HomeAssistant) -> None:
        """Start without a code."""
        self._hass = hass
        self.current: PairingCode | None = None

    @callback
    def start(self) -> PairingCode:
        """Make a new code; an earlier one stops working."""
        self.stop(PairResult.REPLACED)
        self.current = PairingCode(self._hass)
        return self.current

    @callback
    def stop(self, result: PairResult = PairResult.CANCELLED) -> None:
        """End the current code, if there is one."""
        if self.current is not None:
            self.current.finish(result)
            self.current = None

    @callback
    def redeem(self, code: str) -> PairingCode | None:
        """Return the code's dialog when the code is right, and None otherwise."""
        if self.current is not None and self.current.redeem(code):
            return self.current
        return None
