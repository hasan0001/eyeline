"""Checks on the real macOS desktop that what Claude has done once for a sentence is done at once the second time, without it.

It puts one practice window of its own in front and starts an engine of its own. The real Claude hears a sentence and acts in that
window; two other commands follow, and then the same sentence again. Only the microphone and the voice are stand-ins. It takes
about half a minute.

Nothing else can be touched: everything passes a guard, which sends every action to the practice window alone and in the
background, shows Claude no picture but of that window, and refuses the rest. As soon as anybody presses a key or moves the mouse,
nothing more is done and the window closes.

    python3 scripts/live/again.py --engine target/Eyeline.app

Build the tests first: swift build --build-tests --package-path bar
"""
import argparse
import http.client
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from check import FIRST, HERE, Stop, Window, build, near, own_engine, pointer, presses, until

SENTENCE = "Put a tick in the small box"
OWNERS_PORT = 7878
HARMLESS = {"click", "scroll", "key", "wait"}


class Guard(ThreadingHTTPServer):
    """Between Claude and the engine: only the app `only` can be seen and used through it, until `stop`."""

    daemon_threads = True

    def __init__(self, port: int, only: str):
        super().__init__(("127.0.0.1", 0), Handler)
        self.engine, self.only, self.stopped = port, only, ""
        self.url = f"http://127.0.0.1:{self.server_port}"
        threading.Thread(target=self.serve_forever, daemon=True).start()

    def stop(self, why: str) -> None:
        self.stopped = self.stopped or why

    def judge(self, method: str, path: str, body: bytes) -> tuple[str, bytes]:
        """What the engine is asked instead. Raises PermissionError for what must not happen."""
        if self.stopped:
            raise PermissionError(self.stopped)
        place, _, query = path.partition("?")
        params = urllib.parse.parse_qs(query)
        if (method, place) == ("POST", "/act"):
            return path, json.dumps(self.confined(json.loads(body))).encode()
        if (method, place) in {("GET", "/elements"), ("GET", "/frame"), ("POST", "/wake")}:
            if params.get("app", [self.only]) != [self.only]:
                raise PermissionError(f"only {self.only} can be used here")
            if place == "/frame" and "app" not in params:
                raise PermissionError(f"only the window of {self.only} can be seen here: name it as app in every action")
            return place + "?" + urllib.parse.urlencode({**params, "app": [self.only]}, doseq=True), body
        if method == "GET" and place in {"/health", "/stats", "/done"}:
            return path, body
        raise PermissionError(f"{method} {place} is not for this check")

    def confined(self, asked):
        """The same actions, but in this app and nowhere else, and never with the real mouse or keyboard."""
        actions = asked if isinstance(asked, list) else asked["actions"] if "actions" in asked else [asked]
        for action in actions:
            if action.get("type") not in HARMLESS or action.get("app", self.only) not in (self.only, FIRST[1]):
                raise PermissionError(f"this check only clicks in {self.only}")
            if action["type"] != "wait":
                action.update(app=self.only, mode="background")
        return asked


class Handler(BaseHTTPRequestHandler):
    server: Guard

    def do_GET(self) -> None:
        self.pass_on()

    do_POST = do_GET

    def pass_on(self) -> None:
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        try:
            path, body = self.server.judge(self.command, self.path, body)
        except (PermissionError, ValueError, KeyError, AttributeError, TypeError) as e:
            return self.reply(403, [("Content-Type", "application/json")], json.dumps({"ok": False, "error": str(e)}).encode())
        to = http.client.HTTPConnection("127.0.0.1", self.server.engine, timeout=30)
        keep = {k: v for k, v in self.headers.items() if k.lower() in {"authorization", "content-type"} or k.lower().startswith("x-eyeline")}
        try:
            to.request(self.command, path, body or None, keep)
            answer = to.getresponse()
            self.reply(answer.status, [(k, v) for k, v in answer.getheaders() if k.lower() == "content-type" or k.lower().startswith("x-")], answer.read())
        except OSError:
            self.reply(502, [], b"")
        finally:
            to.close()

    def reply(self, status: int, headers: list[tuple[str, str]], body: bytes) -> None:
        self.send_response(status)
        for name, value in headers:
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_) -> None:
        pass


