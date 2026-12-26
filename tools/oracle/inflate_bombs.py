"""Peak memory of Trasluz with small files that expand to a lot.

Usage: python tools/oracle/inflate_bombs.py WORK_FOLDER TRASLUZ_EXE [CASE...]
       python tools/oracle/inflate_bombs.py WORK_FOLDER --list
Writes the cases once to WORK_FOLDER (synthetic, a few MB each) and runs every
command on them. Needs only Python. Peak memory is measured on Windows only.
"""
import concurrent.futures
import ctypes
import json
import pathlib
import struct
import subprocess
import sys
import time
import zipfile
import zlib

EXPLICIT, DEFLATED = "1.2.840.10008.1.2.1", "1.2.840.10008.1.2.1.99"
IMPLICIT, J2K = "1.2.840.10008.1.2", "1.2.840.10008.1.2.4.90"
UNDEFINED = 0xFFFFFFFF
MB = 1 << 20
SERIES = "1.2.3.901.1"
LONG = (b"OB", b"OW", b"SQ", b"UN", b"UT")
SEQ_END = struct.pack("<HHI", 0xFFFE, 0xE0DD, 0)
ITEM_END = struct.pack("<HHI", 0xFFFE, 0xE00D, 0)


def head(tag, vr, length):
    out = struct.pack("<HH", *tag) + vr
    if vr in LONG:
        return out + b"\0\0" + struct.pack("<I", length)
    return out + struct.pack("<H", length)


def element(tag, vr, value):
    value = value.encode() if isinstance(value, str) else value
    if len(value) % 2:
        value += b"\0" if vr in (b"UI", b"OB") else b" "
    return head(tag, vr, len(value)) + value


def item(length=UNDEFINED):
    return struct.pack("<HHI", 0xFFFE, 0xE000, length)


def us(value):
    return struct.pack("<H", value)


def meta(syntax):
    return b"\0" * 128 + b"DICM" + element((2, 0x10), b"UI", syntax)


