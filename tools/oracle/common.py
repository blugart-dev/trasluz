"""Shared helpers: minimal DICOM writer, OpenJPEG (through Pillow) and Trasluz runners."""
import io
import os
import struct
import subprocess

import numpy as np
from PIL import Image

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TARGET = os.environ.get("CARGO_TARGET_DIR") or os.path.join(REPO, "target")
EXE = ".exe" if os.name == "nt" else ""
DECODER = os.path.join(TARGET, "release", "examples", "decode_raw" + EXE)

LOSSLESS = "1.2.840.10008.1.2.4.90"
LOSSY = "1.2.840.10008.1.2.4.91"


def element(group, elem, vr, value):
    if isinstance(value, str):
        value = value.encode("ascii")
    if len(value) % 2:
        value += b"\0" if vr == "UI" else b" "
    head = struct.pack("<HH2s", group, elem, vr.encode())
    if vr in ("OB", "OW", "SQ", "UN"):
        return head + struct.pack("<HI", 0, len(value)) + value
    return head + struct.pack("<H", len(value)) + value


def us(group, elem, value):
    return element(group, elem, "US", struct.pack("<H", value))


def dicom(codestream, rows, cols, samples=1, bits=8, signed=False, syntax=LOSSLESS):
    """One-frame encapsulated CT-like file. Entirely synthetic."""
    allocated = 8 if bits <= 8 else 16
    meta = element(2, 0x10, "UI", syntax)
    out = b"\0" * 128 + b"DICM" + element(2, 0, "UL", struct.pack("<I", len(meta))) + meta
    out += element(0x08, 0x16, "UI", "1.2.840.10008.5.1.4.1.1.2")
    out += element(0x08, 0x18, "UI", "1.2.3.4")
    out += element(0x08, 0x60, "CS", "CT")
    out += element(0x20, 0x0D, "UI", "1.2.3.1")
    out += element(0x20, 0x0E, "UI", "1.2.3.2")
    out += element(0x20, 0x32, "DS", "0\\0\\0")
    out += element(0x20, 0x37, "DS", "1\\0\\0\\0\\1\\0")
    out += us(0x28, 0x02, samples)
    out += element(0x28, 0x04, "CS", "MONOCHROME2" if samples == 1 else "RGB")
    if samples == 3:
        out += us(0x28, 0x06, 0)
    out += us(0x28, 0x10, rows) + us(0x28, 0x11, cols)
    out += element(0x28, 0x30, "DS", "1\\1")
    out += us(0x28, 0x100, allocated) + us(0x28, 0x101, bits) + us(0x28, 0x102, bits - 1)
    out += us(0x28, 0x103, int(signed))
    if len(codestream) % 2:
        codestream += b"\0"
    out += struct.pack("<HH2sHI", 0x7FE0, 0x10, b"OB", 0, 0xFFFFFFFF)
    out += struct.pack("<HHI", 0xFFFE, 0xE000, 0)
    out += struct.pack("<HHI", 0xFFFE, 0xE000, len(codestream)) + codestream
    out += struct.pack("<HHI", 0xFFFE, 0xE0DD, 0)
    return out


def openjpeg_decode(codestream, signed=False, bits=8):
    """Decoded samples as int64 (rows*cols*samples), or None when OpenJPEG refuses."""
    try:
        with Image.open(io.BytesIO(codestream)) as image:
            image.load()
            array = np.asarray(image).astype(np.int64)
    except Exception:  # Pillow raises several unrelated types for bad streams
        return None
    if 8 < bits < 16:  # Pillow scales 9 to 15 bit samples up to 16 bits
        array >>= 16 - bits
    if signed:  # Pillow shifts signed samples into the unsigned range
        array = array - (1 << (bits - 1))
    return array.reshape(-1)


def trasluz_decode(paths):
    """Results in input order: ('OK', samples) or (reason, None)."""
    run = subprocess.run(
        [DECODER], input="\n".join(paths) + "\n", capture_output=True, text=True, timeout=300
    )
    lines = run.stdout.splitlines()
    if len(lines) != len(paths):
        raise SystemExit("decoder stopped early: %s" % run.stderr[-500:])
    out = []
    for path, line in zip(paths, lines):
        if line == "OK":
            out.append(("OK", np.fromfile(path + ".out", dtype="<i4").astype(np.int64)))
        else:
            out.append((line, None))
    return out


def segments(codestream):
    """[(marker, start, end)] of the main header up to the first SOT."""
    pos, found = 2, []
    while codestream[pos + 1] != 0x90:
        length = struct.unpack(">H", codestream[pos + 2 : pos + 4])[0]
        found.append((codestream[pos + 1], pos, pos + 2 + length))
        pos += 2 + length
    return found, pos


def segment(marker, payload):
    return struct.pack(">BBH", 0xFF, marker, len(payload) + 2) + payload
