"""Hostile input: valid streams with random damage must never panic or hang.

Usage: python tools/oracle/j2k_mutate.py [seed] [count] [decoder]

Pass a debug build of the decode_raw example to run with overflow checks on.
"""
import collections
import os
import random
import sys
import tempfile
import time

import common
import j2k_fuzz
import j2k_styles


def main():
    seed = int(sys.argv[1]) if len(sys.argv) > 1 else 1
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 1000
    if len(sys.argv) > 3:
        common.DECODER = sys.argv[3]
    rng = random.Random(seed)
    sources = []
    while len(sources) < 40:
        try:
            stream, _, rows, cols, samples, bits, signed, lossy, *_ = j2k_fuzz.build(rng, len(sources))
        except (OSError, ValueError):
            continue
        sources.append((stream, rows, cols, samples, bits, signed, lossy))
    for style in rng.sample(range(64), 20):
        stream, rows, cols, bits, _, _ = j2k_styles.build(rng, style)
        sources.append((stream, rows, cols, 1, bits, False, False))
    with tempfile.TemporaryDirectory(prefix="trasluz-j2k-") as work:
        paths, notes = [], []
        for index in range(count):
            stream, rows, cols, samples, bits, signed, lossy = rng.choice(sources)
            data = bytearray(stream)
            header = max(data.find(b"\xff\x93"), 4)
            for _ in range(rng.choice([1, 1, 2, 8])):
                limit = header if rng.random() < 0.6 else len(data)
                data[rng.randrange(min(limit, len(data)))] = rng.randrange(256)
            if rng.random() < 0.2:
                del data[rng.randrange(len(data)):]
            path = os.path.join(work, "%d.dcm" % index)
            syntax = common.LOSSY if lossy else common.LOSSLESS
            with open(path, "wb") as out:
                out.write(common.dicom(bytes(data), rows, cols, samples, bits, signed, syntax))
            paths.append(path)
            notes.append(bytes(data))
        started = time.time()
        results = common.trasluz_decode(paths)
        elapsed = time.time() - started
    stats = collections.Counter(status.split(" ")[0] for status, _ in results)
    print("seed %d: %s in %.1f s" % (seed, dict(stats), elapsed))
    panics = [note for (status, _), note in zip(results, notes) if status == "PANIC"]
    for note in panics[:3]:
        print("  PANIC on", note.hex()[:600])
    sys.exit(1 if panics else 0)


if __name__ == "__main__":
    main()
