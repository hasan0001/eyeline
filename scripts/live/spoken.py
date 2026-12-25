"""Checks on the real macOS desktop that a simple sentence is carried out at once, without an AI.

It puts one test window of its own in front, starts an engine of its own, and lets the bar's own code hear sentences word
by word, as if somebody said them. The microphone, the voice and the AI are stand-ins; the rest is real. It acts only in
its own window, uses its own window in front, and closes it at the end. Leave the mouse and keyboard alone meanwhile.

    python3 scripts/live/spoken.py --engine target/Eyeline.app

Build the tests first: swift build --build-tests --package-path bar
"""
import argparse
import os
import pathlib
import subprocess
import sys
import tempfile
import time

from check import COVER, FIRST, HERE, Check, Stop, Window, build, own_engine, until


def main() -> int:
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--engine", type=pathlib.Path, metavar="PROGRAM", required=True)
    engine = options.parse_args().engine
    windows: list[Window] = []
    with own_engine(engine) as eye, tempfile.TemporaryDirectory() as folder:
        build(pathlib.Path(folder))
        try:
            windows.append(Window(pathlib.Path(folder), FIRST, 200, 150, 600, 560))
            windows.append(Window(pathlib.Path(folder), COVER, 900, 150, 300, 200))
            first = windows[0]
            check = Check(eye, *windows)
            check.bring_forward(first)
            before = first.state()
            first.events.clear()
            sentences = ["Click on press me", "Click on tick", "Scroll down", "Type hello there", "Select all", "Type good morning",
                         "Click on not now", "Click on first"]
            began = time.monotonic()
            said = subprocess.run(
                ["swift", "test", "--skip-build", "--package-path", str(HERE.parent.parent / "bar"), "--filter", "whatIsSaidIsDoneByTheRealEngine"],
                env={**os.environ, "EYELINE_LIVE_SAY": "|".join(sentences), "EYELINE_URL": eye.url, "EYELINE_TOKEN": eye.token},
                capture_output=True, text=True, timeout=90)
            told = {line.split("\t")[1]: line.split("\t")[2:] for line in said.stdout.splitlines() if line.startswith("SPOKEN")}
            if not told:
                raise Stop(f"the bar said nothing: {(said.stdout + said.stderr)[-600:]}")
            until(lambda: first.state()["text"] == "good morning", 0.5)
            after = first.state()

            def left_to_the_ai(sentence: str) -> bool:
                return told.get(sentence, ["", ""])[1] == "left to the AI"

            typed = after["text"] == "good morning"
            happened = {
                "Click on press me": len(first.got("button")) == 1,
                "Click on tick": bool(first.got("tick", on=True)),
                "Scroll down": after["scrolled"] > before["scrolled"] + 1,
                "Type hello there": typed and told.get("Type hello there", ["-"])[0] != "-",
                # Without it the second text would stand after the first.
                "Select all": typed and told.get("Select all", ["-"])[0] != "-",
                "Type good morning": typed,
                # It is greyed out, and "first" can mean anything.
                "Click on not now": left_to_the_ai("Click on not now"),
                "Click on first": left_to_the_ai("Click on first"),
            }
            for sentence in sentences:
                took, outcome = told.get(sentence, ["-", "never said"])
                check.say(f"“{sentence}” ({took} ms after the last word)", happened[sentence], f"{outcome}; the window: {after}")
            print(f"{'All checks passed' if not check.failed else f'{check.failed} checks failed'}, in {time.monotonic() - began:.0f} seconds.")
            return 1 if check.failed else 0
        except Stop as e:
            print(f"STOPPED  {e}. Nothing more was clicked or typed.")
            return 2
        finally:
            for window in windows:
                window.close()


if __name__ == "__main__":
    sys.exit(main())
