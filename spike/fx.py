#!/usr/bin/env python3
"""Send Python to the MahitoSpike add-in and print the reply. Development only.

    python3 spike/fx.py 'result = app.version'
    python3 spike/fx.py < probe.py

The code runs on Fusion's main thread with a persistent globals dict; set `result` to return a
JSON-serialisable value. Exit status is 0 when the code ran without raising.
"""

import json
import os
import socket
import sys


def main():
    code = sys.argv[1] if len(sys.argv) > 1 else sys.stdin.read()
    timeout = float(os.environ.get("FX_TIMEOUT", "60"))
    try:
        with open(os.path.expanduser("~/.mahito/spike.json")) as f:
            state = json.load(f)
    except FileNotFoundError:
        print("MahitoSpike is not running (no ~/.mahito/spike.json)", file=sys.stderr)
        return 2
    with socket.create_connection(("127.0.0.1", state["port"]), timeout=timeout + 5) as conn:
        conn.sendall(json.dumps({"token": state["token"], "code": code, "timeout": timeout}).encode() + b"\n")
        data = b""
        while not data.endswith(b"\n"):
            chunk = conn.recv(65536)
            if not chunk:
                break
            data += chunk
    reply = json.loads(data)
    if reply.get("stdout"):
        sys.stdout.write(reply["stdout"])
    if reply.get("ok"):
        if reply.get("result") is not None:
            print(json.dumps(reply["result"], indent=2))
        return 0
    print(reply.get("error", "unknown error"), file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
