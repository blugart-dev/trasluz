"""Time and peak memory of `trasluz doctor` on a large synthetic study.

Usage: python tools/oracle/doctor_perf.py TRASLUZ_EXE WORK_FOLDER [SLICES]
Writes a CT-like series of 512x512 slices as a folder and as a ZIP (about
0.5 MB per slice before compression) and checks both, three times each.
Needs numpy. Peak memory is measured on Windows only.
"""
import ctypes
import pathlib
import struct
import subprocess
import sys
import time
import zipfile

import numpy as np


def element(group, number, vr, value):
    if isinstance(value, str):
        value = value.encode()
    if len(value) % 2:
        value += b"\0" if vr == b"UI" else b" "
    head = struct.pack("<HH", group, number) + vr
    if vr in (b"OW", b"OB"):
        return head + b"\0\0" + struct.pack("<I", len(value)) + value
    return head + struct.pack("<H", len(value)) + value


def dicom(slice_index, pixels):
    def us(value):
        return struct.pack("<H", value)
    meta = element(2, 0x10, b"UI", "1.2.840.10008.1.2.1")
    meta = element(2, 0, b"UL", struct.pack("<I", len(meta))) + meta
    return b"\0" * 128 + b"DICM" + meta + b"".join([
        element(8, 8, b"CS", "ORIGINAL\\PRIMARY\\AXIAL"),
        element(8, 0x16, b"UI", "1.2.840.10008.5.1.4.1.1.2"),
        element(8, 0x18, b"UI", f"1.2.3.900.1.{slice_index + 1}"),
        element(8, 0x60, b"CS", "CT"),
        element(0x20, 0xD, b"UI", "1.2.3.900"),
        element(0x20, 0xE, b"UI", "1.2.3.900.1"),
        element(0x20, 0x13, b"IS", str(slice_index + 1)),
        element(0x20, 0x32, b"DS", f"0\\0\\{slice_index * 0.5}"),
        element(0x20, 0x37, b"DS", "1\\0\\0\\0\\1\\0"),
        element(0x28, 2, b"US", us(1)),
        element(0x28, 4, b"CS", "MONOCHROME2"),
        element(0x28, 0x10, b"US", us(512)),
        element(0x28, 0x11, b"US", us(512)),
        element(0x28, 0x30, b"DS", "0.5\\0.5"),
        element(0x28, 0x100, b"US", us(16)),
        element(0x28, 0x101, b"US", us(16)),
        element(0x28, 0x102, b"US", us(15)),
        element(0x28, 0x103, b"US", us(0)),
        element(0x7FE0, 0x10, b"OW", pixels),
    ])


def make(work, slices):
    folder, archive = work / f"ct{slices}", work / f"ct{slices}.zip"
    if archive.exists():
        return folder, archive
    folder.mkdir(parents=True)
    rng = np.random.default_rng(1)
    y, x = np.mgrid[-256:256, -256:256]
    noise = rng.normal(0, 12, (600, 600))
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as out:
        for index in range(slices):
            shift = index % 80
            body = np.where(x * x + y * y < 200 ** 2, 1040, 24)
            image = body + noise[shift:shift + 512, shift // 2:shift // 2 + 512]
            data = dicom(index, image.clip(0, 4095).astype("<u2").tobytes())
            (folder / f"IM{index:05}").write_bytes(data)
            out.writestr(f"DICOM/IM{index:05}", data)
    return folder, archive


def peak_mb(process):
    if sys.platform != "win32":
        return float("nan")

    class Counters(ctypes.Structure):
        _fields_ = [("cb", ctypes.c_ulong), ("faults", ctypes.c_ulong)] + [
            (name, ctypes.c_size_t) for name in
            ("peak", "now", "a", "b", "c", "d", "commit", "peak_commit")]
    counters = Counters()
    counters.cb = ctypes.sizeof(counters)
    ctypes.windll.psapi.GetProcessMemoryInfo(
        ctypes.c_void_p(int(process._handle)), ctypes.byref(counters), counters.cb)
    return counters.peak / 1e6


def main():
    exe, work = sys.argv[1], pathlib.Path(sys.argv[2])
    slices = int(sys.argv[3]) if len(sys.argv) > 3 else 1000
    for path in make(work, slices):
        size = path.stat().st_size if path.is_file() else sum(
            file.stat().st_size for file in path.iterdir())
        for _ in range(3):
            start = time.perf_counter()
            process = subprocess.Popen(
                [exe, "doctor", str(path), "--out", str(work / "perf.html"),
                 "--json-out", str(work / "perf.json")], stderr=subprocess.DEVNULL)
            code = process.wait()
            seconds = time.perf_counter() - start
            print(f"{path.name}: {size / 1e6:.0f} MB, exit {code}, "
                  f"{seconds:.2f} s, peak {peak_mb(process):.0f} MB")


if __name__ == "__main__":
    main()