def fill(size, pattern=b"\0"):
    """`size` bytes in blocks, so that nothing large is ever held here."""
    block = pattern * (MB // len(pattern))
    while size > 0:
        yield block[:size]
        size -= len(block)


def header(number=0, rows=16, cols=16, frames=None, colour=False, geometry=True):
    out = [
        element((8, 0x16), b"UI", "1.2.840.10008.5.1.4.1.1.2"),
        element((8, 0x60), b"CS", "CT"),
        element((0x20, 0xD), b"UI", "1.2.3.901"),
        element((0x20, 0xE), b"UI", SERIES),
        element((0x20, 0x13), b"IS", str(number + 1)),
    ]
    if geometry:
        out += [element((0x20, 0x32), b"DS", f"0\\0\\{number}"),
                element((0x20, 0x37), b"DS", "1\\0\\0\\0\\1\\0")]
    out += [element((0x28, 2), b"US", us(3 if colour else 1)),
            element((0x28, 4), b"CS", "RGB" if colour else "MONOCHROME2")]
    if colour:
        out.append(element((0x28, 6), b"US", us(0)))
    if frames:
        out.append(element((0x28, 8), b"IS", str(frames)))
    out += [element((0x28, 0x10), b"US", us(rows)),
            element((0x28, 0x11), b"US", us(cols))]
    if geometry:
        out.append(element((0x28, 0x30), b"DS", "1\\1"))
    bits = 8 if colour else 16
    out += [element((0x28, 0x100), b"US", us(bits)),
            element((0x28, 0x101), b"US", us(bits)),
            element((0x28, 0x102), b"US", us(bits - 1)),
            element((0x28, 0x103), b"US", us(0))]
    return b"".join(out)


def pixels(size=512):
    data = b"".join(us((i * 7919) % 4000) for i in range(size // 2))
    return element((0x7FE0, 0x10), b"OW", data)


def private(size):
    yield head((9, 0x1001), b"OB", size)
    yield from fill(size)


def unneeded(number, size):
    yield header(number)
    yield head((0x29, 0x1099), b"OB", size)
    yield from fill(size)
    yield pixels()


def in_sequence(number, size):
    yield header(number)
    yield head((0x29, 0x1099), b"SQ", UNDEFINED) + item()
    yield from private(size)
    yield ITEM_END + SEQ_END + pixels()


def in_frame_group(number, size):
    yield header(number, frames=1)
    yield head((0x5200, 0x9230), b"SQ", UNDEFINED) + item()
    yield from private(size)
    yield ITEM_END + SEQ_END + pixels()


def tiny_elements(number, size):
    yield header(number)
    yield from fill(size // 8 * 8, head((0x29, 0x1099), b"LO", 0))
    yield pixels()


def empty_groups(number, size):
    """Sequences that the parser looks at, without items."""
    yield header(number)
    empty = head((0x5200, 0x9230), b"SQ", UNDEFINED) + SEQ_END
    yield from fill(size // MB * (MB // 20 * 20), empty)
    yield pixels()


def needed_text(number, size):
    yield header(number)
    yield head((8, 0x103E), b"UN", size)
    yield from fill(size, b" ")
    yield pixels()


def many_values(number, size):
    yield header(number)
    yield head((8, 8), b"UN", size)
    yield from fill(size, b"A\\")
    yield pixels()


def many_warnings(number, size):
    yield header(number)
    yield from fill(size // 8 * 8, head((0x18, 0x9087), b"US", 0))
    yield pixels()


def surplus_pixels(number, size):
    yield header(number)
    yield head((0x7FE0, 0x10), b"OW", size)
    yield from fill(size)


def flat_cine(number, size):
    frames = size // (1024 * 1024 * 3)
    yield header(number, 1024, 1024, frames, colour=True, geometry=False)
    yield head((0x7FE0, 0x10), b"OW", frames * 1024 * 1024 * 3)
    yield from fill(frames * 1024 * 1024 * 3, bytes(range(256)))


def many_frames(number, size):
    yield header(number, 1, 1, 65534, colour=True, geometry=False)
    yield head((0x5200, 0x9230), b"SQ", UNDEFINED)
    yield item(0) * 65534
    yield SEQ_END
    yield element((0x7FE0, 0x10), b"OW", b"\1" * (65534 * 3))


def long_texts(number, size):
    """Every text that is kept, as long as it may be."""
    yield element((8, 8), b"UN", b"A" * size)
    yield header(number)
    for tag in ((8, 0x103E), (0x10, 0x10), (0x10, 0x20), (0x10, 0x30), (8, 0x50),
                (8, 0x1030), (0x18, 0x1030), (0x18, 0x15)):
        yield element(tag, b"UN", f"{number:06}".encode() + b"B" * (size - 6))
    yield pixels()


def flat_j2k(number, _size):
    """One 8192x8192 image in half a million empty code-blocks."""
    side = 8192

    def marker(code, body):
        return struct.pack(">HH", code, len(body) + 2) + body
    siz = struct.pack(">HIIIIIIIIH", 0, side, side, 0, 0, side, side, 0, 0, 1)
    stream = b"\xff\x4f" + marker(0xFF51, siz + bytes([15, 1, 1]))
    stream += marker(0xFF52, bytes([0, 0, 0, 1, 0, 0, 1, 2, 0, 1]))
    stream += marker(0xFF5C, bytes([0x20, 16 << 3]))
    stream += marker(0xFF90, struct.pack(">HIBB", 0, 12 + 2 + 1, 0, 1))
    stream += b"\xff\x93\0\xff\xd9"
    stream += b"\0" * (len(stream) % 2)
    yield header(number, side, side)
    yield head((0x7FE0, 0x10), b"OB", UNDEFINED) + item(0)
    yield item(len(stream)) + stream + SEQ_END


def deflate(chunks):
    packer = zlib.compressobj(9, zlib.DEFLATED, -15)
    out = b"".join(packer.compress(chunk) for chunk in chunks) + packer.flush()
    return out + b"\0" * (len(out) % 2)


def folder(path, make, size, count, syntax=DEFLATED):
    path.mkdir(parents=True)

    def write(number):
        body = make(number, size)
        body = deflate(body) if syntax == DEFLATED else b"".join(body)
        (path / f"IM{number:04}").write_bytes(meta(syntax) + body)
    with concurrent.futures.ThreadPoolExecutor() as pool:  # zlib frees the GIL
        list(pool.map(write, range(count)))


def archive(path, entries):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as out:
        for name, chunks in entries:
            with out.open(name, "w", force_zip64=True) as entry:
                for chunk in chunks:
                    entry.write(chunk)


def with_meta(chunks, syntax=EXPLICIT):
    yield meta(syntax)
    yield from chunks


def dicomdir(size):
    yield meta(EXPLICIT)
    yield from private(size)
    yield head((4, 0x1220), b"SQ", UNDEFINED) + SEQ_END


BIG, ENTRY, CINE = 1500 * MB, 500 * MB, 900 * MB
FOLDERS = {
    "private": (unneeded, BIG, 1), "private16": (unneeded, BIG, 16),
    "sequence": (in_sequence, BIG, 1), "frame-group": (in_frame_group, BIG, 1),
    "tiny-elements": (tiny_elements, BIG, 1), "needed-text": (needed_text, BIG, 1),
    "empty-groups": (empty_groups, BIG, 1),
    "many-values": (many_values, 64 * MB, 1), "many-warnings": (many_warnings, 64 * MB, 1),
    "surplus-pixels": (surplus_pixels, BIG, 1), "flat-cine": (flat_cine, CINE, 1),
    "flat-cine8": (flat_cine, CINE, 8), "many-frames16": (many_frames, 0, 16),
    "flat-j2k8": (flat_j2k, 0, 8), "long-texts4000": (long_texts, 65536, 4000),
}
ZIPS = {
    "zip-private": lambda: [("IM0", with_meta(unneeded(0, ENTRY)))],
    "zip-private4": lambda: [
        (f"IM{n}", with_meta(unneeded(n, ENTRY))) for n in range(4)],
    "zip-frame-group": lambda: [("IM0", with_meta(in_frame_group(0, ENTRY)))],
    "zip-surplus": lambda: [("IM0", with_meta(surplus_pixels(0, ENTRY)))],
    "zip-deflated": lambda: [
        (f"IM{n}", iter([meta(DEFLATED) + deflate(unneeded(n, BIG))])) for n in range(4)],
    "zip-dicomdir": lambda: [("DICOMDIR", dicomdir(ENTRY)),
                             ("IM0", with_meta(unneeded(0, 100)))],
    "zip-headerless": lambda: [("IM0", unneeded(0, ENTRY))],
}


def make(work, name):
    path = work / name
    if name in ZIPS:
        path = path.with_suffix(".zip")
        if not path.exists():
            archive(path, ZIPS[name]())
    elif not path.exists():
        maker, size, count = FOLDERS[name]
        folder(path, maker, size, count, J2K if maker is flat_j2k else DEFLATED)
    return path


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


def commands(work, path):
    out = [["doctor", str(path), "--out", str(work / f"{path.name}.html"),
            "--json-out", str(work / f"{path.name}.json")]]
    if path.suffix != ".zip":
        chosen = [str(path), "--series", SERIES]
        window = ["--plane", "axial", "--window", "500,1000",
                  "--out", str(work / f"{path.name}.png")]
        out += [["series", str(path)], ["slice", *chosen, "--index", "0", *window],
                ["mip", *chosen, *window], ["probe", *chosen, "--voxel", "0,0,0"]]
    return out


def mcp_calls(path):
    """One session per tool, as the peak is that of the process."""
    target = {"path": path.name}
    for tool, extra in (("list_series", {}), ("render_slice", {
            "series": SERIES, "plane": "axial", "index": 0}), ("doctor", {})):
        if path.suffix != ".zip" or tool == "doctor":
            yield tool, [
                {"id": 1, "method": "initialize", "params": {
                    "protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": {"name": "bombs", "version": "1"}}},
                {"method": "notifications/initialized"},
                {"id": 2, "method": "tools/call",
                 "params": {"name": tool, "arguments": {**target, **extra}}}]


def run(args, stdin=b""):
    start = time.perf_counter()
    process = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE)
    out, err = process.communicate(stdin)
    return process.returncode, time.perf_counter() - start, peak_mb(process), out, err


def outcome(code, out, err):
    text = (err if code == 1 else out).decode(errors="replace")
    try:
        data = json.loads(text)
        if "verdict_code" in data:
            return data["verdict_code"]
        if "series" in data:
            return f"{len(data['series'])} series, {len(data['skipped'])} skipped"
    except ValueError:
        pass
    return "ok" if code != 1 else text.strip().splitlines()[-1][:150]


def main():
    work = pathlib.Path(sys.argv[1]).resolve()
    names = sys.argv[3:] or [*FOLDERS, *ZIPS]
    if sys.argv[2] == "--list":
        return print(*names)
    trasluz = str(pathlib.Path(sys.argv[2]).resolve())
    work.mkdir(parents=True, exist_ok=True)
    for name in names:
        path = make(work, name)
        files = [path] if path.is_file() else list(path.iterdir())
        size = sum(file.stat().st_size for file in files)
        print(f"{name}: {len(files)} file(s), {size / 1e6:.2f} MB", flush=True)
        for args in commands(work, path):
            code, seconds, peak, out, err = run([trasluz,*args])
            if args[0] == "doctor" and code != 1:
                out = pathlib.Path(args[-1]).read_bytes()
            print(f"  {args[0]:18} {peak:6.0f} MB {seconds:6.1f} s  "
                  f"{outcome(code, out, err)}", flush=True)
        for tool, messages in mcp_calls(path):
            lines = "".join(
                json.dumps({"jsonrpc": "2.0", **message}) + "\n" for message in messages)
            code, seconds, peak, out, _ = run([trasluz,"mcp", str(work)], lines.encode())
            result = json.loads(out.splitlines()[-1])
            failed = "error" in result or result["result"].get("isError")
            print(f"  mcp {tool:14} {peak:6.0f} MB {seconds:6.1f} s  "
                  f"{'error' if failed else 'ok'}", flush=True)


if __name__ == "__main__":
    main()
