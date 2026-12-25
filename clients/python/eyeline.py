"""Python client for the eyeline engine. Standard library only.

    from eyeline import Eyeline, to_anthropic
    eye = Eyeline()
    f = eye.frame(preset="claude")             # newest frame, sized for Claude
    block = to_anthropic(f)                    # drop into a Messages API content list
    eye.act({"type": "click", "x": 640, "y": 400}, frame=f)

Coordinates in actions are pixels of the frame you received; the engine maps
them to the screen. Adapters build each provider's message part; sending it is
the caller's job, so API keys never pass through eyeline.
"""

from __future__ import annotations

import base64
import http.client
import json
import os
import re
import socket
import struct
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass

__all__ = [
    "Eyeline", "Viewer", "EyelineError", "Frame", "Stream", "read_shm",
    "to_anthropic", "to_openai_chat", "to_openai_responses", "to_openai_realtime",
    "to_gemini_live", "to_qwen_realtime", "to_ollama", "claude_tokens",
]


@dataclass(frozen=True)
class Frame:
    jpeg: bytes
    seq: int
    width: int
    height: int
    change: float
    screen: tuple[int, int, int, int]  # x, y, w, h of the captured area in input units
    window: int | None = None  # set when the picture shows this window alone; such a picture has no seq

    @property
    def b64(self) -> str:
        return base64.b64encode(self.jpeg).decode("ascii")

    @property
    def data_url(self) -> str:
        return "data:image/jpeg;base64," + self.b64

    def to_screen(self, x: float, y: float) -> tuple[float, float]:
        sx, sy, sw, sh = self.screen
        return sx + x * sw / self.width, sy + y * sh / self.height


class EyelineError(RuntimeError):
    """The engine refused a request, or did not answer at all (`status` is None)."""

    def __init__(self, message: str, status: int | None = None, reason: str = ""):
        super().__init__(message)
        self.status = status
        self.reason = reason


# Screenshots and the token must never pass through a system HTTP proxy.
_open = urllib.request.build_opener(urllib.request.ProxyHandler({})).open


class Viewer:
    """The view-only half of the client. It can only GET, so code that holds one cannot act."""

    def __init__(self, url: str = "http://127.0.0.1:7878", token: str | None = None,
                 client: str | None = None):
        """`client` names the program that is looking, for the engine to show its owner."""
        self.url = url.rstrip("/")
        self.token = token or os.environ.get("EYELINE_TOKEN") or _token_file()
        self.client = re.sub(r"[^A-Za-z0-9 ._()/-]", "", client or "").strip()[:64]

    def _get(self, path: str, timeout: float = 30):
        return self._send(urllib.request.Request(self.url + path), timeout)

    def _send(self, req: urllib.request.Request, timeout: float):
        """(status, headers, body) of the engine's answer."""
        if self.token:
            req.add_header("Authorization", "Bearer " + self.token)
        if self.client:
            req.add_header("X-Eyeline-Client", self.client)
        what = f"{req.get_method()} {req.selector}"
        try:
            with _open(req, timeout=timeout) as r:
                return r.status, r.headers, r.read()
        except urllib.error.HTTPError as e:
            with e:
                body = e.read().decode(errors="replace")
            raise EyelineError(f"{what}: {e.code} {body}", e.code, _reason(body)) from None
        except (OSError, http.client.HTTPException) as e:
            raise EyelineError(f"{what}: no answer from {self.url} ({e})") from None

    def health(self): return json.loads(self._get("/health")[2])
    def stats(self): return json.loads(self._get("/stats")[2])
    def presets(self): return json.loads(self._get("/presets")[2])

    def frame(self, after: int | None = None, wait_ms: int = 0, min_change: float | None = None,
              preset: str | None = None, max_w: int | None = None, max_h: int | None = None,
              q: int | None = None, fps: float | None = None, app: str | None = None) -> Frame | None:
        """Newest frame. With `app`, the window of that app alone, also when others cover it. With `after`, waits up to wait_ms for a newer frame that changed
        at least `min_change` (fraction of tiles) since frame `after`. None on timeout.
        The engine captures as often as its most demanding client asks with `fps`; the presets
        ask for one or two pictures a second."""
        params = {k: v for k, v in dict(after=after, wait_ms=wait_ms, min_change=min_change,
                                         preset=preset, max_w=max_w, max_h=max_h, q=q, fps=fps, app=app).items()
                  if v is not None}
        status, headers, jpeg = self._get("/frame?" + urllib.parse.urlencode(params), wait_ms / 1000 + 10)
        return None if status == 204 else _frame_from_headers(jpeg, headers)

    def elements(self, app: str | None = None, only: str | None = None, preset: str | None = None,
                 max_w: int | None = None, max_h: int | None = None) -> dict:
        """What can be clicked or typed into in the window of `app`, or of the app in front. Each has an "id"
        that `act` takes as "element". With only="tabs", just the tabs, which is quicker."""
        params = {k: v for k, v in dict(app=app, only=only, preset=preset, max_w=max_w, max_h=max_h).items()
                  if v is not None}
        return json.loads(self._get("/elements?" + urllib.parse.urlencode(params))[2])

    def hand(self, after: int | None = None) -> dict:
        """What eyeline's own hand does. With `after`, waits up to 20 seconds for news since that "seq"."""
        return json.loads(self._get("/hand" + ("" if after is None else f"?after={after}"))[2])


