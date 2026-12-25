#!/usr/bin/env python3
"""Makes the small model that tells whose voice it is, for the neural chip of a Mac.

    python3 -I scripts/voice-check.py ONNX TO        (needs numpy, and the compiler that builds the bar)

ONNX is `voxceleb_resnet34_LM.onnx` of WeSpeaker, from huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM (CC BY 4.0,
26 MB). It downloads nothing. TO becomes the folder that `VoiceModel` in the bar opens:

    voice.mlmodelc    the network, for 2.5 seconds of sound, with numbers of 16 bits
    last.bin          the last table, 256 rows of 5,120 numbers, and 256 numbers to add. The bar does this step itself.
    README.md         who made the model
"""

import struct
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np

# The network gets 80 pitches at so many moments, 10 ms apart. The bar has the same number. With fewer than 200 it takes others
# for the person more often: too much of what it hears is then the edge of the sound.
MOMENTS = 248


# The format of both files is protobuf: numbered fields, each a number or some bytes.


def varint(data, at):
    value = shift = 0
    while True:
        byte = data[at]
        value |= (byte & 127) << shift
        at, shift = at + 1, shift + 7
        if byte < 128:
            return value, at


def read(data):
    """A list of (field, value)."""
    data, at, out = memoryview(data), 0, []
    while at < len(data):
        key, at = varint(data, at)
        if key & 7 == 0:
            value, at = varint(data, at)
        else:
            size = {1: 8, 5: 4}.get(key & 7)
            if size is None:
                size, at = varint(data, at)
            value, at = data[at : at + size], at + size
        out.append((key >> 3, value))
    return out


def every(message, field):
    return [value for number, value in message if number == field]


def text(value):
    return bytes(value).decode()


def number(value):
    out = bytearray()
    while value > 127:
        out.append(value & 127 | 128)
        value >>= 7
    return bytes(out) + bytes([value])


def message(*fields):
    """Text, bytes and other messages, or whole numbers."""
    out = b""
    for field, value in fields:
        if isinstance(value, int):
            out += number(field << 3) + number(value)
        else:
            value = value.encode() if isinstance(value, str) else value
            out += number(field << 3 | 2) + number(len(value)) + value
    return out


# What is in the ONNX file.


def table(raw):
    fields = read(raw)
    assert every(fields, 2) == [1], "only tables of real numbers are expected"
    return np.frombuffer(every(fields, 9)[0], "<f4").reshape(every(fields, 1))


class Step:
    def __init__(self, raw):
        fields = read(raw)
        self.inputs, self.outputs = ([text(name) for name in every(fields, field)] for field in (1, 2))
        self.kind = text(every(fields, 4)[0])
        self.settings = {text(every(setting, 1)[0]): every(setting, 8) for setting in map(read, every(fields, 5))}


# What goes into the Core ML file. The numbers of the fields are those of Apple's NeuralNetwork.proto.


def weights(numbers):
    return message((2, numbers.astype("<f2").tobytes()))


def convolution(step, tables):
    core, add = tables[step.inputs[1]], tables[step.inputs[2]]
    (high, wide), (top, left, bottom, right) = step.settings["strides"], step.settings["pads"]
    edges = message((10, message((1, top), (2, bottom))), (10, message((1, left), (2, right))))
    sizes = [(20, core.shape[2]), (20, core.shape[3]), (30, high), (30, wide), (40, 1), (40, 1)]
    return message(
        (1, core.shape[0]), (2, core.shape[1]), (10, 1), *sizes, (50, message((1, edges))), (70, 1), (90, weights(core)), (91, weights(add))
    )


def layer(step, tables, names):
    kind = {
        "Conv": lambda: (100, convolution(step, tables)),
        "Relu": lambda: (130, message((10, b""))),
        "Add": lambda: (230, b""),
    }[step.kind]()
    inputs, outputs = ([names.get(name, name) for name in some if name not in tables] for some in (step.inputs, step.outputs))
    return message((1, outputs[0]), *[(2, name) for name in inputs], *[(3, name) for name in outputs], kind)


def feature(name, shape):
    real = 65568
    return message((1, name), (3, message((5, message(*[(1, size) for size in shape], (2, real))))))


def network(steps, tables):
    """The part between the pitches and the pooling: only layers that the neural chip can do."""
    names = {steps[0].inputs[0]: "pitches", steps[-1].outputs[0]: "heard"}
    layers = [(1, layer(step, tables, names)) for step in steps]
    shapes = message((1, feature("pitches", [1, 1, 80, MOMENTS])), (10, feature("heard", [1, 256, 10, (MOMENTS + 7) // 8])))
    # Version 4 of the format, in which arrays may have four directions.
    return message((1, 4), (2, shapes), (500, message(*layers, (5, 1))))


COMPILE = """
import CoreML
let made = try MLModel.compileModel(at: URL(filePath: CommandLine.arguments[1])), to = URL(filePath: CommandLine.arguments[2])
try? FileManager.default.removeItem(at: to)
try FileManager.default.moveItem(at: made, to: to)
"""

README = """Whose voice it is: ResNet34 (large margin), trained on VoxCeleb by the WeSpeaker project. CC BY 4.0.

https://huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM
https://github.com/wenet-e2e/wespeaker

Changed for Eyeline: the same network for 2.5 seconds of sound, with numbers of 16 bits, as a Core ML model. The last step is
in last.bin.
"""


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    source, to = Path(sys.argv[1]), Path(sys.argv[2])
    graph = read(every(read(source.read_bytes()), 7)[0])
    tables = {text(every(read(raw), 8)[0]): table(raw) for raw in every(graph, 5)}
    steps = [Step(raw) for raw in every(graph, 1)]
    # Behind the first mean only the pooling comes.
    first, end = ([step.kind for step in steps].index(kind) for kind in ("Conv", "ReduceMean"))
    model = network(steps[first:end], tables)
    to.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        (Path(folder) / "voice.mlmodel").write_bytes(model)
        (Path(folder) / "main.swift").write_text(COMPILE)
        subprocess.run(["swift", f"{folder}/main.swift", f"{folder}/voice.mlmodel", str(to / "voice.mlmodelc")], check=True)
    last = next(step for step in steps if step.kind == "Gemm")
    (to / "last.bin").write_bytes(b"".join(tables[name].astype("<f2").tobytes() for name in last.inputs[1:]))
    (to / "README.md").write_text(README)


main()
