"""Differential test: random JPEG 2000 streams, Trasluz against OpenJPEG.

Usage: python tools/oracle/j2k_fuzz.py [seed] [count]
Needs numpy and Pillow; build first with
  cargo build --offline --release --example decode_raw

Exit code 1 when any lossless sample differs, any lossy sample differs by more
than `allowance` says, or Trasluz refuses a stream OpenJPEG decodes. The allowance
is OpenJPEG's own error, as it rounds a constant. A failure in 15 or 16 bits can
be told apart with a copy of Trasluz where `INV_K` in `dwt.rs` is
`1.625_732_4 / 2.0`: with it no difference was over 1 in any precision.

Pillow's JPEG 2000 encoder sometimes corrupts its own memory while making the
cases, and Python dies (0xC0000374 on Windows, exit code 127 in Git Bash).
Trasluz runs in another process and is not involved. Nothing was compared then:
run the seed again. The encoder can also write garbage into a stream, as seen
in images of a few pixels: Trasluz refuses more coding passes than bit-planes,
which OpenJPEG lets through. So a refused case is encoded again, and when the
same input gives other bytes it is counted apart, as "encoder not repeatable".
"""
import collections
import faulthandler
import io
import os
import random
import struct
import sys
import tempfile

import numpy as np
from PIL import Image

from common import LOSSLESS, LOSSY, dicom, openjpeg_decode, segment, segments, trasluz_decode


