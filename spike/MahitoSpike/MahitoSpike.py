# Mahito spike add-in. DEVELOPMENT ONLY: never ship or install this for users.
#
# It runs Python sent over a localhost socket on Fusion's main thread, which is exactly what the
# real Mahito add-in must never allow. It exists so the spike can probe Fusion's behaviour
# (native module loading, undo grouping, viewport capture) without a human clicking through it.
#
# Channel: 127.0.0.1 on an ephemeral port, one JSON line per connection, guarded by a random
# token written to ~/.mahito/spike.json (mode 0600).

import contextlib
import io
import json
import os
import secrets
import socket
import threading
import traceback

import adsk.core

EVENT_ID = "MahitoSpikeExec"
STATE_FILE = os.path.expanduser("~/.mahito/spike.json")

_app = None
_handlers = []
_server = None
_pending = {}
_pending_lock = threading.Lock()
_globals = {"__name__": "mahito_spike"}


class _ExecHandler(adsk.core.CustomEventHandler):
    def notify(self, args):
        try:
            job_id = args.additionalInfo
            with _pending_lock:
                job = _pending.get(job_id)
            if job is None:
                return
            out = io.StringIO()
            reply = {"ok": True}
            try:
                _globals.pop("result", None)
                with contextlib.redirect_stdout(out):
                    exec(compile(job["code"], "<spike>", "exec"), _globals)
                reply["result"] = _globals.get("result")
            except BaseException:
                reply = {"ok": False, "error": traceback.format_exc()}
            reply["stdout"] = out.getvalue()
            job["reply"] = reply
            job["done"].set()
        except BaseException:
            pass


def _serve(sock, token):
    while True:
        try:
            conn, _ = sock.accept()
        except OSError:
            return
        threading.Thread(target=_handle, args=(conn, token), daemon=True).start()


def _handle(conn, token):
    with conn:
        try:
            data = b""
            while not data.endswith(b"\n"):
                chunk = conn.recv(65536)
                if not chunk:
                    break
                data += chunk
            request = json.loads(data)
            if not secrets.compare_digest(str(request.get("token", "")), token):
                reply = {"ok": False, "error": "bad token"}
            else:
                job_id = secrets.token_hex(8)
                job = {"code": request["code"], "done": threading.Event(), "reply": None}
                with _pending_lock:
                    _pending[job_id] = job
                _app.fireCustomEvent(EVENT_ID, job_id)
                if job["done"].wait(float(request.get("timeout", 60))):
                    reply = job["reply"]
                else:
                    reply = {"ok": False, "error": "timed out waiting for Fusion's main thread"}
                with _pending_lock:
                    _pending.pop(job_id, None)
            try:
                payload = json.dumps(reply)
            except (TypeError, ValueError):
                reply["result"] = repr(reply.get("result"))
                payload = json.dumps(reply)
            conn.sendall(payload.encode() + b"\n")
        except BaseException:
            with contextlib.suppress(BaseException):
                conn.sendall(json.dumps({"ok": False, "error": traceback.format_exc()}).encode() + b"\n")


def run(context):
    global _app, _server
    _app = adsk.core.Application.get()
    event = _app.registerCustomEvent(EVENT_ID)
    handler = _ExecHandler()
    event.add(handler)
    _handlers.append(handler)

    token = secrets.token_hex(24)
    _server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    _server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    _server.bind(("127.0.0.1", 0))
    _server.listen(8)
    os.makedirs(os.path.dirname(STATE_FILE), mode=0o700, exist_ok=True)
    fd = os.open(STATE_FILE, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as f:
        json.dump({"port": _server.getsockname()[1], "token": token, "pid": os.getpid()}, f)
    threading.Thread(target=_serve, args=(_server, token), daemon=True).start()


def stop(context):
    global _server
    with contextlib.suppress(BaseException):
        if _server is not None:
            _server.close()
            _server = None
    with contextlib.suppress(BaseException):
        os.remove(STATE_FILE)
    with contextlib.suppress(BaseException):
        _app.unregisterCustomEvent(EVENT_ID)
    _handlers.clear()
