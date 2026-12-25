"""Offline tests for the Python client. Run: python3 -m unittest test_eyeline"""

import base64
import json
import os
import re
import socket
import struct
import tempfile
import threading
import unittest
from unittest import mock

from eyeline import (Eyeline, EyelineError, Frame, Viewer, claude_tokens, to_anthropic, to_gemini_live,
                     to_ollama, to_openai_chat, to_openai_realtime)

JPEG = b"\xff\xd8\xff\xe0fakejpeg\xff\xd9"
F = Frame(JPEG, seq=7, width=1280, height=720, change=0.1, screen=(0, 0, 1920, 1080))


class Adapters(unittest.TestCase):
    def test_claude_token_formula_matches_docs(self):
        self.assertEqual(claude_tokens(1920, 1080), 2691)  # figure quoted in Claude vision docs

    def test_frame_pixels_map_to_screen(self):
        self.assertEqual(F.to_screen(640, 360), (960.0, 540.0))
        self.assertEqual(Frame(JPEG, 1, 100, 100, 0, (1920, -200, 1000, 1000)).to_screen(50, 50), (2420.0, 300.0))

    def test_each_adapter_carries_the_same_jpeg(self):
        parts = [to_anthropic(F)["source"]["data"], to_ollama(F),
                 to_gemini_live(F)["realtimeInput"]["video"]["data"],
                 to_openai_chat(F)["image_url"]["url"].split(",", 1)[1],
                 to_openai_realtime(F)["item"]["content"][0]["image_url"].split(",", 1)[1]]
        for p in parts:
            self.assertEqual(base64.b64decode(p), JPEG)


