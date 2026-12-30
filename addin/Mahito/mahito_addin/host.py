"""The add-in's Fusion side: gets jobs onto the main thread and runs them.

A job reaches the main thread through a custom event, which Fusion delivers there. A job that
changes the design runs inside one Fusion command (`transact`), which is what makes a script a
single undo step and lets a failed one roll back.
"""

import json
import os
import time
import traceback

import adsk.core
import adsk.fusion

try:
    import adsk.cam as _cam
except Exception:  # noqa: BLE001 - a Fusion without the Manufacture workspace
    _cam = None

from . import commands
from .errors import MahitoError
from .server import Server, failure, success
from .sessions import Sessions

EVENT_ID = "MahitoJob"
COMMAND_ID = "MahitoTransaction"
#: What `ui.activeCommand` reads when the person is not in the middle of anything.
IDLE_COMMANDS = ("SelectCommand", "", None)

_host = None


def start():
    """Starts the add-in. Starting it twice restarts it."""
    global _host
    stop()
    _host = Host()
    _host.start()
    return _host


def stop():
    global _host
    if _host is not None:
        current, _host = _host, None
        current.stop()


def current():
    return _host


def home_dir():
    return os.environ.get("MAHITO_HOME") or os.path.join(os.path.expanduser("~"), ".mahito")


class _JobHandler(adsk.core.CustomEventHandler):
    def __init__(self, host):
        super().__init__()
        self.host = host

    def notify(self, args):
        self.host.tick()


class _CommandCreated(adsk.core.CommandCreatedEventHandler):
    def __init__(self, host):
        super().__init__()
        self.host = host

    def notify(self, args):
        handler = _CommandExecute(self.host)
        args.command.execute.add(handler)
        self.host.keep(handler)


class _CommandExecute(adsk.core.CommandEventHandler):
    def __init__(self, host):
        super().__init__()
        self.host = host

    def notify(self, args):
        transaction = self.host.transaction
        if transaction is None:
            return  # started by something other than `transact`: nothing to do
        try:
            value, keep = transaction["work"]()
            transaction["value"] = value
        except BaseException as error:  # noqa: BLE001 - anything escaping here would crash the command
            transaction["error"] = error
            keep = False
        if not keep:
            # Failing the command is what makes Fusion put the design back as it was.
            args.executeFailed = True
            args.executeFailedMessage = transaction["discard"]


