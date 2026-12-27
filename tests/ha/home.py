"""Starts a real, empty Home Assistant and drives it the way its own web page does."""

import asyncio
import contextlib
from pathlib import Path
import shutil
import struct
import sys
import uuid

import aiohttp

HERE = Path(__file__).parent
REPO = HERE.parent.parent
URL = "http://127.0.0.1:18123"
CLIENT = URL + "/"


def add_test_player(parts: Path) -> None:
    """Install the made-up music player.

    Its manifest has another name in the repository: HAIGS installs from the source archive, and refuses it
    when it finds a second manifest.json there.
    """
    shutil.copytree(HERE / "test_player", parts / "test_player")
    (parts / "test_player" / "manifest.txt").rename(parts / "test_player" / "manifest.json")


class Home:
    """The throwaway Home Assistant and its owner's access to it."""

    def __init__(self, folder: Path) -> None:
        self.folder = folder
        self.log = folder / "output.log"
        self.http: aiohttp.ClientSession
        self._headers: dict[str, str] = {}
        self._process: asyncio.subprocess.Process | None = None
        self._refresh_token = ""

    async def start(self) -> None:
        self.http = aiohttp.ClientSession()
        parts = self.folder / "custom_components"
        if not parts.exists():
            shutil.copytree(REPO / "custom_components", parts)
            add_test_player(parts)
            shutil.copy(HERE / "configuration.yaml", self.folder)
        with self.log.open("ab") as out:
            self._process = await asyncio.create_subprocess_exec(
                sys.executable, "-m", "homeassistant", "-c", str(self.folder), stdout=out, stderr=out
            )
        for _ in range(180):
            await asyncio.sleep(0.5)
            if self._process.returncode is not None:
                raise RuntimeError("Home Assistant stopped:\n" + self.log.read_text()[-4000:])
            with contextlib.suppress(aiohttp.ClientError):
                async with self.http.get(URL + "/api/onboarding") as r:
                    if r.status in (200, 404):
                        break
        else:
            raise RuntimeError("Home Assistant did not start:\n" + self.log.read_text()[-4000:])
        await self._sign_in()
        for _ in range(240):
            if (await self.get("/api/config"))["state"] == "RUNNING":
                return
            await asyncio.sleep(0.5)
        raise RuntimeError("Home Assistant is still starting")

    async def stop(self) -> float:
        """Stops it and returns how long that took."""
        begin = asyncio.get_running_loop().time()
        if self._process and self._process.returncode is None:
            self._process.terminate()
            try:
                await asyncio.wait_for(self._process.wait(), 60)
            except TimeoutError:
                self._process.kill()
                await self._process.wait()
        await self.http.close()
        return asyncio.get_running_loop().time() - begin

    async def _sign_in(self) -> None:
        if not self._refresh_token:
            owner = {
                "client_id": CLIENT,
                "name": "Test",
                "username": "test",
                "password": uuid.uuid4().hex,
                "language": "en",
            }
            async with self.http.post(URL + "/api/onboarding/users", json=owner) as r:
                r.raise_for_status()
                code = (await r.json())["auth_code"]
            form = {"grant_type": "authorization_code", "code": code, "client_id": CLIENT}
        else:
            form = {"grant_type": "refresh_token", "refresh_token": self._refresh_token, "client_id": CLIENT}
        async with self.http.post(URL + "/auth/token", data=form) as r:
            r.raise_for_status()
            token = await r.json()
        self._refresh_token = token.get("refresh_token", self._refresh_token)
        self._headers = {"Authorization": "Bearer " + token["access_token"]}

    async def request(self, method: str, path: str, body=None):
        async with self.http.request(method, URL + path, json=body, headers=self._headers) as r:
            text = await r.text()
            assert r.status < 400, f"{method} {path}: {r.status} {text}"
            return await r.json() if text else None

    async def get(self, path: str):
        return await self.request("GET", path)

    async def post(self, path: str, body=None):
        return await self.request("POST", path, body or {})

    async def state(self, entity_id: str) -> dict:
        return await self.get("/api/states/" + entity_id)

    async def wait_state(self, entity_id: str, wanted: str) -> dict:
        for _ in range(50):
            state = await self.state(entity_id)
            if state["state"] == wanted:
                return state
            await asyncio.sleep(0.1)
        raise AssertionError(f"{entity_id} is {state['state']}, not {wanted}")

    async def call(self, action: str, entity_id: str, **data) -> None:
        await self.post("/api/services/" + action.replace(".", "/"), {"entity_id": entity_id, **data})

    async def ws(self, **message):
        """One command on Home Assistant's own WebSocket."""
        async with self.http.ws_connect(URL + "/api/websocket") as ws:
            await ws.receive_json()
            await ws.send_json({"type": "auth", "access_token": self._headers["Authorization"][7:]})
            assert (await ws.receive_json())["type"] == "auth_ok"
            await ws.send_json({"id": 1, **message})
            answer = await ws.receive_json()
            assert answer["success"], answer
            return answer["result"]

    @contextlib.asynccontextmanager
    async def events(self, event_type: str):
        """A list that fills with the data of these events."""
        got: list[dict] = []
        async with self.http.ws_connect(URL + "/api/websocket") as ws:
            await ws.receive_json()
            await ws.send_json({"type": "auth", "access_token": self._headers["Authorization"][7:]})
            await ws.receive_json()
            await ws.send_json({"id": 1, "type": "subscribe_events", "event_type": event_type})
            assert (await ws.receive_json())["success"]

            async def listen() -> None:
                while True:
                    got.append((await ws.receive_json())["event"]["data"])

            listening = asyncio.create_task(listen())
            try:
                yield got
            finally:
                listening.cancel()

    # ---------------------------------------------------------------- Windowsill's dialogs

    async def add_windowsill(self) -> str:
        flow = await self.post("/api/config/config_entries/flow", {"handler": "windowsill"})
        assert flow["type"] == "form", flow
        done = await self.post("/api/config/config_entries/flow/" + flow["flow_id"])
        assert done["type"] == "create_entry", done
        return done["result"]["entry_id"]

    async def open_dialog(self, entry: str, kind: str, subentry: str | None = None) -> dict:
        body = {"handler": [entry, kind]}
        if subentry:
            body["subentry_id"] = subentry
        return await self.post(SUBFLOW, body)

    async def step(self, flow: dict, body: dict | None = None) -> dict:
        path = f"{SUBFLOW}/{flow['flow_id']}"
        return await (self.get(path) if body is None else self.post(path, body))

    async def close_dialog(self, flow: dict) -> None:
        await self.request("DELETE", f"{SUBFLOW}/{flow['flow_id']}")

    async def subentries(self, entry: str) -> dict[str, dict]:
        found = await self.ws(type="config_entries/subentries/list", entry_id=entry)
        # (its page lists them as "PC: Den" and "Room: Office")
        assert all(s["title"].startswith(("PC: ", "Room: ")) for s in found), found
        return {s["title"].split(": ", 1)[1]: s for s in found}

    async def remove_subentry(self, entry: str, subentry: str) -> None:
        await self.ws(type="config_entries/subentries/delete", entry_id=entry, subentry_id=subentry)


