#!/usr/bin/env python3
"""Makes the model of the ears for Windows and Linux as good as that of the Mac, and no bigger.

    python3 -I sound/better-ear.py PARAKEET EAR TO        (needs numpy, four gigabytes of memory and some seconds)
    check-hearing --lighten RUNTIME TO LIGHT              (what the app then uses)

PARAKEET is the folder with Parakeet Ultra as ONNX (`encoder-model.int8.onnx`, `decoder_joint-model.int8.onnx`, `vocab.txt`).
Its numbers were made small with one scale for a whole table. Rows with small numbers lost up to all of their meaning, and
people with an accent lost words. EAR is the folder with the same model for the Mac (`scripts/ear.sh`), which has a scale for
each row. This program puts those numbers into the graph of the first. The size, the operators and the speed stay the same.

Every table is found by its content, so a wrong file ends with an error and not with bad ears.
"""

import re
import struct
import sys
from pathlib import Path

import numpy as np

KINDS = {1: "<f4", 2: "u1", 3: "i1", 6: "<i4", 7: "<i8"}


# The format of ONNX files (protobuf), as much of it as this needs.


def varint(data, at):
    value = shift = 0
    while True:
        byte = data[at]
        value |= (byte & 127) << shift
        at, shift = at + 1, shift + 7
        if byte < 128:
            return value, at


def as_varint(value):
    out = bytearray()
    while value > 127:
        out.append(value & 127 | 128)
        value >>= 7
    return bytes(out) + bytes([value])


def parse(data):
    """A list of (field, kind, value)."""
    data, at, out = memoryview(data), 0, []
    while at < len(data):
        key, at = varint(data, at)
        size = {1: 8, 5: 4}.get(key & 7)
        if key & 7 == 0:
            value, at = varint(data, at)
        else:
            if size is None:
                size, at = varint(data, at)
            value, at = data[at : at + size], at + size
        out.append((key >> 3, key & 7, value))
    return out


def build(fields):
    out = []
    for field, kind, value in fields:
        out.append(as_varint(field << 3 | kind))
        if kind == 0:
            out.append(as_varint(value))
        else:
            out += [as_varint(len(value)), value] if kind == 2 else [value]
    return b"".join(out)


def every(fields, field):
    return [value for number, _, value in fields if number == field]


def text(value):
    return bytes(value).decode()


class Node:
    def __init__(self, raw):
        fields = parse(raw)
        self.raw, self.inputs = raw, [text(value) for value in every(fields, 1)]
        self.name, self.op = ("".join(text(value) for value in every(fields, field)) for field in (3, 4))


class Graph:
    def __init__(self, path):
        self.whole = parse(path.read_bytes())
        self.fields = parse(every(self.whole, 7)[0])
        self.nodes = [Node(raw) for raw in every(self.fields, 1)]
        self.tables = {text(every(parse(raw), 8)[0]): raw for raw in every(self.fields, 5)}

    def table(self, name):
        fields, dims = parse(self.tables[name]), []
        for number, kind, value in fields:
            at = 0
            while number == 1 and kind == 2 and at < len(value):
                dim, at = varint(value, at)
                dims.append(dim)
            if number == 1 and kind == 0:
                dims.append(value)
        kind, raw = KINDS[every(fields, 2)[0]], every(fields, 9)
        if raw:
            return np.frombuffer(raw[0], kind).reshape(dims)
        # Small ones are written number by number.
        numbers = []
        for number, form, value in fields:
            if number == 4:
                numbers += np.frombuffer(value, "<f4").tolist()
            elif number == 5 and form == 0:
                numbers.append(value)
            elif number == 5:
                at = 0
                while at < len(value):
                    one, at = varint(value, at)
                    numbers.append(one)
        return np.array(numbers, kind).reshape(dims)

    def put(self, name, table):
        kind = next(number for number, kind in KINDS.items() if np.dtype(kind) == table.dtype)
        dims = [(1, 0, dim) for dim in table.shape]
        self.tables[name] = build([*dims, (2, 0, kind), (8, 2, name.encode()), (9, 2, table.tobytes())])

    def real(self, name):
        """A table with small numbers as real ones."""
        base = name.removesuffix("_quantized")
        return (self.table(name).astype("f4") - self.table(base + "_zero_point")) * self.table(base + "_scale")

    def write(self, path):
        # What was known about the results in between (field 13) may be wrong now, and nobody needs it.
        fields = [field for field in self.fields if field[0] not in (5, 13)]
        fields += [(5, 2, raw) for raw in self.tables.values()]
        path.write_bytes(build([field for field in self.whole if field[0] != 7] + [(7, 2, build(fields))]))


# The Mac's files: a text that tells where each table lies in a file of numbers.

PLACE = r"(\w+) = tensor<(\w+), \[([\d, ]*)\]>\(BLOBFILE\(path = [^)]*\), offset = tensor<uint64, \[\]>\((\d+)\)\)\)"


