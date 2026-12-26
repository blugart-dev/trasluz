"""Run `trasluz doctor` over folders of public studies and summarise the verdicts.

Usage: python tools/oracle/doctor_public.py TRASLUZ_EXE FOLDER...
Every direct subfolder of each FOLDER is one study copy. The studies are
healthy, so any verdict other than "no problems" needs an explanation.
"""
import json
import pathlib
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor


def run(exe, folder, out):
    start = time.time()
    html = pathlib.Path(out) / f"{folder.parent.name}-{folder.name}.html"
    done = subprocess.run(
        [exe, "doctor", str(folder), "--out", str(html)],
        capture_output=True, encoding="utf8", timeout=120)
    seconds = time.time() - start
    # The others are verdicts.
    if done.returncode == 1:
        return folder, seconds, None, done.stderr.strip().splitlines()[-1:]
    return folder, seconds, json.loads(done.stdout), html.stat().st_size


def main():
    exe, *roots = sys.argv[1:]
    folders = [d for r in roots for d in sorted(pathlib.Path(r).iterdir()) if d.is_dir()]
    with tempfile.TemporaryDirectory() as out, ThreadPoolExecutor(3) as pool:
        for folder, seconds, report, extra in pool.map(lambda f: run(exe, f, out), folders):
            if report is None:
                print(f"## {folder.name}: ERROR {extra}")
                continue
            print(f"## {folder.name} [{seconds:.1f}s, {extra // 1024} KB] {report['verdict']}")
            seen = {}
            for issue in report["media"]["problems"] + report["issues"]:
                seen[issue["message"]] = seen.get(issue["message"], 0) + 1
            for study in report["studies"]:
                for issue in study["issues"]:
                    seen[issue["message"]] = seen.get(issue["message"], 0) + 1
                for series in study["series"]:
                    print(f"   - {series['plain_name']} | {series['role']} | {series['status']} | "
                          f"{series['readable_image_count']}/{series['image_count']}")
                    for issue in series["issues"]:
                        seen[issue["message"]] = seen.get(issue["message"], 0) + 1
            for message, count in seen.items():
                print(f"   ! {count}x {message}")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf8")
    main()