class Host:
    def __init__(self):
        self.app = adsk.core.Application.get()
        self.ui = self.app.userInterface
        self.home = home_dir()
        self.config = _read_json(os.path.join(self.home, "config.json")) or {}
        self.transaction = None
        self._handlers = []
        self._event = None
        self._definition = None
        self.server = None
        self.sessions = Sessions(self.app)
        self.started = time.time()

        import _mahito  # the native engine, from the add-in's lib folder

        self.engine = _mahito
        self.spec = json.loads(_mahito.spec())
        self.definitions = {definition["name"]: definition for definition in self.spec["commands"]}
        self.capabilities = list(self.spec["capabilities"])
        missing = sorted(set(self.definitions) - set(commands.HANDLERS))
        if missing:
            raise RuntimeError("the engine defines commands this add-in has no code for: " + ", ".join(missing))
        self.namespaces = {"core": adsk.core, "fusion": adsk.fusion}
        if _cam is not None:
            self.namespaces["cam"] = _cam

    # -- lifecycle -------------------------------------------------------------------------

    def start(self):
        try:
            self.app.unregisterCustomEvent(EVENT_ID)  # left behind by a copy of us that did not stop
        except Exception:  # noqa: BLE001
            pass
        self._event = self.app.registerCustomEvent(EVENT_ID)
        handler = _JobHandler(self)
        self._event.add(handler)
        self.keep(handler)

        definitions = self.ui.commandDefinitions
        stale = definitions.itemById(COMMAND_ID)
        if stale:
            stale.deleteMe()
        self._definition = definitions.addButtonDefinition(COMMAND_ID, "Mahito", "Runs a Mahito script as one undo step.")
        created = _CommandCreated(self)
        self._definition.commandCreated.add(created)
        self.keep(created)

        self.server = Server(
            home=self.home,
            protocol=self.spec["protocol"],
            commands=self.definitions,
            wake=lambda: self.app.fireCustomEvent(EVENT_ID, ""),
            fallback=self._answer_without_fusion,
            bind=str(self.config.get("bind", "127.0.0.1")),
            port=int(self.config.get("port", 0)),
            info={"fusion": self.app.version, "addin": self.spec["version"]},
            log=self.log,
            token=self.config.get("token") or None,
        )
        self.server.start()
        try:
            os.remove(os.path.join(self.home, "addin-error.txt"))
        except OSError:
            pass
        self.log(f"started on {self.server.bind}:{self.server.port}, Fusion {self.app.version}")

    def stop(self):
        if self.server is not None:
            self.server.stop()
            self.server = None
        try:
            if self._event is not None:
                self.app.unregisterCustomEvent(EVENT_ID)
        except Exception:  # noqa: BLE001
            pass
        try:
            if self._definition is not None and self._definition.isValid:
                self._definition.deleteMe()
        except Exception:  # noqa: BLE001
            pass
        self._handlers.clear()
        self.log("stopped")

    def keep(self, handler):
        """Fusion holds event handlers weakly: one nobody references stops being called."""
        self._handlers.append(handler)
        if len(self._handlers) > 64:
            del self._handlers[2:-16]  # the event and command-created handlers stay

    def log(self, line):
        try:
            path = os.path.join(self.home, "addin.log")
            if os.path.exists(path) and os.path.getsize(path) > 2 * 1024 * 1024:
                os.replace(path, path + ".1")
            with open(path, "a", encoding="utf-8") as out:
                out.write(time.strftime("%Y-%m-%d %H:%M:%S ") + line + "\n")
        except OSError:
            pass

    # -- running jobs ----------------------------------------------------------------------

    def tick(self):
        """Runs the waiting job, if any. Called on the main thread by the custom event."""
        server = self.server
        if server is None:
            return
        job = server.take()
        if job is None:
            return
        try:
            response = success(self.execute(job))
        except MahitoError as error:
            response = failure(error)
        except BaseException:  # noqa: BLE001 - a bug must reach the caller, not Fusion's event loop
            response = failure(MahitoError("INTERNAL", "Mahito hit a bug running this command.",
                                           details={"traceback": traceback.format_exc()}))
        server.finish(job, response)

    def execute(self, job):
        definition = self.definitions[job.cmd]
        context = commands.Context(self, job)
        params = commands.check_params(definition, job.params)
        if definition["mutating"] and not job.force:
            active = self.ui.activeCommand
            if active not in IDLE_COMMANDS and active != COMMAND_ID:
                raise MahitoError(
                    "USER_BUSY", f"The person at the keyboard is in the middle of a Fusion command ({active}).",
                    hint="Retry later. --force runs anyway and ends their command.", retryable=True,
                    details={"command": active})
        return commands.HANDLERS[job.cmd](context, params)

    def transact(self, work, discard="Mahito: nothing was changed."):
        """Runs `work()` inside one Fusion command and returns its value.

        `work` returns `(value, keep)`. With `keep` false, or if `work` raises, Fusion restores
        the design to what it was before; `discard` is the note Fusion shows for that.
        """
        if self.transaction is not None:
            raise MahitoError("INTERNAL", "A transaction is already open.")
        transaction = {"work": work, "discard": discard}
        self.transaction = transaction
        refusal = None
        try:
            # `Commands.Start` runs the command to its end before returning. The documented
            # `CommandDefinition.execute()` only queues it, for a second or more.
            self.app.executeTextCommand("Commands.Start " + COMMAND_ID)
        except RuntimeError as error:
            refusal = error  # also how a discarded command reports back
        finally:
            self.transaction = None
        if "error" in transaction:
            raise transaction["error"]
        if "value" not in transaction:
            raise MahitoError("FUSION_ERROR", f"Fusion did not run the command: {refusal or 'it gave no reason'}",
                              hint="Fusion may be in a state that does not take commands (a dialog, another workspace).",
                              retryable=True)
        return transaction["value"]

    def _answer_without_fusion(self, cmd, reason):
        """`status` for when the main thread is busy or not answering: what is known off it."""
        if cmd != "status":
            return None
        out = commands.status_base(self)
        out["responsive"] = False
        out["reason"] = ("Fusion is running another Mahito command." if reason == "busy"
                         else "Fusion's main thread is not answering: a dialog is open or it is computing.")
        return out


def _read_json(path):
    try:
        with open(path, encoding="utf-8") as source:
            return json.load(source)
    except (OSError, ValueError):
        return None
