"""Differential test of every code-block style combination, Trasluz against OpenJPEG.

Usage: python tools/oracle/j2k_styles.py [seed] [count]

Pillow cannot ask OpenJPEG for bypass, reset, termination, vertically causal,
predictable termination or segmentation symbols, so this file carries its own
tier-1 encoder, written from T.800 Annexes C and D and not from Trasluz's code.
OpenJPEG decodes every stream too: it, not this encoder, is the reference.
"""
import collections
import os
import random
import struct
import sys
import tempfile

import numpy as np

from common import LOSSLESS, dicom, openjpeg_decode, segment, trasluz_decode

# T.800 table C.2: Qe, next MPS, next LPS, switch.
STATES = [
    (0x5601, 1, 1, 1), (0x3401, 2, 6, 0), (0x1801, 3, 9, 0), (0x0AC1, 4, 12, 0),
    (0x0521, 5, 29, 0), (0x0221, 38, 33, 0), (0x5601, 7, 6, 1), (0x5401, 8, 14, 0),
    (0x4801, 9, 14, 0), (0x3801, 10, 14, 0), (0x3001, 11, 17, 0), (0x2401, 12, 18, 0),
    (0x1C01, 13, 20, 0), (0x1601, 29, 21, 0), (0x5601, 15, 14, 1), (0x5401, 16, 14, 0),
    (0x5101, 17, 15, 0), (0x4801, 18, 16, 0), (0x3801, 19, 17, 0), (0x3401, 20, 18, 0),
    (0x3001, 21, 19, 0), (0x2801, 22, 19, 0), (0x2401, 23, 20, 0), (0x2201, 24, 21, 0),
    (0x1C01, 25, 22, 0), (0x1801, 26, 23, 0), (0x1601, 27, 24, 0), (0x1401, 28, 25, 0),
    (0x1201, 29, 26, 0), (0x1101, 30, 27, 0), (0x0AC1, 31, 28, 0), (0x09C1, 32, 29, 0),
    (0x08A1, 33, 30, 0), (0x0521, 34, 31, 0), (0x0441, 35, 32, 0), (0x02A1, 36, 33, 0),
    (0x0221, 37, 34, 0), (0x0141, 38, 35, 0), (0x0111, 39, 36, 0), (0x0085, 40, 37, 0),
    (0x0049, 41, 38, 0), (0x0025, 42, 39, 0), (0x0015, 43, 40, 0), (0x0009, 44, 41, 0),
    (0x0005, 45, 42, 0), (0x0001, 45, 43, 0), (0x5601, 46, 46, 0),
]
RUN, UNIFORM = 17, 18
BYPASS, RESET, TERMALL, CAUSAL, SEGSYM = 1, 2, 4, 8, 32


def fresh_contexts():
    contexts = [[0, 0] for _ in range(19)]
    contexts[0][0], contexts[RUN][0], contexts[UNIFORM][0] = 4, 3, 46
    return contexts


class MqCoder:
    """Annex C.2 software conventions encoder."""

    def __init__(self, contexts):
        self.contexts, self.a, self.c, self.ct = contexts, 0x8000, 0, 12
        self.out = [0]

    def byteout(self):
        if self.out[-1] == 0xFF:
            self.stuffed()
        elif self.c < 0x8000000:
            self.plain()
        else:
            self.out[-1] += 1
            if self.out[-1] == 0xFF:
                self.c &= 0x7FFFFFF
                self.stuffed()
            else:
                self.plain()

    def stuffed(self):
        self.out.append((self.c >> 20) & 0xFF)
        self.c &= 0xFFFFF
        self.ct = 7

    def plain(self):
        self.out.append((self.c >> 19) & 0xFF)
        self.c &= 0x7FFFF
        self.ct = 8

    def put(self, bit, context):
        state = self.contexts[context]
        qe, mps, lps, switch = STATES[state[0]]
        self.a -= qe
        if bit == state[1]:
            if self.a & 0x8000:
                self.c += qe
                return
            if self.a < qe:
                self.a = qe
            else:
                self.c += qe
            state[0] = mps
        else:
            if self.a < qe:
                self.c += qe
            else:
                self.a = qe
            if switch:
                state[1] ^= 1
            state[0] = lps
        while True:
            self.a = (self.a << 1) & 0xFFFF
            self.c <<= 1
            self.ct -= 1
            if self.ct == 0:
                self.byteout()
            if self.a & 0x8000:
                break

    def finish(self):
        limit = self.c + self.a
        self.c |= 0xFFFF
        if self.c >= limit:
            self.c -= 0x8000
        for _ in range(2):
            self.c <<= self.ct
            self.byteout()
        data = self.out[1:]
        if data and data[-1] == 0xFF:
            data.pop()
        return bytes(data)


