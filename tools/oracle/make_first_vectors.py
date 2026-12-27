"""Regenerate tests/fixtures/j2k/01_* to 20_*: plain streams of OpenJPEG.

Usage: python tools/oracle/make_first_vectors.py

Every picture is a formula with some noise. 01 to 12 have a `.raw` with
OpenJPEG's samples (little-endian). 13 to 20 are a gradient without loss, so
the test works out its samples. The rest are made by make_vectors.py.
"""
import io
import os

import imagecodecs
import numpy as np
from PIL import Image

from common import REPO

OUT = os.path.join(REPO, "tests", "fixtures", "j2k")
rng = np.random.default_rng(7)


def picture(rows, cols, bits, signed=False, samples=1):
    y, x = np.mgrid[0:rows, 0:cols]
    data = (x * 7 + y * 13 + rng.integers(0, 8, (rows, cols))) % (1 << bits)
    if samples == 3:
        data = np.stack([data, (data + 40) % (1 << bits), (x * y) % (1 << bits)], -1)
    if signed:
        return (data - (1 << (bits - 1))).astype(np.int8 if bits <= 8 else np.int16)
    return data.astype(np.uint8 if bits <= 8 else np.uint16)


def store(name, data, **options):
    options = {"codecformat": "j2k", "reversible": True, **options}
    stream = imagecodecs.jpeg2k_encode(data, **options)
    back = imagecodecs.jpeg2k_decode(stream)
    assert not options["reversible"] or np.array_equal(back, data), name
    with open(os.path.join(OUT, name + "." + options["codecformat"]), "wb") as out:
        out.write(stream)
    back.astype(back.dtype.newbyteorder("<")).tofile(os.path.join(OUT, name + ".raw"))


def store_gradient(name, rows, cols, precinct, block, order=None, resolutions=4):
    y, x = np.mgrid[0:rows, 0:cols]
    options = {"progression": order} if order else {}
    buffer = io.BytesIO()
    Image.fromarray(((x + 2 * y) & 255).astype(np.uint8)).save(
        buffer, "JPEG2000", no_jp2=True, irreversible=False, num_resolutions=resolutions,
        precinct_size=(precinct, precinct), codeblock_size=(block, block), **options)
    with open(os.path.join(OUT, name + ".j2k"), "wb") as out:
        out.write(buffer.getvalue())


store("01_flat_8x8", picture(8, 8, 8), resolutions=1)
store("02_one_level_16x16", picture(16, 16, 8), resolutions=2)
store("03_levels_64x48", picture(48, 64, 8), resolutions=4)
store("04_u12_61x37", picture(37, 61, 12), resolutions=4)
store("05_s16_64", picture(64, 64, 16, signed=True), resolutions=5)
# 06, 07 and 09 were never written, but their noise was taken from `rng`.
for rows, cols, bits in ((128, 128, 12), (90, 100, 8)):
    picture(rows, cols, bits)
rgb = picture(40, 40, 8, samples=3)
picture(64, 64, 8)
store("08_rgb_40", rgb, resolutions=3, mct=True)
store("10_lossy97_64", picture(64, 64, 8), resolutions=4, reversible=False, level=35)
store("11_lossy_rgb_64", picture(64, 64, 8, samples=3), resolutions=4, reversible=False, level=35,
      mct=True)
store("12_jp2_32", picture(32, 32, 8), resolutions=3, codecformat="jp2")

store_gradient("13_precinct_512_p128", 512, 512, 128, 32)
for at, order in enumerate(("LRCP", "RLCP", "RPCL", "PCRL", "CPRL")):
    store_gradient("%d_precinct_128_p16_%s" % (14 + at, order.lower()), 128, 128, 16, 8, order)
store_gradient("19_precinct_128_p64_pcrl", 128, 128, 64, 16, "PCRL", resolutions=3)
store_gradient("20_precinct_61x37_p16", 37, 61, 16, 8, resolutions=3)
print("17 vectors")