class Eyeline(Viewer):
    """The whole client: everything a Viewer sees, plus input and the live stream."""

    def act(self, actions, frame: Frame | None = None) -> dict:
        """One action dict or a list, e.g. {"type":"click","x":10,"y":20}. x, y are pixels of
        `frame`; pass it so the engine maps them from that image's size, not the working size."""
        req = urllib.request.Request(self.url + "/act", json.dumps(_bind(actions, frame)).encode(),
                                     {"Content-Type": "application/json"})
        return json.loads(self._send(req, 30)[2])

    def stream(self, **config) -> "Stream":
        """WebSocket that pushes frames only when they change. config: preset, max_w, q, fps, min_change."""
        return Stream(self.url, self.token, config)


def _token_file() -> str | None:
    """The token eyeline makes for itself when it runs without --token."""
    try:
        with open(os.path.join(os.path.expanduser("~"), ".eyeline", "token")) as fh:
            return fh.read().strip() or None
    except OSError:
        return None


def _reason(body: str) -> str:
    """The plain-word reason in an engine error body, which is JSON with an "error" text."""
    try:
        return str(json.loads(body)["error"])
    except (ValueError, TypeError, KeyError):
        return body.strip()


def _bind(actions, frame: Frame | None) -> list[dict]:
    """Tag each action with the frame it was planned on: its number, or that of the window, plus the image size."""
    items = actions if isinstance(actions, list) else [actions]
    if frame is None:
        return items
    which = {"seq": frame.seq} if frame.window is None else {"window": frame.window}
    return [{**which, "w": frame.width, "h": frame.height, **a} for a in items]


def _frame_from_headers(jpeg: bytes, h) -> Frame:
    screen = tuple(int(v) for v in h.get("X-Screen", "0,0,0,0").split(","))
    window = h.get("X-Window")
    return Frame(jpeg, int(h.get("X-Seq", "0")), int(h["X-Width"]), int(h["X-Height"]), float(h.get("X-Change", "1")),
                 screen, None if window is None else int(window))  # type: ignore[arg-type]


class Stream:
    """Minimal WebSocket client (RFC 6455, no extensions). Iterate to receive frames."""

    def __init__(self, url: str, token: str | None, config: dict):
        u = urllib.parse.urlparse(url)
        # Config goes in the URL so the engine applies it before the first frame.
        q = {k: v for k, v in config.items() if v is not None}
        if token:
            q["token"] = token
        path = "/stream" + ("?" + urllib.parse.urlencode(q) if q else "")
        self.sock = socket.create_connection((u.hostname, u.port or 80))
        key = base64.b64encode(os.urandom(16)).decode()
        self.sock.sendall((f"GET {path} HTTP/1.1\r\nHost: {u.hostname}\r\nUpgrade: websocket\r\n"
                           f"Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n"
                           "Sec-WebSocket-Version: 13\r\n\r\n").encode())
        head = b""
        while b"\r\n\r\n" not in head:
            chunk = self.sock.recv(1)
            if not chunk:
                raise ConnectionError("eyeline closed the handshake")
            head += chunk
        if b" 101 " not in head.split(b"\r\n", 1)[0]:
            raise ConnectionError(head.decode(errors="replace"))
        self.events: list[dict] = []  # acks, and notices that an action waits for the owner

    def configure(self, **config) -> None:
        """Change preset, size, fps or min_change on an open stream."""
        self.send({"op": "config", **config})

    def send(self, obj: dict) -> None:
        payload = json.dumps(obj).encode()
        n = len(payload)
        head = bytes([0x81])
        if n < 126:
            head += bytes([0x80 | n])
        elif n < 65536:
            head += bytes([0x80 | 126]) + struct.pack(">H", n)
        else:
            head += bytes([0x80 | 127]) + struct.pack(">Q", n)
        mask = os.urandom(4)
        self.sock.sendall(head + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(payload)))

    def act(self, actions, frame: Frame | None = None, id: int = 0) -> None:
        self.send({"op": "act", "id": id, "actions": _bind(actions, frame)})

    def _recv_exact(self, n: int) -> bytes:
        buf = bytearray()
        while len(buf) < n:
            chunk = self.sock.recv(n - len(buf))
            if not chunk:
                raise ConnectionError("eyeline closed the stream")
            buf += chunk
        return bytes(buf)

    def _message(self) -> tuple[int, bytes]:
        while True:
            b0, b1 = self._recv_exact(2)
            op, n = b0 & 0x0F, b1 & 0x7F
            if n == 126:
                n = struct.unpack(">H", self._recv_exact(2))[0]
            elif n == 127:
                n = struct.unpack(">Q", self._recv_exact(8))[0]
            data = self._recv_exact(n)
            if op == 0x9:  # ping
                self.sock.sendall(bytes([0x8A, 0x80]) + os.urandom(4))
                continue
            if op == 0x8:
                raise ConnectionError("eyeline closed the stream")
            return op, data

    def next(self) -> Frame:
        while True:
            op, data = self._message()
            if op != 0x1:
                continue
            meta = json.loads(data)
            if meta.get("type") != "frame":
                self.events.append(meta)
                continue
            _, jpeg = self._message()
            return Frame(jpeg, meta["seq"], meta["width"], meta["height"], meta["change"],
                         tuple(meta["screen"]))  # type: ignore[arg-type]

    def __iter__(self):
        while True:
            yield self.next()

    def close(self) -> None:
        try:
            self.sock.sendall(bytes([0x88, 0x80]) + os.urandom(4))
        finally:
            self.sock.close()