def picture(rng, seed, rows, cols, samples, top):
    noise = np.random.default_rng(seed)
    kind = rng.randrange(5)
    if kind == 0:
        data = noise.integers(0, top + 1, (rows, cols, samples))
    elif kind == 1:
        y, x = np.mgrid[0:rows, 0:cols]
        data = ((x * 7 + y * 13) * (top // 255) % (top + 1))[:, :, None]
        data = np.clip(data + noise.integers(0, 3, (rows, cols, samples)), 0, top)
    elif kind == 2:
        data = np.where(noise.random((rows, cols, samples)) < 0.05, top, 0)
    elif kind == 3:
        # The largest coefficients: checks, stripes and noise of full contrast.
        y, x = np.mgrid[0:rows, 0:cols]
        width = rng.randint(1, 4)
        checks = [(x // width + y // width) % 2, (x // width) % 2, (x * y // width) % 2]
        on = rng.choice(checks + [noise.integers(0, 2, (rows, cols))])
        data = np.repeat((on * top)[:, :, None], samples, axis=2)
    else:
        data = np.full((rows, cols, samples), top // 3)
    return data


def set_precision(codestream, bits, signed):
    """Pillow only writes 8 and 16 bits: the same coefficients, fewer bits."""
    start = next(start for marker, start, _ in segments(codestream)[0] if marker == 0x51)
    out = bytearray(codestream)
    out[start + 40] = (bits - 1) | (0x80 if signed else 0)
    return bytes(out)


def allowance(bits):
    """Largest lossy difference that is OpenJPEG's own error.

    It uses 1.625732422 for 2/K, 3.3e-5 less than the exact 1.625786132, so
    the error grows with the size of the samples. The most seen in some 6700
    lossy streams was 6 in 16 bits, 2 in 15, and 1 (rounding) in 14 or less.
    """
    return max(1, 8 >> (16 - bits))


def side(rng):
    return rng.choice([1, 2, 3, rng.randint(1, 40), rng.randint(1, 150)])


def rewrite(codestream, rng):
    """Legal header rewrites Pillow cannot ask OpenJPEG to produce."""
    found, end = segments(codestream)
    table = {marker: codestream[start + 4 : stop] for marker, start, stop in found}
    qcd = table[0x5C]
    choice = rng.choice(["derived", "qcc-first", "tile-qcd", "tile-qcd-over-main-qcc"])
    samples = struct.unpack(">H", table[0x51][34:36])[0]
    wrong = bytes([qcd[0]]) + bytes(b ^ 0x08 if i % 2 == 0 else b for i, b in enumerate(qcd[1:]))

    def main_header(replacement):
        out = codestream[:2]
        for marker, start, stop in found:
            out += replacement if marker == 0x5C else codestream[start:stop]
        return out

    def with_tile_segment(header, extra):
        out, pos = header, end
        while codestream[pos + 1] == 0x90:
            psot = struct.unpack(">I", codestream[pos + 6 : pos + 10])[0]
            first = codestream[pos + 10] == 0
            add = extra if first else b""
            sot = codestream[pos : pos + 6] + struct.pack(">I", psot + len(add))
            out += sot + codestream[pos + 10 : pos + 12] + add + codestream[pos + 12 : pos + psot]
            pos += psot
        return out + codestream[pos:]

    irreversible = qcd[0] & 0x1F == 2
    if choice == "derived" and irreversible:
        derived = bytes([(qcd[0] & 0xE0) | 1]) + qcd[1:3]
        return choice, main_header(segment(0x5C, derived)) + codestream[end:]
    if choice == "qcc-first":
        qccs = b"".join(segment(0x5D, bytes([c]) + qcd) for c in range(samples))
        return choice, main_header(qccs + segment(0x5C, wrong)) + codestream[end:]
    if choice == "tile-qcd-over-main-qcc":
        qccs = b"".join(segment(0x5D, bytes([c]) + wrong) for c in range(samples))
        header = main_header(segment(0x5C, wrong) + qccs)
        return choice, with_tile_segment(header, segment(0x5C, qcd))
    return "tile-qcd", with_tile_segment(main_header(segment(0x5C, wrong)), segment(0x5C, qcd))


def build(rng, seed):
    samples = rng.choice([1, 1, 1, 3])
    bits = 8 if samples == 3 else rng.choice([8, 16, rng.randint(9, 15)])
    signed = samples == 1 and rng.random() < 0.3
    rows, cols = side(rng), side(rng)
    data = picture(rng, seed, rows, cols, samples, (1 << bits) - 1)
    if 8 < bits < 16:  # around the middle, which the encoder subtracts
        data = data - (1 << (bits - 1)) + (1 << 15)
    if samples == 3:
        image = Image.fromarray(data.astype(np.uint8), "RGB")
    else:
        image = Image.fromarray(data[:, :, 0].astype(np.uint8 if bits == 8 else np.uint16))
    lossy = rng.random() < 0.45
    options = {
        "irreversible": lossy,
        "num_resolutions": rng.randint(1, 7),
        "progression": rng.choice(["LRCP", "RLCP", "RPCL", "PCRL", "CPRL"]),
        "signed": signed,
        "no_jp2": bits not in (8, 16) or rng.random() < 0.85,
    }
    if samples == 3:
        options["mct"] = rng.randrange(2)
    if rng.random() < 0.65:
        tile = (rng.randint(3, 70), rng.randint(3, 70))
        options["tile_size"] = tile
        if rng.random() < 0.6:
            origin = (rng.randint(0, 40), rng.randint(0, 40))
            low = [max(0, origin[i] - tile[i] + 1) for i in range(2)]
            options["offset"] = origin
            options["tile_offset"] = tuple(rng.randint(low[i], origin[i]) for i in range(2))
    if rng.random() < 0.5:
        options["codeblock_size"] = rng.choice(
            [(4, 4), (8, 8), (4, 64), (64, 4), (16, 32), (64, 64), (4, 1024), (1024, 4)]
        )
    if rng.random() < 0.5:
        size = rng.choice([16, 32, 64, 128])
        options["precinct_size"] = (size, rng.choice([size, size * 2]))
        block = options.get("codeblock_size", (64, 64))
        options["codeblock_size"] = tuple(min(b, size // 2) for b in block)
    if rng.random() < 0.4:
        options["quality_mode"] = "rates"
        layers = sorted(rng.sample([2, 3, 5, 10, 20, 40], rng.randint(1, 4)), reverse=True)
        options["quality_layers"] = layers if lossy or rng.random() < 0.5 else layers + [1]
    buffer = io.BytesIO()
    image.save(buffer, "JPEG2000", **options)
    stream = buffer.getvalue()
    if 8 < bits < 16:
        stream = set_precision(stream, bits, signed)
    label, reference = "original", stream
    if options["no_jp2"] and rng.random() < 0.3:
        label, stream = rewrite(stream, rng)
        # Only "derived" changes the meaning of the stream. The others restate
        # the same step sizes under T.800's precedence rules (component over
        # default, tile over main, whatever the order), so the untouched stream
        # is the reference: OpenJPEG itself applies the last marker it reads.
        if label == "derived":
            reference = stream
    return stream, reference, rows, cols, samples, bits, signed, lossy, label, options


def repeatable(state, seed, stream):
    """Whether the encoder gives the same bytes for the same input."""
    for _ in range(20):
        rng = random.Random()
        rng.setstate(state)
        if build(rng, seed)[0] != stream:
            return False
    return True


def main():
    faulthandler.enable()  # says where, instead of dying in silence
    seed = int(sys.argv[1]) if len(sys.argv) > 1 else 1
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 1000
    rng = random.Random(seed)
    stats, bad, cases = collections.Counter(), [], []
    with tempfile.TemporaryDirectory(prefix="trasluz-j2k-") as work:
        index = 0
        while len(cases) < count:
            index += 1
            state = rng.getstate()
            try:
                stream, reference, rows, cols, samples, bits, signed, lossy, label, options = build(
                    rng, seed * 1_000_003 + index
                )
            except (OSError, ValueError):  # too many resolutions for the tile
                continue
            reference = openjpeg_decode(reference, signed, bits)
            path = os.path.join(work, "%d.dcm" % index)
            with open(path, "wb") as out:
                syntax = LOSSY if lossy else LOSSLESS
                out.write(dicom(stream, rows, cols, samples, bits, signed, syntax))
            text = "%s %dx%dx%d bits=%d signed=%s %s" % (
                label, cols, rows, samples, bits, signed, options)
            again = (state, seed * 1_000_003 + index, stream)
            cases.append((path, reference, lossy, bits, label, text, again))
        results = trasluz_decode([case[0] for case in cases])
    for (_, reference, lossy, bits, label, text, again), (status, got) in zip(cases, results):
        kind = "lossy" if lossy else "lossless"
        stats["cases: " + label] += 1
        if status == "PANIC":
            stats["PANIC"] += 1
            bad.append("PANIC %s" % text)
        elif reference is None:
            stats["OpenJPEG refuses, Trasluz " + ("decodes" if got is not None else "refuses")] += 1
        elif got is None and label == "derived":
            # The rewrite may leave fewer bit-planes than were encoded.
            stats["derived: refused as inconsistent"] += 1
        elif got is None and not repeatable(*again):
            stats["Trasluz refuses, encoder not repeatable"] += 1
        elif got is None:
            stats["Trasluz refuses valid stream"] += 1
            bad.append("%s | %s" % (status, text))
        elif got.size != reference.size:
            stats["SIZE"] += 1
            bad.append("size %d != %d | %s" % (got.size, reference.size, text))
        else:
            worst = int(np.abs(got - reference).max())
            if worst == 0:
                stats[kind + " exact"] += 1
            elif lossy and worst <= allowance(bits):
                group = "8" if bits == 8 else "16" if bits == 16 else "9-15"
                stats["lossy, %s bits: differs by %d" % (group, worst)] += 1
            else:
                stats[kind + " WRONG"] += 1
                bad.append("max diff %d (%s) | %s" % (worst, kind, text))
    print("seed %d: %s" % (seed, dict(sorted(stats.items()))))
    bad.sort(key=lambda line: line.startswith("max diff"))
    for line in bad[:12]:
        print("  " + line)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
