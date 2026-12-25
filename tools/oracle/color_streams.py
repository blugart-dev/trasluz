"""Colour JPEG and JPEG-LS streams, their reference pixels and DICOM files with them.

Needs numpy, Pillow (libjpeg-turbo) and imagecodecs (libjpeg-turbo, CharLS).
"""
import io
import struct

import imagecodecs
import numpy as np
from PIL import Image

from common import element, us
from jls_encode import encode_lines

SYNTAX = {name: "1.2.840.10008.1.2.4." + name for name in ("50", "51", "57", "70", "80", "81")}


def picture(rng, rows, cols, kind=0):
    """Colours with edges, flat areas and some noise."""
    y, x = np.mgrid[0:rows, 0:cols]
    planes = [(x * 5 + y * 3) % 256, (y * 9 + 40) % 256, (x * x // 7 + y) % 256]
    out = np.stack(planes, axis=2).astype(np.int64)
    if kind == 1:  # as an ultrasound: grey on black with a few colours
        grey = rng.integers(0, 120, (rows, cols)) * (x + y > (rows + cols) // 4)
        out = np.repeat(grey[:, :, None], 3, axis=2)
        out[rows // 3 : rows // 2, cols // 3 : cols // 2] = (200, 30, 20)
    elif kind == 2:
        out = rng.integers(0, 256, (rows, cols, 3))
    else:
        out += rng.integers(0, 12, (rows, cols, 3))
    return np.clip(out, 0, 255).astype(np.uint8)


def split(stream):
    """[(marker, payload, entropy data that follows)] of a JPEG."""
    pos, out = 2, []
    while stream[pos + 1] != 0xD9:
        length = struct.unpack(">H", stream[pos + 2 : pos + 4])[0]
        payload, end = stream[pos + 4 : pos + 2 + length], pos + 2 + length
        pos = end
        if stream[end - length - 1] == 0xDA:
            while stream[pos] != 0xFF or stream[pos + 1] < 1 or 0xD0 <= stream[pos + 1] <= 0xD7:
                pos += 1
        out.append((stream[end - length - 1], payload, stream[end:pos]))
    return out


def join(parts):
    out = b"\xff\xd8"
    for marker, payload, data in parts:
        out += struct.pack(">BBH", 0xFF, marker, len(payload) + 2) + payload + data
    return out + b"\xff\xd9"


def without_app(stream, extra=()):
    """The same without what says which colours it has, and `extra` instead."""
    return join(list(extra) + [part for part in split(stream) if not 0xE0 <= part[0] <= 0xEF])


def adobe(transform):
    return (0xEE, b"Adobe\0\x64\0\0\0\0" + bytes([transform]), b"")


def separate_scans(planes, encode, sampling=((1, 1),) * 3, ids=(1, 2, 3)):
    """One scan per component, taken from three grey streams.

    `planes` have the size that their sampling gives them. Every scan defines
    its tables again, some over those of the scan before.
    """
    streams = [split(encode(plane)) for plane in planes]
    frame, scans, rows, cols = b"", [], 0, 0
    for index, parts in enumerate(streams):
        for marker, payload, data in parts:
            if marker == 0xDB:
                scans.append((marker, bytes([payload[0] & 0xF0 | index]) + payload[1:], b""))
            elif 0xC0 <= marker <= 0xC3:
                sof, precision = marker, payload[:1]
                rows = max(rows, struct.unpack(">H", payload[1:3])[0])
                cols = max(cols, struct.unpack(">H", payload[3:5])[0])
                h, v = sampling[index]
                frame += bytes([ids[index], h << 4 | v, 0 if sof == 0xC3 else index])
            elif marker == 0xDA:
                scans.append((marker, bytes([1, ids[index]]) + payload[2:], data))
            elif marker in (0xC4, 0xDD):
                scans.append((marker, payload, b""))
    header = (sof, precision + struct.pack(">HHB", rows, cols, 3) + frame, b"")
    return join([header] + scans)


def pillow(image, **options):
    buffer = io.BytesIO()
    Image.fromarray(image).save(buffer, "JPEG", **options)
    return buffer.getvalue()


def libjpeg(stream, converted=True):
    """Pixels of libjpeg-turbo, or its three channels without conversion."""
    with Image.open(io.BytesIO(stream)) as image:
        if not converted:
            image.draft("YCbCr", image.size)
        image.load()
        return np.asarray(image if not converted else image.convert("RGB")).copy()


def as_sof1(stream):
    return join([(0xC1 if part[0] == 0xC0 else part[0],) + part[1:] for part in split(stream)])


def lossless(image, predictor=1):
    """SOF3 of colour (one scan) or grey."""
    return imagecodecs.jpeg8_encode(image, lossless=True, predictor=predictor)


def jpegls(image, interleave, near=0):
    if interleave == 1:
        stream, decoded = encode_lines(image, near)
        reference = imagecodecs.jpegls_decode(stream)
        assert np.array_equal(reference, np.array(decoded)), "the encoder is wrong"
        return stream
    if interleave == 2:
        return imagecodecs.jpegls_encode(image, level=near, planar=False)
    return imagecodecs.jpegls_encode(np.moveaxis(image, 2, 0).copy(), level=near, planar=True)


def charls(stream):
    return imagecodecs.jpegls_decode(stream)


def fragments_of(frames, pieces=1):
    """Items of each frame, cut in `pieces`, and the offset of each frame."""
    items, offsets, at = b"", [], 0
    for frame in frames:
        frame += b"\0" * (len(frame) % 2)
        size = max(2, (len(frame) // pieces + 1) // 2 * 2)
        offsets.append(at)
        for start in range(0, len(frame), size):
            piece = frame[start : start + size]
            items += struct.pack("<HHI", 0xFFFE, 0xE000, len(piece)) + piece
            at += 8 + len(piece)
    return items, offsets


def color_dicom(frames, rows, cols, syntax, photometric="RGB", pieces=1, offsets=True):
    """A synthetic ultrasound image, or a cine if there are several frames."""
    meta = element(2, 0x10, "UI", syntax)
    out = b"\0" * 128 + b"DICM" + element(2, 0, "UL", struct.pack("<I", len(meta))) + meta
    out += element(0x08, 0x16, "UI", "1.2.840.10008.5.1.4.1.1.3.1")
    out += element(0x08, 0x18, "UI", "1.2.3.4")
    out += element(0x08, 0x60, "CS", "US")
    out += element(0x20, 0x0D, "UI", "1.2.3.1") + element(0x20, 0x0E, "UI", "1.2.3.2")
    out += us(0x28, 0x02, 3) + element(0x28, 0x04, "CS", photometric) + us(0x28, 0x06, 0)
    out += element(0x28, 0x08, "IS", str(len(frames)))
    out += us(0x28, 0x10, rows) + us(0x28, 0x11, cols)
    out += us(0x28, 0x100, 8) + us(0x28, 0x101, 8) + us(0x28, 0x102, 7) + us(0x28, 0x103, 0)
    items, starts = fragments_of(frames, pieces)
    table = struct.pack("<%dI" % len(starts), *starts) if offsets else b""
    out += struct.pack("<HH2sHI", 0x7FE0, 0x10, b"OB", 0, 0xFFFFFFFF)
    out += struct.pack("<HHI", 0xFFFE, 0xE000, len(table)) + table + items
    return out + struct.pack("<HHI", 0xFFFE, 0xE0DD, 0)
