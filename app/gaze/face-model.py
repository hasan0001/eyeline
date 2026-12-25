#!/usr/bin/env python3
"""Turns Google's face model into the form that ONNX Runtime reads, without TensorFlow. Needs numpy.

    python3 -I app/gaze/face-model.py face_landmarker.task models/face

`face_landmarker.task` is from https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/
(3,758,596 bytes, Apache 2.0). Only two of its parts are used: the one that finds a face and the one that marks 478 points on it.
The numbers stay as they are. Only the order of the axes changes, from height, width, colour to colour, height, width.
"""
import hashlib
import struct
import sys
import zipfile
from pathlib import Path

import numpy as np

SHA = "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff"
PARTS = {"face_detector.tflite": "find.onnx", "face_landmarks_detector.tflite": "marks.onnx"}
# What the answers are called from now on. "sure" is above 0 for a face, and "Identity_2" is of no use here.
NAMES = {"regressors": "places", "classificators": "scores", "Identity": "points", "Identity_1": "sure", "Identity_2": "other"}
KINDS = {0: np.float32, 1: np.float16, 2: np.int32, 3: np.uint8, 4: np.int64, 9: np.int8}


# --- Reading TensorFlow Lite, which is a FlatBuffer ---


class Table:
    def __init__(self, data, at):
        self.data, self.at = data, at
        self.fields = at - struct.unpack_from("<i", data, at)[0]
        self.size = struct.unpack_from("<H", data, self.fields)[0]

    def where(self, field):
        place = 4 + 2 * field
        off = struct.unpack_from("<H", self.data, self.fields + place)[0] if place < self.size else 0
        return self.at + off if off else None

    def number(self, field, kind="i"):
        at = self.where(field)
        return struct.unpack_from("<" + kind, self.data, at)[0] if at else 0

    def follow(self, field):
        at = self.where(field)
        return at + struct.unpack_from("<I", self.data, at)[0] if at else None

    def table(self, field):
        at = self.follow(field)
        return Table(self.data, at) if at else None

    def many(self, field, kind="i"):
        at = self.follow(field)
        return list(struct.unpack_from("<%d%s" % (struct.unpack_from("<I", self.data, at)[0], kind), self.data, at + 4)) if at else []

    def raw(self, field):
        at = self.follow(field)
        return self.data[at + 4 : at + 4 + struct.unpack_from("<I", self.data, at)[0]] if at else b""

    def tables(self, field):
        at = self.follow(field)
        places = [at + 4 + 4 * n for n in range(struct.unpack_from("<I", self.data, at)[0])] if at else []
        return [Table(self.data, place + struct.unpack_from("<I", self.data, place)[0]) for place in places]


# --- Writing ONNX, which is a Protocol Buffer ---


def varint(value):
    value &= (1 << 64) - 1
    out = bytearray()
    while value > 127:
        out.append(value & 127 | 128)
        value >>= 7
    return bytes(out + bytes([value]))


def whole(field, value):
    return varint(field << 3) + varint(value)


def piece(field, value):
    value = value.encode() if isinstance(value, str) else value
    return varint(field << 3 | 2) + varint(len(value)) + value


def attribute(name, value):
    if isinstance(value, str):
        return piece(1, name) + piece(4, value) + whole(20, 3)
    if isinstance(value, int):
        return piece(1, name) + whole(3, value) + whole(20, 2)
    return piece(1, name) + b"".join(whole(8, one) for one in value) + whole(20, 7)


def tensor(name, values):
    kind = {np.dtype(np.float32): 1, np.dtype(np.float16): 10, np.dtype(np.int64): 7}[values.dtype]
    return b"".join(whole(1, size) for size in values.shape) + whole(2, kind) + piece(8, name) + piece(9, values.tobytes())


def described(name, shape):
    sizes = b"".join(piece(1, whole(1, size)) for size in shape)
    return piece(1, name) + piece(2, piece(1, whole(1, 1) + piece(2, sizes)))


# --- From one to the other ---