class RawCoder:
    def __init__(self, drop_ones):
        self.out, self.bits, self.drop_ones = [], [], drop_ones

    def put(self, bit, _context):
        self.bits.append(bit)
        self.pack(False)

    def pack(self, final):
        room = 7 if self.out and self.out[-1] == 0xFF else 8
        if final and self.bits:
            self.bits += [1] * (room - len(self.bits))
        if len(self.bits) == room:
            self.out.append(int("".join(map(str, self.bits)), 2))
            self.bits = []

    def finish(self):
        self.pack(True)
        data = list(self.out)
        if self.drop_ones:  # legal: the decoder reads ones past the end
            while data and (data[-1] == 0xFF or (data[-1] == 0x7F and data[-2:-1] == [0xFF])):
                data.pop()
        elif data and data[-1] == 0xFF:
            data.append(0x7F)
        return bytes(data)


class Block:
    """Annex D bit-plane coder for one LL code-block."""

    def __init__(self, values, style):
        self.h, self.w = values.shape
        self.mag = [[abs(int(v)) for v in row] for row in values]
        self.neg = [[int(v < 0) for v in row] for row in values]
        self.sig = [[0] * self.w for _ in range(self.h)]
        self.style = style
        self.refined, self.member = set(), set()

    def s(self, x, y, from_y):
        if not (0 <= x < self.w and 0 <= y < self.h):
            return 0
        if self.style & CAUSAL and y > from_y and y % 4 == 0:
            return 0
        return self.sig[y][x]

    def around(self, x, y):
        h = self.s(x - 1, y, y) + self.s(x + 1, y, y)
        v = self.s(x, y - 1, y) + self.s(x, y + 1, y)
        d = sum(self.s(x + i, y + j, y) for i in (-1, 1) for j in (-1, 1))
        return h, v, d

    def zero_context(self, x, y):  # table D.1, LL and LH column
        h, v, d = self.around(x, y)
        if h == 2:
            return 8
        if h == 1:
            return 7 if v else (6 if d else 5)
        if v == 2:
            return 4
        if v == 1:
            return 3
        return min(d, 2)

    def sign(self, coder, x, y):  # tables D.2 and D.3
        def part(i, j):
            return self.s(i, j, y) * (1 - 2 * self.neg[j][i]) if self.s(i, j, y) else 0

        h = max(-1, min(1, part(x - 1, y) + part(x + 1, y)))
        v = max(-1, min(1, part(x, y - 1) + part(x, y + 1)))
        flip = int(h < 0 or (h == 0 and v < 0))
        if flip:
            h, v = -h, -v
        context = {(1, 1): 13, (1, 0): 12, (1, -1): 11, (0, 1): 10, (0, 0): 9}[(h, v)]
        raw = isinstance(coder, RawCoder)
        coder.put(self.neg[y][x] if raw else self.neg[y][x] ^ flip, context)
        self.sig[y][x] = 1

    def scan(self):
        for top in range(0, self.h, 4):
            for x in range(self.w):
                for y in range(top, min(top + 4, self.h)):
                    yield x, y

    def significance(self, coder, plane):
        self.member = set()
        self.old = {(x, y) for x, y in self.scan() if self.sig[y][x]}
        for x, y in self.scan():
            if not self.sig[y][x] and any(self.around(x, y)):
                bit = self.mag[y][x] >> plane & 1
                coder.put(bit, self.zero_context(x, y))
                self.member.add((x, y))
                if bit:
                    self.sign(coder, x, y)

    def refinement(self, coder, plane):
        for x, y in self.scan():
            if (x, y) in self.old:
                if (x, y) in self.refined:
                    context = 16
                else:
                    context = 15 if any(self.around(x, y)) else 14
                coder.put(self.mag[y][x] >> plane & 1, context)
                self.refined.add((x, y))

    def cleanup(self, coder, plane):
        for top in range(0, self.h, 4):
            for x in range(self.w):
                rows = list(range(top, min(top + 4, self.h)))
                quiet = len(rows) == 4 and not any(
                    self.sig[y][x] or (x, y) in self.member or any(self.around(x, y))
                    for y in rows)
                if quiet:
                    ones = [i for i, y in enumerate(rows) if self.mag[y][x] >> plane & 1]
                    coder.put(int(bool(ones)), RUN)
                    if not ones:
                        continue
                    coder.put(ones[0] >> 1, UNIFORM)
                    coder.put(ones[0] & 1, UNIFORM)
                    self.sign(coder, x, rows[ones[0]])
                    rows = rows[ones[0] + 1:]
                for y in rows:
                    if self.sig[y][x] or (x, y) in self.member:
                        continue
                    bit = self.mag[y][x] >> plane & 1
                    coder.put(bit, self.zero_context(x, y))
                    if bit:
                        self.sign(coder, x, y)
        self.member = set()
        if self.style & SEGSYM:
            for bit in (1, 0, 1, 0):
                coder.put(bit, UNIFORM)

    def encode(self, planes, passes, drop_ones):
        """[(number of passes, bytes)] per terminated codeword segment."""
        contexts, coder, count, out = fresh_contexts(), None, 0, []
        for index in range(passes):
            kind = (index + 2) % 3  # 0 significance, 1 refinement, 2 cleanup
            plane = planes - 1 - (index + 2) // 3
            raw = bool(self.style & BYPASS) and index >= 10 and kind != 2
            if coder is None:
                coder = RawCoder(drop_ones) if raw else MqCoder(contexts)
            [self.significance, self.refinement, self.cleanup][kind](coder, plane)
            count += 1
            if self.style & RESET:
                contexts[:] = fresh_contexts()
            ends = index + 1 == passes or self.style & TERMALL
            if self.style & BYPASS and index >= 9 and kind != 0:
                ends = True
            if ends:
                out.append((count, coder.finish()))
                coder, count = None, 0
        return out