def tables_of_the_mac(folder):
    """Every table: small numbers and the scale of each row, or real numbers."""
    numbers, out = np.memmap(folder / "weights/weight.bin", "u1", "r"), {}

    def table(kind, dims, at):
        mark, _, _, begin = struct.unpack_from("<IIQQ", numbers[at : at + 24].tobytes())
        assert mark == 0xDEADBEEF, f"{folder}: no table where one should be"
        kind, dims = {"int8": "i1", "fp16": "<f2"}[kind], [int(dim) for dim in dims.split(",") if dim.strip()]
        size = int(np.prod(dims)) * np.dtype(kind).itemsize
        return numbers[begin : begin + size].view(kind).reshape(dims)

    for line in (folder / "model.mil").read_text().split("\n"):
        parts = {name: table(kind, dims, int(at)) for name, kind, dims, at in re.findall(PLACE, line) if kind in ("int8", "fp16")}
        name = re.search(r"\]> (\w+) = ", line)
        if "quantized_data" in parts and "axis = tensor<int32, []>(0)" in line:
            assert not np.any(parts["zero_point"])
            out[name[1]] = parts["quantized_data"], parts["scale"].astype("f4")
        elif "val" in parts:
            out[name[1]] = parts["val"].astype("f4")
    return out


def error(mine, better):
    return float(np.sqrt(((mine - better) ** 2).sum() / ((better**2).sum() + 1e-20)))


def real(table):
    """With one scale for each row."""
    if not isinstance(table, tuple):
        return table
    numbers, scales = table
    return numbers * scales.reshape(-1, *[1] * (numbers.ndim - 1))


def closest(mine, tables):
    """The table with the same numbers, or none, and how much mine is off. 64 rows of a big one are enough to choose."""

    def some(table):
        numbers, scales = table if isinstance(table, tuple) else (table, np.ones(len(table), "f4"))
        step = max(len(numbers) // 64, 1) if numbers.size > 100_000 else 1
        return real((numbers[::step], scales[::step]))

    alike = [name for name, table in tables.items() if (table[0] if isinstance(table, tuple) else table).shape == mine.shape]
    _, name = min(((error(some(mine), some(tables[name])), name) for name in alike), default=(9, None))
    off = error(mine, real(tables[name])) if name else 9
    return (name if off < 0.5 else None), off


def in_rows(table):
    """Real numbers as small ones, with a scale for each row."""
    if isinstance(table, tuple):
        return table
    scales = np.abs(table).max(axis=1) / 127
    return np.round(table / scales[:, None]).astype("i1"), scales


def make_better(graph, tables, count):
    found, worst = 0, 0
    for node in graph.nodes:
        if node.op not in ("MatMulInteger", "ConvInteger"):
            continue
        name, is_flat = node.inputs[1], node.op == "MatMulInteger"
        mine = graph.real(name)
        match, off = closest(mine.T if is_flat else mine, tables)
        if not match:
            # The Mac has these in another form, and here they are good enough: 1 % off.
            assert "/linear_pos/" in node.name, f"{node.name} is not in the Mac's model"
            continue
        numbers, scales = in_rows(tables.pop(match))
        # The same numbers moved by 128: old processors count wrong with those below zero.
        numbers = (numbers.astype("i2") + 128).astype("u1")
        base = name.removesuffix("_quantized")
        graph.put(name, np.ascontiguousarray(numbers.T) if is_flat else numbers)
        graph.put(base + "_scale", scales if is_flat else scales.reshape(-1, *[1] * (numbers.ndim - 2)))
        graph.put(base + "_zero_point", np.array(128, "u1"))
        found, worst = found + 1, max(worst, off)
    assert found == count, f"only {found} of {count} tables were found"
    print(f"{found} tables are better now, the worst was {100 * worst:.0f} % off")


README = """Parakeet Ultra, a speech model by Moondream, trained further from NVIDIA's Parakeet TDT 0.6b v3. CC BY 4.0.

https://huggingface.co/moondream/parakeet-ultra
https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3

Changed for Eyeline: the graph is that of the export to ONNX, the numbers are those of FluidInference's build for Core ML
(https://huggingface.co/FluidInference/parakeet-ultra-coreml, CC BY 4.0).
"""


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    parakeet, ear, to = map(Path, sys.argv[1:])
    to.mkdir(parents=True, exist_ok=True)
    for name, part, count in [
        ("encoder-model.int8.onnx", "Encoder.mlmodelc", 270),
        ("decoder_joint-model.int8.onnx", "JointDecisionv3.mlmodelc", 3),
    ]:
        graph = Graph(parakeet / name)
        make_better(graph, tables_of_the_mac(ear / part), count)
        graph.write(to / name)
    (to / "vocab.txt").write_bytes((parakeet / "vocab.txt").read_bytes())
    (to / "README.md").write_text(README)


main()
