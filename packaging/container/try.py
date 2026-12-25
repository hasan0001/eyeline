"""Uses the container as an AI does, over MCP, and ends with 1 when something of it does not work.

    python3 packaging/container/try.py docker run -i --rm --shm-size=1g eyeline
"""
import base64
import json
import subprocess
import sys
import threading
import time
from pathlib import Path

LIMIT = 180


class Connection:
    def __init__(self, command):
        self.program = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.last = 0
        limit = threading.Timer(LIMIT, self.program.kill)
        limit.daemon = True
        limit.start()

    def tell(self, message):
        self.program.stdin.write(json.dumps({"jsonrpc": "2.0"} | message) + "\n")
        self.program.stdin.flush()

    def ask(self, method, **params):
        self.last += 1
        self.tell({"id": self.last, "method": method, "params": params})
        for line in self.program.stdout:
            if not line.startswith("{"):
                sys.exit(f"FAILED: something else writes to the output of the AI: {line!r}")
            answer = json.loads(line)
            if answer.get("id") == self.last:
                if "error" in answer:
                    sys.exit(f"{method}: {answer['error']}")
                return answer["result"]
        sys.exit(f"{method}: the container ended without an answer, {self.program.wait()}")

    def use(self, tool, **arguments):
        """What the tool says, and its pictures."""
        result = self.ask("tools/call", name=tool, arguments=arguments)
        words = "\n".join(part["text"] for part in result["content"] if part["type"] == "text")
        pictures = [base64.b64decode(part["data"]) for part in result["content"] if part["type"] == "image"]
        print(f"--- {tool} {json.dumps(arguments)[:150]}\n{words[:700]}\n{[len(one) for one in pictures]} bytes of pictures")
        for one in pictures:
            Path(f"picture-{self.last}.jpg").write_bytes(one)
        return words, pictures


def until(what, check, seconds=30):
    """The first answer that is something. What does not come in time ends the whole try."""
    end = time.monotonic() + seconds
    while not (found := check()):
        if time.monotonic() > end:
            sys.exit(f"FAILED: {what}")
        time.sleep(1)
    print(f"OK: {what}")
    return found


def main():
    began = time.monotonic()
    ai = Connection(sys.argv[1:])
    client = {"name": "try", "version": "1"}
    ai.ask("initialize", protocolVersion="2025-06-18", capabilities={}, clientInfo=client)
    ai.tell({"method": "notifications/initialized"})
    names = [tool["name"] for tool in ai.ask("tools/list")["tools"]]
    print(f"answers after {time.monotonic() - began:.1f} s: {names}")
    assert {"look", "act", "elements"} <= set(names), names

    until("it sees the screen", lambda: [one for one in ai.use("look")[1] if one[:2] == b"\xff\xd8"])
    ai.use("act", actions=[{"type": "open_app", "app": "Mousepad", "front": True}])
    until("the editor is open, and it reads its menus", lambda: "File" in ai.use("elements", app="Mousepad")[0])
    ai.use("act", app="Mousepad", actions=[{"type": "type", "text": "Written by an AI in a box"}])
    until("it types, and reads what stands there", lambda: "in a box" in ai.use("elements", app="Mousepad")[0])
    ai.use("act", actions=[{"type": "open", "url": "https://example.com", "front": True}])
    # Without a name it is the app in front.
    until("the browser is open", lambda: "irefox" in ai.use("elements")[0], 60)
    until("the page is there", lambda: "xample" in ai.use("elements")[0], 60)
    ai.use("look")
    ai.program.stdin.close()
    print(f"all of it works, in {time.monotonic() - began:.0f} s; the container ended with {ai.program.wait(20)}")


main()
