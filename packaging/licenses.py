"""Prints one text with the makers and licences of everything in a package.

licenses.py SOUND TARGET     SOUND is the folder "sound" of the package, TARGET the target of Rust that it is for
licenses.py mac              only the pieces of others' Rust in the programs for the Mac; the rest is in packaging/mac/LICENSES.txt
"""
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LINE = "\n" + "=" * 100 + "\n"
RUST = "Rust crates in the programs. Each has its page, its makers and its licence at https://crates.io/crates/NAME\n\n"
SMALL = ROOT / "src/orders/small"
MODELS = {"ears": "The ears", "voice": "The voice", "who": "Whose voice it is", "face": "Where the eyes are"}


def without_head(text):
    """Some papers begin with lines for a website, between two rows of dashes."""
    parts = text.split("---\n", 2)
    return parts[2] if text.startswith("---\n") and len(parts) == 3 else text


def crates(target, manifests=("Cargo.toml", "app/Cargo.toml")):
    """Every piece of others' Rust in the programs: its name and version, and its licence."""
    found = set()
    for manifest in manifests:
        command = ["cargo", "tree", "--manifest-path", str(ROOT / manifest), "--workspace", "--target", target]
        command += ["-e", "normal", "--prefix", "none", "--format", "{p}|{l}", "--offline"]
        for line in subprocess.run(command, check=True, capture_output=True, text=True).stdout.splitlines():
            crate, _, licence = line.removesuffix(" (*)").partition("|")
            # Those with a place on this disk are Eyeline's own.
            if crate and "(/" not in crate:
                found.add(f"{crate.replace(' (proc-macro)', '')}: {licence or 'see its page'}")
    return RUST + "\n".join(sorted(found, key=str.lower)) + "\n"


def small():
    """The tiny model that is in the engine itself."""
    return f"What finds the button that somebody means\n\n{(SMALL / 'README.md').read_text().strip()}\n\n{(SMALL / 'LICENSE').read_text().strip()}\n"


def main():
    if sys.argv[1:] == ["mac"]:
        return sys.stdout.write(LINE + small() + LINE + crates("aarch64-apple-darwin", ("Cargo.toml", "app/Cargo.toml", "voice/Cargo.toml")))
    sound, target = Path(sys.argv[1]), sys.argv[2]
    texts = ["Eyeline comes with work of others. Thank you to all of them.\n"]
    for folder in sorted(path for path in sound.iterdir() if path.is_dir()):
        readme = folder / "README.md"
        if not readme.is_file():
            sys.exit(f"{folder} does not say who made it: there is no README.md in it")
        texts.append(f"{MODELS.get(folder.name, folder.name)} (sound/{folder.name})\n\n{without_head(readme.read_text()).strip()}\n")
        licence = folder / "LICENSE"
        if licence.is_file():
            texts.append(f"The licence of sound/{folder.name}\n\n{licence.read_text().strip()}\n")
    texts.append(small())
    texts.append("CC BY 4.0 is at https://creativecommons.org/licenses/by/4.0/legalcode\n")
    runtime = ROOT / "models/runtime"
    texts.append(f"ONNX Runtime 1.32.0, which runs the ears and the eyes, https://github.com/microsoft/onnxruntime\n\n{(runtime / 'LICENSE').read_text().strip()}\n")
    texts.append(crates(target))
    texts.append(f"What ONNX Runtime itself comes with\n\n{(runtime / 'ThirdPartyNotices.txt').read_text(errors='replace').strip()}\n")
    sys.stdout.write(LINE.join(texts))


main()
