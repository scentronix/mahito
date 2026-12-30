"""The add-in's network side: accepts requests and hands them to Fusion's main thread.

Nothing here touches Fusion's API, which is only safe on the main thread. A request becomes a
`Job`; `wake` asks the host to call `take` on the main thread, which runs the job and calls
`finish`. One job runs at a time: a request that arrives meanwhile is told `BUSY` at once rather
than left hanging.

A request is one line of JSON and so is its response; the connection then closes.
"""

import hmac
import json
import os
import secrets
import socket
import threading
import time

from .errors import MahitoError

MAX_REQUEST_BYTES = 16 * 1024 * 1024
#: How long a request waits for Fusion's main thread to pick it up.
DEFAULT_WAIT_MS = 15000


class Job:
    def __init__(self, request):
        self.id = request.get("id")
        self.cmd = request.get("cmd")
        self.session = request.get("session")
        self.params = request.get("params") or {}
        self.allow = request.get("allow") or []
        self.project = request.get("project")
        self.force = bool(request.get("force"))
        self.created = time.monotonic()
        self.started = None
        self.cancelled = False
        self.response = None
        self.done = threading.Event()
        self.picked = threading.Event()

    def describe(self):
        now = time.monotonic()
        out = {"cmd": self.cmd, "session": self.session, "state": "running" if self.started else "waiting"}
        out["ms"] = round(((now - self.started) if self.started else (now - self.created)) * 1000)
        return out


