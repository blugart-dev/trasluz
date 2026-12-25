"""Regenerate tests/fixtures/j2k/30_*: small streams that once decoded wrongly.

Usage: python tools/oracle/make_vectors.py

Each `.j2k` has a `.raw` with OpenJPEG's samples (little-endian i32) and one
line in `30_index.txt`: name, rows, cols, samples, bits, signed, lossy.
"""
import io
import os
import random

import numpy as np
from PIL import Image

import j2k_styles
from common import REPO, openjpeg_decode
from j2k_fuzz import rewrite

OUT = os.path.join(REPO, "tests", "fixtures", "j2k")
index = []


def picture(rows, cols, samples, bits):
    noise = np.random.default_rng(rows * 1000 + cols)
    y, x = np.mgrid[0:rows, 0:cols]
    ramp = ((x * 7 + y * 13) * (((1 << bits) - 1) // 255))[:, :, None]
    data = (ramp + noise.integers(0, 1 << (bits - 3), (rows, cols, samples))) % (1 << bits)
    if samples == 3:
        return Image.fromarray(data.astype(np.uint8), "RGB")
    return Image.fromarray(data[:, :, 0].astype(np.uint8 if bits == 8 else np.uint16))


def store(name, stream, reference, rows, cols, samples, bits, signed, lossy):
    samples_out = openjpeg_decode(reference, signed, bits)
    assert samples_out is not None and samples_out.size == rows * cols * samples, name
    with open(os.path.join(OUT, name + ".j2k"), "wb") as out:
        out.write(stream)
    samples_out.astype("<i4").tofile(os.path.join(OUT, name + ".raw"))
    index.append("%s %d %d %d %d %d %d" % (name, rows, cols, samples, bits, signed, lossy))


def encode(name, rows, cols, samples=1, bits=8, lossy=False, marker=None, **options):
    options = {"no_jp2": True, "irreversible": lossy, "num_resolutions": 3, **options}
    buffer = io.BytesIO()
    picture(rows, cols, samples, bits).save(buffer, "JPEG2000", **options)
    stream = reference = buffer.getvalue()
    if marker:
        rng = random.Random(0)
        while True:
            label, stream = rewrite(reference, rng)
            if label == marker:
                break
        if marker == "derived":
            reference = stream
    store("30_" + name, stream, reference, rows, cols, samples, bits,
          options.get("signed", False), lossy)


tiles = {"tile_size": (13, 9), "offset": (5, 3), "tile_offset": (2, 1)}
encode("tiles_offset_53", 23, 31, bits=16, **tiles)
encode("tiles_offset_97", 23, 31, lossy=True, **tiles)
encode("tiles_offset_rgb_97", 23, 31, samples=3, lossy=True, mct=1, **tiles)
encode("tiles_offset_signed", 23, 31, bits=16, signed=True, **tiles)
# OpenJPEG only accepts several resolutions on a thin image with explicit tiles.
encode("one_row_97", 1, 40, lossy=True, tile_size=(64, 64))
encode("one_column_97", 40, 1, lossy=True, tile_size=(64, 64))
encode("one_odd_sample_97", 2, 2, lossy=True, num_resolutions=2,
       tile_size=(8, 8), offset=(3, 5), tile_offset=(0, 0))
for order in ("RPCL", "PCRL", "CPRL"):
    encode("offset_precincts_" + order.lower(), 60, 60, progression=order, num_resolutions=4,
           tile_size=(41, 37), offset=(29, 23), tile_offset=(3, 2),
           precinct_size=(16, 16), codeblock_size=(8, 8))
encode("jp2_offset", 20, 20, no_jp2=False, offset=(7, 5), tile_offset=(0, 0), tile_size=(64, 64))
encode("layers_truncated_53", 32, 32, bits=16, quality_mode="rates", quality_layers=[8, 3])
encode("layers_truncated_97", 32, 32, lossy=True, quality_mode="rates", quality_layers=[8, 3])
encode("derived_97", 32, 32, lossy=True, marker="derived")
encode("qcc_first", 16, 16, samples=3, mct=0, marker="qcc-first")
encode("tile_qcd", 16, 16, lossy=True, marker="tile-qcd")
encode("tile_qcd_over_main_qcc", 16, 16, samples=3, marker="tile-qcd-over-main-qcc")
styles = random.Random(6)
for style in (1, 3, 9, 13, 33, 47, 63):
    while True:
        stream, rows, cols, bits, image, _ = j2k_styles.build(styles, style)
        if image is not None and bits == 16 and rows * cols >= 100:
            break
    store("30_style_%02d" % style, stream, stream, rows, cols, 1, bits, False, False)
with open(os.path.join(OUT, "30_index.txt"), "w", newline="\n") as out:
    out.write("\n".join(index) + "\n")
print("%d vectors" % len(index))
