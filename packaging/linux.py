"""Makes the two packages for Linux out of a folder with everything in it: a .deb, and a .tar.gz for all others.

linux.py FOLDER ARCH VERSION OUT     ARCH is x86_64 or aarch64, OUT the folder for the packages

It needs no program of Debian, so it runs on a Mac too. A .deb is an archive of three files: "2.0", what the system has to know,
and the files themselves.
"""
import gzip
import hashlib
import io
import os
import subprocess
import sys
import tarfile
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
DEBIAN = {"x86_64": "amd64", "aarch64": "arm64"}
SIZES = [48, 64, 128, 256, 512]
# When the last change was made, if the script says so: then two packages of the same Eyeline are the same.
MADE = int(os.environ.get("SOURCE_DATE_EPOCH", time.time()))
PROGRAMS = {"eyeline-eye", "eyeline", "eyeline-mind"}
LIB = "usr/lib/eyeline"
CONTROL = """Package: eyeline
Version: {version}
Architecture: {arch}
Maintainer: Eyeline <eyeline@eyeline.invalid>
Installed-Size: {size}
Depends: libc6 (>= 2.28), libstdc++6, libgcc-s1, libasound2t64 | libasound2, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: pipewire-alsa | libasound2-plugins, at-spi2-core, xdg-desktop-portal, xdg-utils
Section: utils
Priority: optional
Description: An eye on your screen that listens, talks back and helps
 Eyeline sees your screen, listens to you, answers aloud, and can click and
 type for you. It uses the AI program that you already have, such as Claude or
 ChatGPT. Its ears and its voice work on this computer, without the internet.
"""


class Package:
    """A .tar.gz in which everything belongs to the system and nothing says who has built it."""

    def __init__(self, file):
        self.zip = gzip.GzipFile(filename="", fileobj=file, mode="wb", compresslevel=6, mtime=MADE)
        self.tar = tarfile.open(fileobj=self.zip, mode="w", format=tarfile.GNU_FORMAT)
        self.folders = set()
        self.sums, self.size = [], 0

    def entry(self, name, mode):
        above = Path(name).parent
        if str(above) not in (".", "/", ""):
            self.folder(str(above))
        info = tarfile.TarInfo("./" + name)
        info.mode, info.uname, info.gname, info.mtime = mode, "root", "root", MADE
        return info

    def folder(self, name):
        if name not in self.folders:
            self.folders.add(name)
            info = self.entry(name, 0o755)
            info.type = tarfile.DIRTYPE
            self.tar.addfile(info)

    def add(self, name, data, mode=0o644):
        """`data` is a file, or what is to be in it."""
        info = self.entry(name, mode)
        info.size = data.stat().st_size if isinstance(data, Path) else len(data)
        summed = hashlib.md5()
        with data.open("rb") if isinstance(data, Path) else io.BytesIO(data) as source:
            while part := source.read(1 << 20):
                summed.update(part)
            source.seek(0)
            self.tar.addfile(info, source)
        self.sums.append(f"{summed.hexdigest()}  {name}\n")
        self.size += info.size

    def link(self, name, to):
        info = self.entry(name, 0o777)
        info.type, info.linkname = tarfile.SYMTYPE, to
        self.tar.addfile(info)

    def all_of(self, folder, to):
        for file in sorted(path for path in folder.rglob("*") if path.is_file()):
            name = file.relative_to(folder)
            self.add(f"{to}/{name}", file, 0o755 if str(name) in PROGRAMS else 0o644)

    def close(self):
        self.tar.close()
        self.zip.close()


def icons():
    """The drawing of the icon as pictures, by their size."""
    pictures = {}
    with tempfile.TemporaryDirectory() as folder:
        for size in SIZES:
            png = Path(folder, f"{size}.png")
            command = ["sips", "-s", "format", "png", "-z", str(size), str(size), str(HERE.parent / "scripts/icon.svg"), "--out", str(png)]
            subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
            pictures[size] = png.read_bytes()
    return pictures


def deb(folder, arch, version, out, pictures):
    with tempfile.TemporaryFile() as files, tempfile.TemporaryFile() as about, out.open("wb") as package:
        data = Package(files)
        for file in sorted(path for path in folder.rglob("*") if path.is_file()):
            name = file.relative_to(folder)
            if str(name) == "LICENSES.txt":
                data.add("usr/share/doc/eyeline/copyright", file)
            else:
                data.add(f"{LIB}/{name}", file, 0o755 if str(name) in PROGRAMS else 0o644)
        # The engine is also for AIs that are used in a terminal.
        for program in ["eyeline", "eyeline-eye"]:
            data.link(f"usr/bin/{program}", f"../lib/eyeline/{program}")
        data.add("usr/share/applications/eyeline.desktop", HERE / "linux/eyeline.desktop")
        for size, picture in pictures.items():
            data.add(f"usr/share/icons/hicolor/{size}x{size}/apps/eyeline.png", picture)
        data.add("usr/share/icons/hicolor/scalable/apps/eyeline.svg", HERE.parent / "scripts/icon.svg")
        data.close()

        control = Package(about)
        control.add("control", CONTROL.format(version=version, arch=DEBIAN[arch], size=data.size // 1024).encode())
        control.add("md5sums", "".join(data.sums).encode())
        control.add("prerm", HERE / "linux/prerm", 0o755)
        control.close()

        package.write(b"!<arch>\n")
        for name, part in [("debian-binary", io.BytesIO(b"2.0\n")), ("control.tar.gz", about), ("data.tar.gz", files)]:
            size = part.seek(0, io.SEEK_END)
            part.seek(0)
            package.write(f"{name:<16}{0:<12}{0:<6}{0:<6}{'100644':<8}{size:<10}`\n".encode())
            while piece := part.read(1 << 20):
                package.write(piece)
            package.write(b"\n" * (size % 2))


def folder_for_all(folder, out, pictures):
    with out.open("wb") as file:
        package = Package(file)
        # The program keeps its name, by which the engine knows that these windows are not to be clicked.
        package.link("Eyeline/Open Eyeline", "files/eyeline-eye")
        package.add("Eyeline/Read me.txt", HERE / "linux/Read me.txt")
        package.add("Eyeline/files/eyeline.png", pictures[256])
        package.all_of(folder, "Eyeline/files")
        package.close()


def main():
    folder, arch, version, out = Path(sys.argv[1]), sys.argv[2], sys.argv[3], Path(sys.argv[4])
    pictures = icons()
    out.mkdir(parents=True, exist_ok=True)
    # Nobody finds half a package.
    for name, make in [
        (f"Eyeline-{arch}.deb", lambda to: deb(folder, arch, version, to, pictures)),
        (f"Eyeline-{arch}.tar.gz", lambda to: folder_for_all(folder, to, pictures)),
    ]:
        part = out / f".{name}.part"
        make(part)
        part.rename(out / name)
        print(f"{out / name}: {(out / name).stat().st_size / 1e6:.0f} MB")


main()