SUBFLOW = "/api/config/config_entries/subentries/flow"


class Pc:
    """Stands in for the Windows app."""

    def __init__(self, home: Home, name: str) -> None:
        self.home = home
        self.name = name
        self.pc_id = uuid.uuid4().hex
        self.key = ""
        self.ws: aiohttp.ClientWebSocketResponse | None = None
        self.rooms: list[dict] = []
        self.devices: dict[str, dict] = {}
        self.seen: list[dict] = []
        self.causes: list[dict] = []
        self.video: list[tuple[int, int, bytes]] = []
        self.seq = 0

    async def pair(self, shown: str, /, **changes) -> tuple[int, dict]:
        body = {
            "protocol": 1,
            "code": shown.replace(" ", ""),
            "pc_id": self.pc_id,
            "name": self.name,
            "app_version": "0",
        }
        async with self.home.http.post(URL + "/api/windowsill/pair", json=body | changes) as r:
            answer = await r.json()
            if r.status == 200:
                self.key = answer["key"]
            return r.status, answer

    async def connect(self, **changes) -> dict:
        self.ws = await self.home.http.ws_connect(URL + "/api/windowsill/ws")
        await self.ws.send_json(
            {"type": "auth", "protocol": 1, "app_version": "0", "pc_id": self.pc_id, "key": self.key}
            | changes
        )
        first = await self.ws.receive_json(timeout=10)
        if first["type"] == "auth_ok" and changes.get("type") != "auth_service":
            await self.read("rooms")
        return first

    async def _next(self) -> dict:
        """Return the next message in words, and collect the video before it."""
        while (msg := await self.ws.receive()).type is aiohttp.WSMsgType.BINARY:
            kind, seq = struct.unpack_from("<BI", msg.data)
            assert len(msg.data) <= 65536 + 5
            self._pieces = getattr(self, "_pieces", b"") + msg.data[5:]
            if not kind & 0x80:
                self.video.append((seq, kind, self._pieces))
                self._pieces = b""
        return msg.json()

    async def watch(self, seconds: float) -> None:
        """Listen for a while."""
        with contextlib.suppress(TimeoutError):
            await self.read("nothing", timeout=seconds)

    async def read(self, wanted: str, timeout: float = 5) -> dict:
        """Read until a message of this type has come."""
        async with asyncio.timeout(timeout):
            while True:
                message = await self._next()
                self.seen.append(message)
                if message["type"] == "rooms":
                    self.rooms, self.devices = message["rooms"], message["devices"]
                elif message["type"] == "state":
                    self.devices[message["id"]] = message["device"]
                elif message["type"] == "cause":
                    self.causes.append(message)
                if message["type"] == wanted:
                    return message

    async def read_until(self, check, timeout: float = 5) -> None:
        async with asyncio.timeout(timeout):
            while not check():
                message = await self._next()
                self.seen.append(message)
                if message["type"] == "rooms":
                    self.rooms, self.devices = message["rooms"], message["devices"]
                elif message["type"] == "state":
                    self.devices[message["id"]] = message["device"]
                elif message["type"] == "cause":
                    self.causes.append(message)

    async def command(self, **message) -> dict:
        self.seq += 1
        await self.ws.send_json({"type": "command", "seq": self.seq, **message})
        while (answer := await self.read("result"))["seq"] != self.seq:
            pass
        return answer

    def device(self, name: str) -> str:
        return next(ref for ref, d in self.devices.items() if d["name"] == name)

    async def close(self) -> None:
        if self.ws:
            await self.ws.close()