class Header:
    def __init__(self):
        self.out, self.bits = [], []

    def put(self, value, width):
        for shift in reversed(range(width)):
            self.bits.append(value >> shift & 1)
            if len(self.bits) == (7 if self.out and self.out[-1] == 0xFF else 8):
                self.flush()

    def flush(self):
        room = 7 if self.out and self.out[-1] == 0xFF else 8
        self.bits += [0] * (room - len(self.bits))
        self.out.append(int("".join(map(str, self.bits)), 2))
        self.bits = []

    def finish(self):
        if self.bits:
            self.flush()
        if self.out[-1] == 0xFF:
            self.out.append(0)
        return bytes(self.out)


def passes_code(header, count):
    if count == 1:
        header.put(0, 1)
    elif count == 2:
        header.put(2, 2)
    elif count <= 5:
        header.put(3, 2)
        header.put(count - 3, 2)
    elif count <= 36:
        header.put(15, 4)
        header.put(count - 6, 5)
    else:
        header.put(511, 9)
        header.put(count - 37, 7)


def packets(rng, segments, layers, zero_planes):
    """Spread the passes over the layers, cutting segments anywhere."""
    total = sum(count for count, _ in segments)
    cuts = sorted(rng.choices(range(total + 1), k=layers - 1)) + [total]
    pieces, done, seen, lblock, body = b"", 0, False, 3, None
    remaining = [[count, data] for count, data in segments]
    for cut in cuts:
        header, body = Header(), b""
        wanted = cut - done
        if not wanted:
            header.put(0 if rng.random() < 0.5 else 1, 1)
            if header.bits[-1]:
                header.put(0, 1)  # non-empty packet, block not included yet
            pieces += header.finish()
            continue
        header.put(1, 1)
        header.put(1, 1)
        if not seen:
            header.put(1, zero_planes + 1)
            seen = True
        passes_code(header, wanted)
        parts = []
        while wanted:
            count, data = remaining[0]
            take = min(count, wanted)
            cut_at = len(data) if take == count else rng.randint(0, len(data))
            parts.append((take, data[:cut_at]))
            remaining[0] = [count - take, data[cut_at:]]
            if take == count:
                remaining.pop(0)
            wanted -= take
        done = cut
        need = max(len(data).bit_length() - (take.bit_length() - 1) for take, data in parts)
        grow = max(0, need - lblock)
        header.put((1 << grow + 1) - 2, grow + 1)
        lblock += grow
        for take, data in parts:
            header.put(len(data), lblock + take.bit_length() - 1)
            body += data
        pieces += header.finish() + body
    return pieces