def _fake_engine(sock: socket.socket, received: list):
    conn, _ = sock.accept()
    head = b""
    while b"\r\n\r\n" not in head:
        head += conn.recv(1)
    received.append(head.split(b" ")[1].decode())  # request path carries the config
    conn.sendall(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n")
    for op, data in [(0x1, json.dumps({"type": "takeover", "by": "human"}).encode()),
                     (0x1, json.dumps({"type": "frame", "seq": 3, "width": 64, "height": 32, "change": 0.5,
                                       "bytes": 70000, "screen": [0, 0, 128, 64]}).encode()),
                     (0x2, b"J" * 70000)]:
        n = len(data)
        size = bytes([n]) if n < 126 else bytes([126]) + struct.pack(">H", n) if n < 65536 else bytes([127]) + struct.pack(">Q", n)
        head = bytes([0x80 | op]) + size
        conn.sendall(head + data)
    conn.close()


def own_home(test: unittest.TestCase) -> None:
    """Keep the token of an Eyeline that really runs on this computer out of the test."""
    folder = tempfile.TemporaryDirectory()
    test.addCleanup(folder.cleanup)
    env = {k: v for k, v in os.environ.items() if k != "EYELINE_TOKEN"}
    patch = mock.patch.dict(os.environ, {**env, "HOME": folder.name, "USERPROFILE": folder.name}, clear=True)
    patch.start()
    test.addCleanup(patch.stop)


class Requests(unittest.TestCase):
    def setUp(self):
        own_home(self)

    def answer(self, reply: bytes, ask):
        """The request `ask` sent, given an engine that answers with `reply`, and what came of it."""
        with socket.create_server(("127.0.0.1", 0)) as srv:
            got = []

            def serve():
                conn, _ = srv.accept()
                with conn, conn.makefile("rb") as f:
                    head = b"".join(iter(f.readline, b"\r\n")).decode()
                    size = re.search(r"Content-Length: (\d+)", head)
                    got.append(head + "\r\n" + f.read(int(size[1]) if size else 0).decode())
                    conn.sendall(reply)
            t = threading.Thread(target=serve, daemon=True)
            t.start()
            try:
                result = ask(f"http://127.0.0.1:{srv.getsockname()[1]}")
            except EyelineError as e:
                result = e
            t.join(2)
            return got[0], result

    def test_a_refusal_carries_its_status_and_plain_reason(self):
        body = b'{"error":"eyeline is paused by its owner"}'
        _, e = self.answer(b"HTTP/1.1 423 Locked\r\nContent-Length: %d\r\n\r\n" % len(body) + body,
                           lambda url: Viewer(url).frame())
        self.assertEqual((e.status, e.reason), (423, "eyeline is paused by its owner"))

    def test_no_engine_is_an_error_without_a_status(self):
        with socket.create_server(("127.0.0.1", 0)) as srv:
            port = srv.getsockname()[1]
        with self.assertRaises(EyelineError) as caught:
            Viewer(f"http://127.0.0.1:{port}").stats()
        self.assertIsNone(caught.exception.status)

    def test_actions_still_go_out_as_a_post_with_the_frame_they_were_planned_on(self):
        ok = b'HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{"ok":true}'
        sent, result = self.answer(ok, lambda url: Eyeline(url, token="t").act({"type": "click", "x": 1, "y": 2}, frame=F))
        self.assertTrue(sent.startswith("POST /act HTTP/1.1"), sent)
        self.assertIn("Authorization: Bearer t", sent)
        self.assertEqual(json.loads(sent.split("\r\n\r\n")[1]),
                         [{"seq": 7, "w": 1280, "h": 720, "type": "click", "x": 1, "y": 2}])
        self.assertEqual(result, {"ok": True})

    def test_a_picture_of_a_window_is_acted_on_by_the_number_of_that_window(self):
        reply = b"HTTP/1.1 200 OK\r\nX-Width: 600\r\nX-Height: 400\r\nX-Screen: 5,6,600,400\r\nX-Window: 812\r\nContent-Length: 1\r\n\r\nj"
        sent, seen = self.answer(reply, lambda url: Viewer(url).frame(app="System Settings"))
        self.assertTrue(sent.startswith("GET /frame?wait_ms=0&app=System+Settings HTTP/1.1"), sent)
        self.assertEqual((seen.window, seen.width, seen.screen), (812, 600, (5, 6, 600, 400)))
        ok = b'HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{"ok":true}'
        sent, _ = self.answer(ok, lambda url: Eyeline(url).act({"type": "click", "x": 1, "y": 2}, frame=seen))
        self.assertEqual(json.loads(sent.split("\r\n\r\n")[1]),
                         [{"window": 812, "w": 600, "h": 400, "type": "click", "x": 1, "y": 2}])

    def test_the_controls_of_an_app_and_the_news_of_the_hand_come_as_they_are(self):
        reply = b'HTTP/1.1 200 OK\r\nContent-Length: 15\r\n\r\n{"elements":[]}'
        sent, found = self.answer(reply, lambda url: Viewer(url).elements(app="Mail", only="tabs"))
        self.assertTrue(sent.startswith("GET /elements?app=Mail&only=tabs HTTP/1.1"), sent)
        self.assertEqual(found, {"elements": []})
        sent, news = self.answer(b'HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n{"seq":3}', lambda url: Viewer(url).hand(2))
        self.assertTrue(sent.startswith("GET /hand?after=2 HTTP/1.1"), sent)
        self.assertEqual(news, {"seq": 3})


class StreamFraming(unittest.TestCase):
    def setUp(self):
        own_home(self)

    def test_stream_reads_frames_and_keeps_events(self):
        srv = socket.socket()
        srv.bind(("127.0.0.1", 0))
        srv.listen(1)
        received = []
        t = threading.Thread(target=_fake_engine, args=(srv, received), daemon=True)
        t.start()
        st = Eyeline(f"http://127.0.0.1:{srv.getsockname()[1]}").stream(preset="claude", fps=1)
        f = st.next()
        t.join(2)
        self.assertEqual(received, ["/stream?preset=claude&fps=1"])
        self.assertEqual((f.seq, f.width, f.height, len(f.jpeg), f.screen), (3, 64, 32, 70000, (0, 0, 128, 64)))
        self.assertEqual(st.events, [{"type": "takeover", "by": "human"}])
        st.sock.close()
        srv.close()


if __name__ == "__main__":
    unittest.main()
