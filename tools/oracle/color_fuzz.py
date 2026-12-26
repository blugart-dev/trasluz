"""Compare Trasluz with libjpeg-turbo and CharLS on random colour streams.

Usage: python tools/oracle/color_fuzz.py [seed] [cines] [mutations]

Needs `cargo build --release --example decode_raw`, numpy, Pillow and
imagecodecs. Every file is a cine of one to four frames of the same size, each
encoded in its own way, stored with or without offsets and in one or several
fragments per frame. All pixels must be equal. Then the same streams are
damaged: Trasluz may refuse them or not, but not panic.
"""
import collections
import os
import random
import sys
import tempfile

import imagecodecs
import numpy as np

from color_streams import (SYNTAX, adobe, as_sof1, charls, color_dicom, jpegls, libjpeg, lossless,
                           picture, pillow, separate_scans, without_app)
from common import trasluz_decode

seed = int(sys.argv[1]) if len(sys.argv) > 1 else 1
cines = int(sys.argv[2]) if len(sys.argv) > 2 else 500
mutations = int(sys.argv[3]) if len(sys.argv) > 3 else 2000
rng = random.Random(seed)
noise = np.random.default_rng(seed)


def dct(image, rows, cols):
    """(label, stream, pixels, photometric that a file may give)."""
    quality = rng.choice((10, 50, 75, 90, 98, 100))
    way = rng.choice(("codec", "pillow", "rgb", "scans", "plain"))
    either = rng.choice(("RGB", "YBR_FULL", "YBR_FULL_422"))
    if way == "codec":
        sub = rng.choice(("444", "422", "420", "411", "440"))
        stream = imagecodecs.jpeg8_encode(image, quality, subsampling=sub)
        return "codec " + sub, stream, libjpeg(stream), either
    if way == "pillow":
        options = {"subsampling": rng.randrange(3), "quality": quality,
                   "optimize": rng.random() < 0.5}
        if rng.random() < 0.6:
            options[rng.choice(("restart_marker_blocks", "restart_marker_rows"))] = rng.randint(1, 9)
        stream = pillow(image, **options)
        return "pillow %s" % options, stream, libjpeg(stream), either
    if way == "rgb":
        stream = pillow(image, keep_rgb=True, quality=quality)
        if rng.random() < 0.5:
            stream = without_app(stream)
        return "rgb", stream, libjpeg(stream), either
    if way == "plain":
        stream = pillow(image, subsampling=0, quality=quality)
        if rng.random() < 0.5:
            return "plain ycc", without_app(stream), libjpeg(stream), "YBR_FULL"
        stream = without_app(stream, [adobe(0)] if rng.random() < 0.5 else [])
        return "plain rgb", stream, libjpeg(without_app(stream, [adobe(0)])), "RGB"
    while True:
        sampling = [(rng.choice((1, 2, 4)), rng.choice((1, 2, 4))) for _ in range(3)]
        most = [max(part[axis] for part in sampling) for axis in (0, 1)]
        if sampling[0] != sampling[1] or sampling[1] != sampling[2]:
            break
    planes = [picture(noise, -(-rows * v // most[1]), -(-cols * h // most[0]))[:, :, 1].copy()
              for h, v in sampling]
    stream = separate_scans(planes, lambda plane: pillow(plane, quality=quality), sampling)
    return "scans %s" % sampling, stream, libjpeg(stream), either


def frame(family, image, rows, cols):
    if family == "dct":
        label, stream, pixels, photometric = dct(image, rows, cols)
        return label, stream, pixels, photometric
    if family == "lossless":
        predictor = rng.randint(1, 7)
        if rng.random() < 0.3:
            stream = separate_scans([image[:, :, part].copy() for part in range(3)],
                                    lambda plane: lossless(plane, predictor))
            return "lossless scans %d" % predictor, stream, image, "RGB"
        stream = lossless(image, predictor)
        assert np.array_equal(imagecodecs.jpeg8_decode(stream), image)
        return "lossless %d" % predictor, stream, image, "RGB"
    interleave, near = rng.randrange(3), rng.choice((0, 1, 2, 3, 7, 20)) if family == "81" else 0
    stream = jpegls(image, interleave, near)
    return "jpegls ilv %d near %d" % (interleave, near), stream, charls(stream), "RGB"


def check(folder, files):
    """Runs Trasluz on [(bytes, label, pixels or None)] and prints what is wrong."""
    paths = []
    for index, (data, _, _) in enumerate(files):
        paths.append(os.path.join(folder, "%05d.dcm" % index))
        with open(paths[-1], "wb") as out:
            out.write(data)
    wrong, results = 0, collections.Counter()
    for (_, label, pixels), (status, samples) in zip(files, trasluz_decode(paths)):
        results["OK" if status == "OK" else "panic" if "PANIC" in status else "refused"] += 1
        if pixels is None:
            bad = status == "PANIC"
            detail = "panic"
        elif status != "OK":
            bad, detail = True, status
        else:
            difference = np.abs(samples - pixels.reshape(-1).astype(np.int64))
            bad, detail = difference.any(), "differs by up to %d" % difference.max()
        if bad:
            wrong += 1
            if wrong <= 20:
                print("WRONG", label, detail)
    return wrong, dict(results)


files, streams = [], []
while len(files) < cines:
    family = rng.choice(("dct", "dct", "dct", "lossless", "80", "81"))
    rows, cols = rng.randint(1, 40), rng.randint(1, 40)
    if family != "dct":  # libjpeg and CharLS refuse the thinnest
        rows, cols = max(rows, 2), max(cols, 2)
    made = [frame(family, picture(noise, rows, cols, rng.randrange(3)), rows, cols)
            for _ in range(rng.randint(1, 4))]
    photometric = made[0][3]
    if family == "dct":  # one header for all: keep those that it does not contradict
        made = [part for part in made if "plain" not in part[0] or part[3] == photometric]
    syntax = {"dct": rng.choice(("50", "51")), "lossless": rng.choice(("57", "70"))}.get(family, family)
    parts = [as_sof1(part[1]) if family == "dct" and rng.random() < 0.3 else part[1]
             for part in made]
    pieces, offsets = rng.choice((1, 1, 2, 5)), rng.random() < 0.5
    label = "%s %dx%d %s pieces %d offsets %s: %s" % (
        syntax, rows, cols, photometric, pieces, offsets, [part[0] for part in made])
    assert all(part[2].shape == (rows, cols, 3) for part in made), label
    data = color_dicom(parts, rows, cols, SYNTAX[syntax], photometric, pieces, offsets)
    files.append((data, label, np.stack([part[2] for part in made])))
    streams.append((parts[0], rows, cols, syntax, photometric))

with tempfile.TemporaryDirectory() as folder:
    wrong, results = check(folder, files)
    print("%d cines, %d wrong, %s" % (len(files), wrong, results))
    damaged = []
    for _ in range(mutations):
        stream, rows, cols, syntax, photometric = rng.choice(streams)
        stream = bytearray(stream)
        for _ in range(rng.choice((1, 1, 2, 8))):
            at = rng.randrange(2, min(len(stream), rng.choice((60, 700, 10**9))))
            stream[at] = rng.choice((0, 255, rng.randrange(256), stream[at] ^ 1 << rng.randrange(8)))
        if rng.random() < 0.2:
            del stream[rng.randrange(2, len(stream)):]
        damaged.append((color_dicom([bytes(stream)], rows, cols, SYNTAX[syntax], photometric),
                        syntax, None))
    panics, results = check(folder, damaged)
    print("%d damaged, %d panics, %s" % (len(damaged), panics, results))
sys.exit(bool(wrong or panics))