def build(rng, style):
    bits = rng.choice([8, 12, 16])
    rows, cols = rng.randint(1, 17), rng.randint(1, 17)
    noise = np.random.default_rng(rng.randrange(1 << 30))
    top = (1 << bits) - 1
    if rng.random() < 0.5:
        image = noise.integers(0, top + 1, (rows, cols))
    else:
        y, x = np.mgrid[0:rows, 0:cols]
        image = np.clip((x * 37 + y * 91) * (top // 255) + noise.integers(0, 9, (rows, cols)), 0, top)
    values = image.astype(np.int64) - (1 << (bits - 1))
    planes = max(int(np.abs(values).max()).bit_length(), 1)
    if not np.abs(values).any():
        values[0, 0] = 1
    passes = 3 * planes - 2
    if rng.random() < 0.4:
        passes = rng.randint(1, passes)
    layers = rng.choice([1, 1, 2, 3, 6])
    segments = Block(values, style).encode(planes, passes, rng.random() < 0.5)
    data = packets(rng, segments, layers, bits + 1 - planes)
    size = struct.pack(">HIIIIIIIIHBBB", 0, cols, rows, 0, 0, cols, rows, 0, 0, 1, bits - 1, 1, 1)
    main = b"\xff\x4f" + segment(0x51, size)
    main += segment(0x52, struct.pack(">BBHBBBBBB", 0, 0, layers, 0, 0, 4, 4, style, 1))
    main += segment(0x5C, bytes([2 << 5, bits << 3]))
    tile = segment(0x90, struct.pack(">HIBB", 0, 14 + len(data), 0, 1)) + b"\xff\x93" + data
    text = "style=%d %dx%d bits=%d planes=%d passes=%d layers=%d" % (
        style, cols, rows, bits, planes, passes, layers)
    return main + tile + b"\xff\xd9", rows, cols, bits, image if passes == 3 * planes - 2 else None, text


def main():
    seed = int(sys.argv[1]) if len(sys.argv) > 1 else 1
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 640
    rng = random.Random(seed)
    stats, bad, cases = collections.Counter(), [], []
    with tempfile.TemporaryDirectory(prefix="trasluz-j2k-") as work:
        for index in range(count):
            stream, rows, cols, bits, image, text = build(rng, index % 64)
            path = os.path.join(work, "%d.dcm" % index)
            with open(path, "wb") as out:
                out.write(dicom(stream, rows, cols, 1, bits, False, LOSSLESS))
            cases.append((path, openjpeg_decode(stream, False, bits), image, text))
        results = trasluz_decode([case[0] for case in cases])
    for (_, reference, image, text), (status, got) in zip(cases, results):
        if reference is None:
            stats["OpenJPEG refuses (encoder fault)"] += 1
            bad.append("OpenJPEG refuses | " + text)
            continue
        if image is not None and not np.array_equal(reference, image.reshape(-1)):
            stats["OpenJPEG differs from source (encoder fault)"] += 1
            bad.append("OpenJPEG != source | " + text)
        if got is None:
            stats["Trasluz refuses"] += 1
            bad.append("%s | %s" % (status, text))
        elif not np.array_equal(got, reference):
            stats["WRONG"] += 1
            bad.append("max diff %d | %s" % (int(np.abs(got - reference).max()), text))
        else:
            stats["exact" + ("" if image is not None else " (truncated passes)")] += 1
    print("seed %d: %s" % (seed, dict(sorted(stats.items()))))
    for line in bad[:12]:
        print("  " + line)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