def is_run_by(port: int, program: pathlib.Path) -> bool:
    """Whether this very program, and nobody else, listens at this port."""
    listening = subprocess.run(["lsof", "-nP", f"-iTCP:{port}", "-sTCP:LISTEN", "-t"], capture_output=True, text=True).stdout.split()
    if len(listening) != 1:
        return False
    path = subprocess.run(["ps", "-o", "comm=", "-p", listening[0]], capture_output=True, text=True).stdout.strip()
    return bool(path) and pathlib.Path(path).exists() and pathlib.Path(path).samefile(program)


def watch_the_owner(over: threading.Event, taken) -> None:
    """Calls `taken` as soon as a key or a button is pressed or the pointer moves. Nothing here uses the real ones."""
    before = presses(), pointer()
    while not over.wait(0.01):
        if presses() != before[0] or not near(pointer(), before[1]):
            return taken()


def main() -> int:
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--engine", type=pathlib.Path, metavar="PROGRAM", required=True)
    options.add_argument("--tests", metavar="DIR", help="where swift has built the tests, if not in bar/.build")
    given = options.parse_args()
    program = (given.engine / "Contents" / "MacOS" / "eyeline" if given.engine.suffix == ".app" else given.engine).resolve()
    over, ticks = threading.Event(), []
    with own_engine(given.engine) as eye, tempfile.TemporaryDirectory() as folder:
        port = urllib.parse.urlsplit(eye.url).port
        if port == OWNERS_PORT or not is_run_by(port, program):
            print(f"STOPPED  What answers at {eye.url} is not {program}. Nothing was done.")
            return 2
        build(pathlib.Path(folder))
        guard, window, test = Guard(port, FIRST[0]), None, None

        def taken() -> None:
            guard.stop("somebody uses the mouse or keyboard, so nothing more is done")
            if test:
                test.kill()
            if window:
                window.process.terminate()

        def count_ticks() -> None:
            while not over.wait(0.002):
                if len(window.got("tick")) > len(ticks):
                    ticks.append(time.time())

        try:
            window = Window(pathlib.Path(folder), FIRST, 200, 150, 600, 560)
            window.state()
            eye.act([{"type": "open_app", "app": FIRST[0], "front": True}])
            if not until(lambda: eye.elements()["app"] == FIRST[0], 5):
                raise Stop("the practice window did not come to the front")
            for work in (count_ticks, lambda: watch_the_owner(over, taken)):
                threading.Thread(target=work, daemon=True).start()
            test = subprocess.Popen(
                ["swift", "test", "--skip-build", *(["--scratch-path", given.tests] if given.tests else []),
                 "--package-path", str(HERE.parent.parent / "bar"), "--filter", "theSecondTimeNeedsNoAI"],
                env={**os.environ, "EYELINE_LIVE_AGAIN": "|".join([SENTENCE, "Scroll down", "Scroll up", SENTENCE]), "EYELINE_URL": guard.url,
                     "EYELINE_TOKEN": eye.token, "EYELINE_PROGRAM": str(program)},
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            said = test.communicate(timeout=120)[0]
            time.sleep(0.2)
            if guard.stopped:
                raise Stop(guard.stopped)
            ends = [float(line.split("\t")[2]) for line in said.splitlines() if line.startswith(f"AGAIN\t{SENTENCE}\t")]
            if len(ends) != 2 or len(ticks) != 2:
                print("\n".join(line for line in said.splitlines() if line.startswith(("AGAIN", "AFTER"))))
                raise Stop(f"{len(ticks)} ticks for {len(ends)} sentences: {said[-400:]}")
            first, second = ((tick - end) * 1000 for tick, end in zip(ticks, ends))
            print(f"The first time, by Claude: {first:.0f} ms after the last word.\nThe second time, without it: {second:.0f} ms.")
            return 0 if second < 300 else 1
        except (Stop, subprocess.TimeoutExpired) as e:
            print(f"STOPPED  {e}. Nothing more was clicked.")
            return 2
        finally:
            over.set()
            guard.stop("the check is over")
            if test and test.poll() is None:
                test.kill()
            if window:
                window.close()
            guard.shutdown()


if __name__ == "__main__":
    sys.exit(main())
