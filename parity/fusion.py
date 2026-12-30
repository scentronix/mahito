#!/usr/bin/env python3
"""The parity cases in the Fusion that is running, which decides what is right.

    parity/fusion.py record [case...]   builds each case in Fusion and writes what it measures to
                                        golden/, which the Rust tests hold Mahito's modeller to
    parity/fusion.py cycle [case...]    builds each case in Mahito's own modeller, pushes it, pulls
                                        it back, and compares the shapes every time

Uses `ma` from the path, or the one in $MA. Works in documents of its own and closes them unsaved.
Look at `git diff golden/` after recording: a difference is a change in Fusion or in a case.
"""

import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
MA = os.path.abspath(os.environ["MA"]) if "MA" in os.environ else "ma"


def read(*parts):
    with open(os.path.join(HERE, *parts), encoding="utf-8") as file:
        return file.read()


def ma(*args, script=None, cwd=None):
    out = subprocess.run([MA, *args, "--json"], input=script or "", capture_output=True, text=True, cwd=cwd).stdout
    answer = json.loads(out)
    if not answer["ok"]:
        raise RuntimeError(json.dumps(answer["error"]))
    return answer["result"]


def close(session):
    ma("fusion", "run", "-", "--no-atomic", "--allow", "cloud", "-s", session, script="doc.close(false)")
    ma("fusion", "session", "close", session)


def record(case, script, folder):
    ma("fusion", "session", "new", "parity")
    try:
        bodies = ma("fusion", "run", "-", "--probe", "-s", "parity", script=script, cwd=folder)["result"]
    finally:
        close("parity")
    with open(os.path.join(HERE, "golden", case + ".json"), "w", encoding="utf-8") as golden:
        json.dump(bodies, golden, indent=1)
    return f"{len(bodies)} bodies"


def cycle(case, script, folder):
    ma("new", case, cwd=folder)
    ma("run", "-", "-d", case, script=script, cwd=folder)
    pushed = ma("push", "-d", case, "-s", "parity", cwd=folder)
    try:
        ma("new", "back", cwd=folder)
        pulled = ma("pull", "-s", "parity", "-d", "back", cwd=folder)
        again = ma("verify", "-d", "back", "-s", "parity", cwd=folder)
    finally:
        close("parity")
    for step, answer in (("push", pushed), ("pull", pulled), ("verify", again)):
        if answer["same"] is not True:
            raise RuntimeError(f"{step}: {json.dumps(answer)}")
    return f"{again['bodies']} bodies, the same three times"


def main():
    do = {"record": record, "cycle": cycle}.get(sys.argv[1] if len(sys.argv) > 1 else "")
    if do is None:
        sys.exit(__doc__)
    scripts = {name[:-3]: read("lib.js") + read("cases", name) for name in sorted(os.listdir(os.path.join(HERE, "cases")))}
    scripts["everything"] = read("everything.js")  # one of everything there is, in one document
    failed = 0
    for case in sys.argv[2:] or scripts:
        with tempfile.TemporaryDirectory() as folder:
            try:
                print("ok    ", case, do(case, scripts[case], folder), flush=True)
            except RuntimeError as error:
                failed += 1
                print("FAILED", case, error, flush=True)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