class Server:
    def __init__(self, home, protocol, commands, wake, fallback=None, bind="127.0.0.1", port=0, info=None, log=None,
                 token=None):
        """`commands`: the command definitions by name. `wake()`: asks the main thread to call
        `take`. `fallback(cmd, reason)`: answers an `immediate` command when the main thread cannot,
        or returns None. `info`: fields added to the endpoint file."""
        self.home = home
        self.protocol = protocol
        self.commands = commands
        self.wake = wake
        self.fallback = fallback or (lambda cmd, reason: None)
        self.bind = bind
        self.port = port
        self.info = info or {}
        self.log = log or (lambda line: None)
        # A new token every start, unless the owner fixed one so another machine can keep its copy.
        self.token = token or secrets.token_urlsafe(32)
        self._lock = threading.Lock()
        self._current = None
        self._socket = None
        self._thread = None
        self._closing = False
        self.last_tick = None

    # -- lifecycle -------------------------------------------------------------------------

    @property
    def endpoint_path(self):
        return os.path.join(self.home, "endpoint.json")

    def start(self):
        listener = socket.socket(socket.AF_INET6 if ":" in self.bind else socket.AF_INET, socket.SOCK_STREAM)
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind((self.bind, self.port))
        listener.listen(16)
        self._socket = listener
        self.port = listener.getsockname()[1]
        self._write_endpoint()
        self._thread = threading.Thread(target=self._accept, name="mahito-server", daemon=True)
        self._thread.start()

    def stop(self):
        self._closing = True
        if self._socket is not None:
            try:
                self._socket.close()
            except OSError:
                pass
        try:
            with open(self.endpoint_path, encoding="utf-8") as existing:
                ours = json.load(existing).get("token") == self.token
            if ours:
                os.remove(self.endpoint_path)
        except (OSError, ValueError):
            pass
        with self._lock:
            job, self._current = self._current, None
        if job is not None and not job.done.is_set():
            job.response = _failure(MahitoError("NOT_RUNNING", "The Mahito add-in stopped.", retryable=True))
            job.done.set()

    def _write_endpoint(self):
        os.makedirs(self.home, mode=0o700, exist_ok=True)
        endpoint = dict(self.info)
        endpoint.update({
            # A wildcard bind is reachable through loopback; say so rather than "0.0.0.0".
            "host": "127.0.0.1" if self.bind in ("0.0.0.0", "::", "") else self.bind,
            "port": self.port,
            "token": self.token,
            "protocol": self.protocol,
            "pid": os.getpid(),
            "started": int(time.time()),
        })
        # Written whole and private: the token in it is what lets a process drive Fusion.
        scratch = self.endpoint_path + ".new"
        handle = os.open(scratch, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(handle, "w", encoding="utf-8") as out:
            json.dump(endpoint, out, indent=2)
        os.replace(scratch, self.endpoint_path)

    # -- the main thread's side ------------------------------------------------------------

    def take(self):
        """The job waiting to run, marked as started; None when there is none. Main thread only."""
        self.last_tick = time.monotonic()
        with self._lock:
            job = self._current
            if job is None or job.started is not None or job.cancelled:
                return None
            job.started = time.monotonic()
        job.picked.set()
        return job

    def finish(self, job, response):
        with self._lock:
            if self._current is job:
                self._current = None
        job.response = response
        job.done.set()

    def busy(self):
        with self._lock:
            return self._current.describe() if self._current is not None else None

    # -- the network's side ----------------------------------------------------------------

    def _accept(self):
        while not self._closing:
            try:
                connection, _ = self._socket.accept()
            except OSError:
                return
            threading.Thread(target=self._serve, args=(connection,), name="mahito-request", daemon=True).start()

    def _serve(self, connection):
        started = time.monotonic()
        request_id = None
        cmd = None
        try:
            connection.settimeout(30)
            request = json.loads(_read_line(connection))
            if not isinstance(request, dict):
                raise MahitoError("BAD_PARAMS", "A request is a JSON object.")
            request_id = request.get("id")
            cmd = request.get("cmd")
            connection.settimeout(None)
            response = self._handle(request)
        except MahitoError as error:
            response = _failure(error)
        except (ValueError, UnicodeDecodeError) as error:
            response = _failure(MahitoError("BAD_PARAMS", f"The request is not valid JSON: {error}"))
        except OSError:
            connection.close()
            return
        response["id"] = request_id
        response["ms"] = round((time.monotonic() - started) * 1000, 1)
        code = "ok" if response.get("ok") else response.get("error", {}).get("code")
        self.log(f"{cmd} -> {code} in {response['ms']} ms")
        try:
            connection.sendall(json.dumps(response, separators=(",", ":")).encode("utf-8") + b"\n")
        except OSError:
            pass
        finally:
            connection.close()

    def _handle(self, request):
        if not hmac.compare_digest(str(request.get("token", "")).encode("utf-8"), self.token.encode("utf-8")):
            raise MahitoError("UNAUTHORIZED", "The request's token is not this add-in's.",
                              hint="The add-in writes a new token each time it starts. Read it again from endpoint.json.")
        if request.get("protocol") != self.protocol:
            raise MahitoError("PROTOCOL", f"The add-in speaks protocol {self.protocol}, the request {request.get('protocol')!r}.",
                              hint="Run `ma install` so the add-in matches the command line, then restart the add-in.")
        cmd = request.get("cmd")
        definition = self.commands.get(cmd)
        if definition is None:
            raise MahitoError("UNKNOWN_COMMAND", f"There is no command {cmd!r}.", hint="`ma guide commands` lists them.")
        if not isinstance(request.get("params") or {}, dict):
            raise MahitoError("BAD_PARAMS", "A command's params are a JSON object.")
        job = Job(request)
        immediate = bool(definition.get("immediate"))
        wait_ms = request.get("wait_ms")
        if not isinstance(wait_ms, (int, float)) or wait_ms <= 0:
            wait_ms = 3000 if immediate else DEFAULT_WAIT_MS

        with self._lock:
            running = self._current
            if running is None:
                self._current = job
        if running is not None:
            answer = self.fallback(cmd, "busy") if immediate else None
            if answer is not None:
                return {"ok": True, "result": answer}
            what = running.describe()
            raise MahitoError("BUSY", f"Fusion is running another Mahito command ({what['cmd']}, {what['ms']} ms so far).",
                              hint="Retry when it is done. `ma status` shows what is running.", retryable=True, details=what)

        try:
            self.wake()
        except Exception as error:  # the host's event is gone: the add-in is shutting down
            self.finish(job, None)
            raise MahitoError("NOT_RUNNING", f"The add-in could not reach Fusion's main thread: {error}", retryable=True)

        if not job.picked.wait(wait_ms / 1000):
            with self._lock:
                # Decided under the lock, so the main thread cannot start the job after we give up.
                gave_up = job.started is None
                if gave_up:
                    job.cancelled = True
                    if self._current is job:
                        self._current = None
            if gave_up:
                answer = self.fallback(cmd, "unresponsive") if immediate else None
                if answer is not None:
                    return {"ok": True, "result": answer}
                raise MahitoError(
                    "UNRESPONSIVE", f"Fusion did not pick the request up within {round(wait_ms)} ms.",
                    hint="A dialog may be open in Fusion, or it is busy computing. Nothing was changed. Retry once Fusion is idle.",
                    retryable=True)
        job.done.wait()
        if job.response is None:
            raise MahitoError("NOT_RUNNING", "The Mahito add-in stopped.", retryable=True)
        return job.response


def _read_line(connection):
    chunks = []
    size = 0
    while True:
        chunk = connection.recv(65536)
        if not chunk:
            break
        chunks.append(chunk)
        size += len(chunk)
        if size > MAX_REQUEST_BYTES:
            raise MahitoError("BAD_PARAMS", "The request is larger than 16 MiB.")
        if b"\n" in chunk:
            break
    return b"".join(chunks).split(b"\n", 1)[0].decode("utf-8")


def _failure(error):
    return {"ok": False, "error": error.to_json()}


def success(result):
    return {"ok": True, "result": result}


def failure(error):
    return _failure(error)
