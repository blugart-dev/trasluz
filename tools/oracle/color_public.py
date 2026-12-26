"""Compare Trasluz with other decoders on the compressed colour files of pydicom.

Usage: python tools/oracle/color_public.py [folder ...]

Without folders, those that pydicom brings or has downloaded. Needs `cargo build
--release --example decode_raw`, pydicom, numpy, Pillow and imagecodecs.
"""
import os
import sys
import tempfile
import warnings

import numpy as np
import pydicom
from pydicom.encaps import generate_frames

from color_streams import SYNTAX, adobe, charls, color_dicom, libjpeg, split, without_app
from common import trasluz_decode

import imagecodecs

warnings.simplefilter("ignore")
RLE = "1.2.840.10008.1.2.5"
KIND = {uid: name for name, uid in SYNTAX.items()}


def rgb_of_ybr(pixels):
    y, cb, cr = np.moveaxis(pixels.astype(np.float64), 2, 0) - np.array([0, 128, 128])[:, None, None]
    planes = [y + 1.402 * cr, y - 0.344136 * cb - 0.714136 * cr, y + 1.772 * cb]
    return np.clip(np.floor(np.stack(planes, axis=2) + 0.5), 0, 255)


def reference(data, syntax):
    """RGB of every frame."""
    ybr = data.PhotometricInterpretation.startswith("YBR")
    frames = []
    if syntax == RLE:
        pixels = pydicom.pixels.pixel_array(data, raw=True)
        frames = list(pixels.reshape(-1, data.Rows, data.Columns, 3))
    for stream in generate_frames(data.PixelData, number_of_frames=int(data.get("NumberOfFrames") or 1)
                                  ) if syntax != RLE else ():
        stream = stream[: stream.rindex(b"\xff\xd9") + 2]
        if KIND[syntax] in ("50", "51"):
            said = any(marker == 0xE0 and part[:5] == b"JFIF\0" or marker == 0xEE and len(part) >= 12
                       for marker, part, _ in split(stream))
            if not said:  # then the header decides
                stream = without_app(stream, [adobe(int(ybr))])
            frames.append(libjpeg(stream))
        else:
            frames.append(charls(stream) if KIND[syntax] in ("80", "81")
                          else imagecodecs.jpeg8_decode(stream))
    if ybr and KIND.get(syntax) not in ("50", "51"):
        frames = [rgb_of_ybr(pixels) for pixels in frames]
    return np.stack(frames)


folders = sys.argv[1:] or [os.path.dirname(pydicom.__file__), os.path.expanduser("~/.pydicom/data")]
found = {}
for folder in folders:
    for place, _, names in os.walk(folder):
        for name in sorted(names):
            path = os.path.join(place, name)
            try:
                data = pydicom.dcmread(path)
                syntax = str(data.file_meta.TransferSyntaxUID)
            except Exception:  # not DICOM, or not enough of it
                continue
            if (syntax in KIND or syntax == RLE) and data.get("SamplesPerPixel") == 3:
                found[path] = (data, syntax)
wrong = 0


def compare(paths, results):
    global wrong
    refused = []
    for path, (status, samples) in zip(paths, results):
        data, syntax = found[path]
        text = status
        if status == "OK":
            pixels = reference(data, syntax).reshape(-1).astype(np.int64)
            most = np.abs(samples - pixels).max() if samples.size == pixels.size else "size"
            text = "OK" if most == 0 else "DIFFERS %s" % most
            wrong += text != "OK"
        elif "parse error" in status:
            refused.append(path)
        print("%-34s %-4s %-12s %s" % (os.path.basename(path), KIND.get(syntax, "RLE"),
                                       data.PhotometricInterpretation, text[:110]))
    return refused


with tempfile.TemporaryDirectory() as folder:
    copies = []
    for index, path in enumerate(found):
        copies.append(os.path.join(folder, "%d.dcm" % index))
        with open(path, "rb") as source, open(copies[-1], "wb") as out:
            out.write(source.read())
    refused = compare(found, trasluz_decode(copies))
    print("-- the same pixels under a complete header")
    copies = []
    for index, path in enumerate(refused):
        data, syntax = found[path]
        frames = list(generate_frames(data.PixelData, number_of_frames=int(data.get("NumberOfFrames") or 1)))
        copies.append(os.path.join(folder, "complete%d.dcm" % index))
        with open(copies[-1], "wb") as out:
            out.write(color_dicom(frames, data.Rows, data.Columns, syntax,
                                  data.PhotometricInterpretation))
    compare(refused, trasluz_decode(copies))
print("%d files, %d different" % (len(found), wrong))
sys.exit(bool(wrong))
