"""A minimal Mahito client, for tests and for poking a running add-in without the `ma` binary.

    python3 tests/client.py status
    python3 tests/client.py run '{"code": "return root.bRepBodies.count"}'
"""

import json
import os
import socket
import sys


def endpoint(home=None):
    home = home or os.environ.get("MAHITO_HOME") or os.path.join(os.path.expanduser("~"), ".mahito")
    with open(os.path.join(home, "endpoint.json"), encoding="utf-8") as source:
        return json.load(source)


def request(cmd, params=None, home=None, **fields):
    where = endpoint(home)
    message = {"id": "t", "protocol": where["protocol"], "token": where["token"], "cmd": cmd, "params": params or {}}
    message.update(fields)
    with socket.create_connection((where["host"], where["port"]), timeout=10) as connection:
        connection.sendall(json.dumps(message).encode("utf-8") + b"\n")
        connection.settimeout(300)
        data = b""
        while not data.endswith(b"\n"):
            chunk = connection.recv(1 << 20)
            if not chunk:
                break
            data += chunk
    return json.loads(data)


if __name__ == "__main__":
    params = json.loads(sys.argv[2]) if len(sys.argv) > 2 else {}
    extra = json.loads(sys.argv[3]) if len(sys.argv) > 3 else {}
    print(json.dumps(request(sys.argv[1], params, **extra), indent=2))
