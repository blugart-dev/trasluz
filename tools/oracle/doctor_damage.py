"""How much lost data does `trasluz doctor` notice?

Usage: python tools/oracle/doctor_damage.py TRASLUZ_EXE WORK_FOLDER SEED FOLDER...
Every direct subfolder of each FOLDER is one healthy study. For each one, a
copy is made in WORK_FOLDER (a new folder, removed at the end) where a single
image has lost a disc sector of 2048 bytes, or everything after one, and the
report is read. Losses of what was already zero are not counted.
"""
import json
import os
import pathlib
import random
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

SECTOR = 2048
RUNS = 2


def hurt(data, kind, rng):
    pixels = data.rfind(b"\xe0\x7f\x10\x00") + 12
    first = pixels // SECTOR + 1
    start = rng.randrange(first, max(len(data) // SECTOR, first + 1)) * SECTOR
    end = len(data) if kind == "tail" else min(start + SECTOR, len(data))
    if sum(1 for byte in data[start:end] if byte) < 200:
        return None
    return data[:start] + bytes(end - start) + data[end:]


def try_one(exe, work, seed, job):
    number, folder, kind, run = job
    rng = random.Random(f"{seed} {folder.name} {kind} {run}")
    files = sorted(path for path in folder.rglob("*") if path.is_file())
    images = [path for path in files if path.stat().st_size > 4 * SECTOR
              and path.open("rb").read(132)[128:] == b"DICM"]
    if len(images) < 10:
        return None
    # Losses at the ends of a series have nothing to be compared with.
    victim = rng.choice(images[len(images) // 10:len(images) * 9 // 10])
    data = hurt(victim.read_bytes(), kind, rng)
    if data is None:
        return None
    copy = work / f"{number}-{kind}-{run}"
    for path in files:
        target = copy / path.relative_to(folder)
        target.parent.mkdir(parents=True, exist_ok=True)
        if path == victim:
            target.write_bytes(data)
        else:
            os.link(path, target)
    html = work / f"{copy.name}.html"
    done = subprocess.run([exe, "doctor", str(copy), "--out", str(html)],
                          capture_output=True, encoding="utf8")
    # The others are verdicts.
    if done.returncode == 1:
        raise RuntimeError(done.stderr)
    shutil.rmtree(copy)
    report = json.loads(done.stdout)
    issues = list(report["issues"])
    for study in report["studies"]:
        issues += study["issues"]
        for series in study["series"]:
            issues += series["issues"]
    defects = {issue["code"] for issue in issues if issue["severity"] == "defect"}
    return folder.name, kind, defects


def main():
    exe, work, seed, *roots = sys.argv[1:]
    exe = str(pathlib.Path(exe).absolute())
    work = pathlib.Path(work).absolute()
    work.mkdir(parents=True)
    folders = [d for r in roots for d in sorted(pathlib.Path(r).iterdir()) if d.is_dir()]
    jobs = [(number, folder, kind, run) for number, folder in enumerate(folders)
            for kind in ("sector", "tail") for run in range(RUNS)]
    counts = {}
    with ThreadPoolExecutor(3) as pool:
        for result in pool.map(lambda job: try_one(exe, work, seed, job), jobs):
            if result is None:
                continue
            name, kind, defects = result
            seen = "lost_data" if "lost_data" in defects else "other" if defects else "missed"
            counts.setdefault(kind, {"lost_data": 0, "other": 0, "missed": 0})[seen] += 1
            if seen == "missed":
                print(f"missed: {name}, {kind}")
    shutil.rmtree(work)
    for kind, seen in counts.items():
        print(f"{kind}: {sum(seen.values())} losses; {seen['lost_data']} found as lost data, "
              f"{seen['other']} as another defect, {seen['missed']} missed")


if __name__ == "__main__":
    main()