class Network:
    def __init__(self, data):
        model = Table(data, struct.unpack_from("<I", data, 0)[0])
        graph, buffers = model.tables(2)[0], [one.raw(0) for one in model.tables(4)]
        self.codes = [max(one.number(0, "b"), one.number(3)) for one in model.tables(1)]
        self.shapes, self.fixed, self.names = [], {}, {}
        for number, one in enumerate(graph.tables(0)):
            shape, values = one.many(0), buffers[one.number(2, "I")]
            self.shapes.append(shape)
            self.names[number] = NAMES.get(one.raw(3).decode(), "t%d" % number)
            if values:
                self.fixed[number] = np.frombuffer(values, KINDS[one.number(1, "b")]).reshape(shape)
        self.ins, self.outs, self.steps = graph.many(1), graph.many(2), graph.tables(3)
        self.nodes, self.given, self.count = [], [], 0
        # Those whose axes are in the order of a picture still have to be turned before their numbers are put in a row.
        self.pictures = set(self.ins)

    def fresh(self, word):
        self.count += 1
        return "%s%d" % (word, self.count)

    def node(self, kind, ins, out, **attributes):
        self.nodes.append(b"".join(piece(1, one) for one in ins) + piece(2, out) + piece(4, kind)
                          + b"".join(piece(5, attribute(*one)) for one in attributes.items()))

    def give(self, values):
        """A tensor of fixed numbers. Those in half precision stay so in the file and are made whole when it is loaded."""
        name = self.fresh("w")
        self.given.append(tensor(name, np.ascontiguousarray(values)))
        if values.dtype == np.float16:
            half, name = name, self.fresh("f")
            self.node("Cast", [half], name, to=1)
        return name

    def value(self, number):
        return self.names[number]

    def active(self, which, out):
        """The name to write to, when a step is followed by a bend of its own."""
        if which == 0:
            return out, lambda: None
        before = self.fresh("a")
        if which == 1:
            return before, lambda: self.node("Relu", [before], out)
        if which == 3:
            low, high = self.give(np.float32(0).reshape(())), self.give(np.float32(6).reshape(()))
            return before, lambda: self.node("Clip", [before, low, high], out)
        sys.exit("a bend of kind %d is not known here" % which)

    def around(self, number, valid, window, strides, wide=(1, 1)):
        """How many pixels are added at the top, left, bottom and right. The odd one is at the bottom and at the right."""
        if valid:
            return [0, 0, 0, 0]
        before, after = [], []
        for size, field, stride, far in zip(self.shapes[number][1:3], window, strides, wide):
            more = max((-(-size // stride) - 1) * stride + (field - 1) * far + 1 - size, 0)
            before.append(more // 2)
            after.append(more - more // 2)
        return before + after

    def step(self, one):
        code, ins, out, options = self.codes[one.number(0, "I")], one.many(1), one.many(2)[0], one.table(4)
        name = self.value(out)
        if code == 6:  # DEQUANTIZE: only fixed numbers in half precision
            self.fixed[out] = self.fixed[ins[0]]
            return
        if all(number in self.pictures for number in ins if number not in self.fixed) and code not in (2, 22):
            self.pictures.add(out)
        if code in (3, 4):  # CONV_2D, DEPTHWISE_CONV_2D
            weights = self.fixed[ins[1]].transpose((0, 3, 1, 2) if code == 3 else (3, 0, 1, 2))
            bend, across, down = (3, 4, 5) if code == 3 else (4, 5, 6)
            to, after = self.active(options.number(bend, "b"), name)
            wide = [options.number(field) or 1 for field in (down, across)]
            window, strides = list(weights.shape[2:]), [options.number(2), options.number(1)]
            self.node("Conv", [self.value(ins[0]), self.give(weights), self.give(self.fixed[ins[2]])], to, kernel_shape=window,
                      pads=self.around(ins[0], options.number(0, "b"), window, strides, wide), strides=strides, dilations=wide,
                      group=1 if code == 3 else self.shapes[ins[0]][3])
            after()
        elif code == 17:  # MAX_POOL_2D
            to, after = self.active(options.number(5, "b"), name)
            window, strides = [options.number(4), options.number(3)], [options.number(2), options.number(1)]
            self.node("MaxPool", [self.value(ins[0])], to, kernel_shape=window, strides=strides,
                      pads=self.around(ins[0], options.number(0, "b"), window, strides))
            after()
        elif code == 0:  # ADD
            to, after = self.active(options.number(0, "b") if options else 0, name)
            self.node("Add", [self.value(number) for number in ins], to)
            after()
        elif code == 19:
            self.node("Relu", [self.value(ins[0])], name)
        elif code == 14:
            self.node("Sigmoid", [self.value(ins[0])], name)
        elif code == 54:  # PRELU
            self.node("PRelu", [self.value(ins[0]), self.give(self.fixed[ins[1]].reshape(-1, 1, 1))], name)
        elif code == 34:  # PAD
            around = self.fixed[ins[1]].astype(np.int64)[[0, 3, 1, 2]]
            self.node("Pad", [self.value(ins[0]), self.give(np.concatenate([around[:, 0], around[:, 1]]))], name)
        elif code == 22:  # RESHAPE
            before = self.value(ins[0])
            if ins[0] in self.pictures:
                before = self.fresh("r")
                self.node("Transpose", [self.value(ins[0])], before, perm=[0, 2, 3, 1])
            self.node("Reshape", [before, self.give(np.array(self.shapes[out], np.int64))], name)
        elif code == 2:  # CONCATENATION
            if any(number in self.pictures for number in ins):
                sys.exit("pictures are not joined here")
            self.node("Concat", [self.value(number) for number in ins], name, axis=options.number(0) % len(self.shapes[out]))
        else:
            sys.exit("a step of kind %d is not known here" % code)

    def onnx(self):
        for one in self.steps:
            self.step(one)
        outs = []
        for number in self.outs:
            shape = self.shapes[number]
            outs.append(described(self.value(number), [shape[0], shape[3], shape[1], shape[2]] if number in self.pictures else shape))
        _, high, wide, colours = self.shapes[self.ins[0]]
        graph = (b"".join(piece(1, one) for one in self.nodes) + piece(2, "face") + b"".join(piece(5, one) for one in self.given)
                 + piece(11, described(self.value(self.ins[0]), [1, colours, high, wide])) + b"".join(piece(12, one) for one in outs))
        return whole(1, 8) + piece(2, "eyeline") + piece(7, graph) + piece(8, piece(1, "") + whole(2, 17))


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    if hashlib.sha256(Path(sys.argv[1]).read_bytes()).hexdigest() != SHA:
        sys.exit("This is not the file that this was made for: its checksum is another one.")
    to = Path(sys.argv[2])
    to.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(sys.argv[1]) as parts:
        for part, name in PARTS.items():
            (to / name).write_bytes(Network(parts.read(part)).onnx())
            print(to / name, (to / name).stat().st_size, "bytes")


if __name__ == "__main__":
    main()