def read_shm(name: str = "eyeline"):
    """Zero-encode path for local models on the same machine (Unix).
    Returns (seq, width, height, rgba_bytes) or None if no frame yet."""
    import ctypes
    import mmap
    libc = ctypes.CDLL(None, use_errno=True)
    libc.shm_open.argtypes = [ctypes.c_char_p, ctypes.c_int, ctypes.c_uint]
    fd = libc.shm_open(("/" + name).encode(), os.O_RDONLY, 0)
    if fd < 0:
        raise OSError(ctypes.get_errno(), f"shm_open /{name}")
    try:
        size = os.fstat(fd).st_size
        with mmap.mmap(fd, size, prot=mmap.PROT_READ) as m:
            # Layout (src/shm.rs): magic, version, seqlock counter at 8 (odd while the
            # writer is mid-frame), width, height, stride, format, frame seq at 32, pixels at 64.
            for _ in range(100):
                magic, _ver, c1, w, h, stride, _fmt, seq = struct.unpack_from("<4sIQIIIIQ", m, 0)
                if magic != b"EYLN":
                    raise ValueError("not an eyeline shared-memory segment")
                if c1 % 2 == 1:
                    continue
                pixels = m[64:64 + stride * h]
                if struct.unpack_from("<Q", m, 8)[0] == c1:
                    return (seq, w, h, pixels) if c1 else None
        raise TimeoutError("shared memory kept changing; writer too fast")
    finally:
        os.close(fd)


# Provider adapters. Each returns the message part the provider documents
# (sources in docs/research.md). Sending it stays with the caller.

def to_anthropic(f: Frame) -> dict:
    """Content block for the Claude Messages API, also valid inside a computer-use tool_result."""
    return {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": f.b64}}


def to_openai_chat(f: Frame, detail: str = "auto") -> dict:
    """Chat Completions part. Also works for LM Studio and llama.cpp llama-server."""
    return {"type": "image_url", "image_url": {"url": f.data_url, "detail": detail}}


def to_openai_responses(f: Frame) -> dict:
    return {"type": "input_image", "image_url": f.data_url}


def to_openai_realtime(f: Frame) -> dict:
    """Realtime API client event that adds the frame to the conversation."""
    return {"type": "conversation.item.create",
            "item": {"type": "message", "role": "user",
                     "content": [{"type": "input_image", "image_url": f.data_url}]}}


def to_gemini_live(f: Frame) -> dict:
    """Gemini Live BidiGenerateContent realtime input. The API takes at most 1 frame per second."""
    return {"realtimeInput": {"video": {"mimeType": "image/jpeg", "data": f.b64}}}


def to_qwen_realtime(f: Frame) -> dict:
    """Qwen-Omni-Realtime client event. Needs JPEG under 256 KB base64 (preset "qwen")."""
    return {"type": "input_image_buffer.append", "image": f.b64}


def to_ollama(f: Frame) -> str:
    """Ollama /api/chat takes a list of base64 strings in message["images"]."""
    return f.b64


def claude_tokens(width: int, height: int) -> int:
    return -(-width // 28) * -(-height // 28)
