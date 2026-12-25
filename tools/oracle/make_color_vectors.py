"""Regenerate tests/fixtures/color: small colour JPEG and JPEG-LS streams.

Usage: python tools/oracle/make_color_vectors.py

Each stream has a `.raw` with the RGB bytes of an independent decoder and one
line in `index.txt`: name, transfer syntax, rows, cols, photometric. The
JPEG 2000 one has 12 bits, so it goes apart.
"""
import os

import imagecodecs
import numpy as np

from color_streams import (SYNTAX, adobe, as_sof1, charls, jpegls, libjpeg, lossless, picture,
                           pillow, separate_scans, without_app)
from common import REPO

OUT = os.path.join(REPO, "tests", "fixtures", "color")
ROWS, COLS = 23, 37
rng = np.random.default_rng(5)
index = []


def store(name, syntax, stream, pixels, photometric="RGB"):
    rows, cols = pixels.shape[:2]
    with open(os.path.join(OUT, name + ".bin"), "wb") as out:
        out.write(stream)
    pixels.astype(np.uint8).tofile(os.path.join(OUT, name + ".raw"))
    index.append("%s %s %d %d %s" % (name, SYNTAX[syntax], rows, cols, photometric))


os.makedirs(OUT, exist_ok=True)
image = picture(rng, ROWS, COLS)
for name in ("444", "422", "420", "440", "411"):
    stream = imagecodecs.jpeg8_encode(image, 90, subsampling=name)
    # The header is wrong in many files, and the stream says what it is.
    for photometric in ("YBR_FULL_422", "RGB")[: 2 if name == "420" else 1]:
        store("dct_%s_%s" % (name, photometric.lower()), "50", stream, libjpeg(stream), photometric)
stream = pillow(image, subsampling=2, quality=85, restart_marker_blocks=2)
store("dct_restarts", "50", stream, libjpeg(stream), "YBR_FULL_422")
store("dct_extended", "51", as_sof1(stream), libjpeg(stream), "YBR_FULL_422")
stream = pillow(picture(rng, 5, 4), subsampling=2, quality=95)
store("dct_narrow", "50", stream, libjpeg(stream), "YBR_FULL_422")
stream = pillow(image, subsampling=0, quality=90)
store("dct_adobe_ycc", "50", without_app(stream, [adobe(1)]), libjpeg(stream), "RGB")
store("dct_plain_ycc", "50", without_app(stream), libjpeg(stream), "YBR_FULL")
raw = libjpeg(stream, converted=False)
store("dct_plain_rgb", "50", without_app(stream), raw, "RGB")
store("dct_adobe_rgb", "50", without_app(stream, [adobe(0)]), raw, "YBR_FULL")
stream = pillow(image, keep_rgb=True, quality=90)
store("dct_letters_rgb", "50", without_app(stream), libjpeg(stream), "YBR_FULL")
for name, sampling in (("scans", ((2, 2), (1, 1), (1, 1))), ("mixed", ((4, 2), (1, 1), (2, 2)))):
    most = [max(part[axis] for part in sampling) for axis in (0, 1)]
    planes = []
    for channel, (h, v) in enumerate(sampling):
        rows, cols = -(-ROWS * v // most[1]), -(-COLS * h // most[0])
        planes.append(picture(rng, rows, cols)[:, :, channel].copy())
    stream = separate_scans(planes, lambda plane: pillow(plane, quality=90), sampling)
    store("dct_" + name, "50", stream, libjpeg(stream), "YBR_FULL_422")

for predictor in (1, 6):
    stream = lossless(image, predictor)
    assert np.array_equal(imagecodecs.jpeg8_decode(stream), image)
    store("lossless_%d" % predictor, "70" if predictor == 1 else "57", stream, image)
stream = separate_scans([image[:, :, channel].copy() for channel in range(3)],
                        lambda plane: lossless(plane, 4))
assert np.array_equal(imagecodecs.jpegsof3_decode(lossless(image, 4)), image)
store("lossless_scans", "57", stream, image)

flat = picture(rng, ROWS, COLS, kind=1)
for interleave in (0, 1, 2):
    for near in (0, 3):
        for kind, pixels in (("", image), ("_flat", flat)):
            stream = jpegls(pixels, interleave, near)
            store("jls_ilv%d_near%d%s" % (interleave, near, kind), "81" if near else "80", stream,
                  charls(stream))
with open(os.path.join(OUT, "index.txt"), "w", newline="\n") as out:
    out.write("\n".join(index) + "\n")

deep = picture(rng, ROWS, COLS).astype(np.uint16) * 16 + rng.integers(0, 16, (ROWS, COLS, 3), np.uint16)
deep[:4] = np.minimum(deep[:4], 300)
stream = imagecodecs.jpeg2k_encode(deep, level=0, reversible=True, codecformat="j2k",
                                   bitspersample=12, colorspace="srgb", mct=True)
assert np.array_equal(imagecodecs.jpeg2k_decode(stream), deep)
with open(os.path.join(OUT, "j2k_rgb12.j2k"), "wb") as out:
    out.write(stream)
deep.astype("<u2").tofile(os.path.join(OUT, "j2k_rgb12.raw"))
print("%d vectors" % (len(index) + 1))
