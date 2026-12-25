"""Turns the drawing of the icon into an .ico for Windows. Usage: icon.py DRAWING.svg ICON.ico (on a Mac)"""
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]

pictures = []
with tempfile.TemporaryDirectory() as folder:
    for size in SIZES:
        png = Path(folder, f"{size}.png")
        command = ["sips", "-s", "format", "png", "-z", str(size), str(size), sys.argv[1], "--out", str(png)]
        subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
        pictures.append(png.read_bytes())

at = 6 + 16 * len(SIZES)
icon = struct.pack("<HHH", 0, 1, len(SIZES))
for size, picture in zip(SIZES, pictures):
    icon += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(picture), at)
    at += len(picture)
Path(sys.argv[2]).write_bytes(icon + b"".join(pictures))
