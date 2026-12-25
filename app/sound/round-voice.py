#!/usr/bin/env python3
"""Makes the network that tells voices apart cheap for small computers: it then takes a short piece of sound as it is.

    python3 -I sound/round-voice.py ONNX ROUND.onnx
    check-voice --lighten RUNTIME ROUND.onnx WHO          (what the app then uses)

ONNX is `voxceleb_resnet34_LM.onnx` of WeSpeaker (CC BY 4.0). It needs at least two seconds of sound, because around a short
piece it sees nothing, and nothing looks a little like everybody. Here the end of the piece lies beside its beginning instead,
in every layer, as if it went on for ever. So 0.6 seconds are enough, and cost a quarter. The numbers in it stay the same.
"""

import sys
from pathlib import Path


# The format of ONNX files (protobuf), as much of it as this needs.


def varint(data, at):
    value = shift = 0
    while True:
        byte = data[at]
        value |= (byte & 127) << shift
        at, shift = at + 1, shift + 7
        if byte < 128:
            return value, at


def number(value):
    out = bytearray()
    while value > 127:
        out.append(value & 127 | 128)
        value >>= 7
    return bytes(out) + bytes([value])


def read(data):
    """A list of (field, value): whole numbers, or bytes."""
    data, at, out = memoryview(data), 0, []
    while at < len(data):
        key, at = varint(data, at)
        if key & 7 == 0:
            value, at = varint(data, at)
        elif key & 7 == 2:
            size, at = varint(data, at)
            value, at = data[at : at + size], at + size
        else:
            # Numbers of 32 bits. They are only passed on.
            assert key & 7 == 5, "this is no ONNX file that is known here"
            value, at = Short(data[at : at + 4]), at + 4
        out.append((key >> 3, value))
    return out


class Short(bytes):
    """Four bytes that have no length before them."""


def message(*fields):
    out = []
    for field, value in fields:
        if isinstance(value, int):
            out += [number(field << 3), number(value)]
        elif isinstance(value, Short):
            out += [number(field << 3 | 5), value]
        else:
            value = value.encode() if isinstance(value, str) else value
            out += [number(field << 3 | 2), number(len(value)), value]
    return b"".join(out)


def every(message, field):
    return [value for number, value in message if number == field]


def text(value):
    return bytes(value).decode()


def whole_numbers(name, values):
    """A small table of whole numbers."""
    return message((1, len(values)), (2, 7), (8, name), (9, b"".join(v.to_bytes(8, "little", signed=True) for v in values)))


def with_ends_joined(raw):
    """One convolution over three moments, which finds the last one before the first, and the first one behind the last."""
    fields = read(raw)
    (source, *weights), (name,) = ([text(value) for value in every(fields, field)] for field in (1, 2))
    settings = {text(every(read(setting), 1)[0]): setting for setting in every(fields, 5)}
    pads = [value for field, value in read(settings["pads"]) if field == 8]
    if len(pads) == 1 and not isinstance(pads[0], int):
        pads = list(pads[0])
    if pads == [0, 0, 0, 0]:
        return [bytes(raw)]
    assert pads == [1, 1, 1, 1], "another network is expected"
    last, first, joined = f"{name}_last", f"{name}_first", f"{name}_joined"
    settings["pads"] = message((1, "pads"), *[(8, value) for value in (1, 0, 1, 0)], (20, 7))
    return [
        message((1, source), (1, "round_last"), (1, "round_end"), (1, "round_time"), (2, last), (3, last), (4, "Slice")),
        message((1, source), (1, "round_begin"), (1, "round_one"), (1, "round_time"), (2, first), (3, first), (4, "Slice")),
        message((1, last), (1, source), (1, first), (2, joined), (3, joined), (4, "Concat"), (5, message((1, "axis"), (3, 3), (20, 2)))),
        message((1, joined), *[(1, weight) for weight in weights], (2, name), (3, name), (4, "Conv"), *[(5, s) for s in settings.values()]),
    ]


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    whole = read(Path(sys.argv[1]).read_bytes())
    graph, changed = [], 0
    for field, value in read(every(whole, 7)[0]):
        if field == 1 and text(every(read(value), 4)[0]) == "Conv":
            steps = with_ends_joined(value)
            changed += len(steps) > 1
            graph += [(1, step) for step in steps]
        else:
            graph.append((field, value))
    assert changed == 33, f"only {changed} of 33 layers were found"
    places = {"round_last": -1, "round_end": 2**62, "round_begin": 0, "round_one": 1, "round_time": 3}
    graph += [(5, whole_numbers(name, [value])) for name, value in places.items()]
    Path(sys.argv[2]).write_bytes(message(*[field for field in whole if field[0] != 7], (7, message(*graph))))


main()
