"""What Mahito does inside Fusion that only Python can: events, commands and documents.

A request reaches Fusion's main thread through a custom event. One that changes the design runs
inside a single Fusion command, which is what makes a script one step to undo and lets a failed
one roll back. Requests are taken in, and scripts run, by the native module `_mahito`.
"""

import json
import os
import secrets
import traceback

import _mahito
import adsk.core
import adsk.fusion

try:
    import adsk.cam
except Exception:  # a Fusion without the Manufacture workspace
    pass

EVENT = "MahitoWake"
COMMAND = "MahitoStep"
#: What `ui.activeCommand` says when the person is not in the middle of anything.
IDLE = ("SelectCommand", COMMAND, "", None)
#: Mahito's own scripts that need no open document: they look at the API, or open one.
ALONE = ("describe", "restore")
UNITS = {"mm": "Millimeter", "cm": "Centimeter", "m": "Meter", "in": "Inch", "ft": "Foot"}


class Refused(Exception):
    """A request that cannot be done, with a code the caller can act on."""

    def __init__(self, code, message, hint=None, **details):
        super().__init__(message)
        self.error = {"code": code, "message": message}
        if hint:
            self.error["hint"] = hint
        if details:
            self.error["details"] = details


def each(collection):
    """The items of one of Fusion's collections that are there: some hold holes."""
    if collection is None:
        return []
    return [item for item in (collection.item(i) for i in range(collection.count)) if item is not None]


def ask(target, name, default=None):
    """A property that may not apply: Fusion raises for what the document in front does not have."""
    try:
        value = getattr(target, name)
    except Exception:
        return default
    return default if value is None else value


def product(document, kind):
    try:
        return document.products.itemByProductType(kind)
    except Exception:  # how Fusion says that the document has none
        return None


class Handler:
    """Makes an event handler of a function. Each of Fusion's events wants a class of its own."""

    def __new__(cls, base, function):
        made = type("MahitoHandler", (base,), {"notify": lambda self, args: function(args)})
        return made()


class Addin:
    def __init__(self):
        self.app = adsk.core.Application.get()
        self.ui = self.app.userInterface
        self.modules = {name: getattr(adsk, name) for name in ("core", "fusion", "cam") if hasattr(adsk, name)}
        self.sessions = {}  # name -> document
        self.step = None  # what the running command has to do
        self.handlers = []  # Fusion does not keep handlers alive
        self.event = self.definition = self.server = None

    # -- starting and stopping --------------------------------------------------------------------

    def start(self):
        home = os.environ.get("MAHITO_HOME") or os.path.join(os.path.expanduser("~"), ".mahito")
        try:
            self.app.unregisterCustomEvent(EVENT)  # left by a copy of this that did not stop
        except Exception:
            pass
        self.event = self.app.registerCustomEvent(EVENT)
        self.listen(self.event, adsk.core.CustomEventHandler, lambda args: self.tick())

        definitions = self.ui.commandDefinitions
        stale = definitions.itemById(COMMAND)
        if stale:
            stale.deleteMe()
        self.definition = definitions.addButtonDefinition(COMMAND, "Mahito", "One step of Mahito's.")
        self.listen(self.definition.commandCreated, adsk.core.CommandCreatedEventHandler, self.command_created)

        wake = lambda: self.app.fireCustomEvent(EVENT, "")  # noqa: E731
        self.server = _mahito.Server(home, secrets.token_urlsafe(32), self.app.version, wake)
        try:
            os.remove(os.path.join(home, "addin-error.txt"))
        except OSError:
            pass

    def stop(self):
        if self.server is not None:
            self.server.stop()
        try:
            self.app.unregisterCustomEvent(EVENT)
            if self.definition is not None and self.definition.isValid:
                self.definition.deleteMe()
        except Exception:
            pass
        self.handlers.clear()

    def listen(self, event, base, function):
        handler = Handler(base, function)
        event.add(handler)
        self.handlers.append(handler)
        return handler

    # -- one request at a time ----------------------------------------------------------------------

    def tick(self):
        """Does what waits, if anything does. Fusion calls this on its main thread."""
        taken = self.server.take() if self.server is not None else None
        if taken is None:
            return
        number, text = taken
        try:
            answer = self.answer(json.loads(text), text)
            self.server.finish(number, True, answer if isinstance(answer, str) else json.dumps(answer))
        except Refused as refused:
            self.server.finish(number, False, json.dumps(refused.error))
        except BaseException:  # a mistake of ours has to reach the caller, not Fusion's event loop
            error = {"code": "INTERNAL", "message": "Mahito made a mistake.", "details": {"traceback": traceback.format_exc()}}
            self.server.finish(number, False, json.dumps(error))

    def answer(self, request, text):
        """The result of a request, as plain data or as the JSON text of a script's outcome."""
        command, params = request["cmd"], request.get("params") or {}
        if command == "status":
            return self.status()
        if command == "run":
            mode = "probe" if params.get("probe") else "edit" if params.get("atomic", True) else "direct"
            return self.script(request, text, mode)
        if command == "builtin":
            mode = _mahito.builtin_mode(str(params.get("name")))
            if mode is None:
                raise Refused("UNKNOWN_COMMAND", f"There is no built-in script {params.get('name')!r}.")
            return self.script(request, text, mode)
        if command in ("undo", "redo"):
            return self.undo(request, "UndoCommand" if command == "undo" else "RedoCommand", int(params.get("steps", 1)))
        if command == "session.new":
            return self.session_new(request, params)
        if command == "session.attach":
            return self.session_attach(params)
        if command == "session.close":
            if self.sessions.pop(params["name"], None) is None:
                raise self.no_session(params["name"])
            return {"closed": params["name"]}
        raise Refused("UNKNOWN_COMMAND", f"There is no command {command!r}.")

    def check_idle(self, request):
        active = ask(self.ui, "activeCommand", "")
        if active not in IDLE and not request.get("force"):
            raise Refused("USER_BUSY", f"The person at the keyboard is in the middle of a command of Fusion's ({active}).",
                          "Try again later. With --force it runs anyway, which ends their command.", command=active)

    # -- scripts ------------------------------------------------------------------------------------

    def script(self, request, text, mode):
        session = request.get("session")
        alone = request["cmd"] == "builtin" and request["params"]["name"] in ALONE
        document = self.app.activeDocument if alone else self.document(session)
        name = document.name if document else None  # now, because a script may close its document
        if mode != "read":
            self.check_idle(request)
        before = each(self.app.documents)

        def work():
            return _mahito.run(text, self.objects(document), self.modules, name)

        ok, why, outcome = work() if mode in ("read", "direct") else self.transact(work, keep=mode == "edit")
        now = self.app.activeDocument
        if ok and mode == "direct" and session and now is not None and now not in before:
            self.sessions[session] = now  # a script that opens a document takes its session along
        return outcome

    def objects(self, document):
        """What a script starts from."""
        design = adsk.fusion.Design.cast(product(document, "DesignProductType"))
        return {
            "app": self.app,
            "ui": self.ui,
            "doc": document,
            "design": design,
            "root": design.rootComponent if design else None,
            "cam": product(document, "CAMProductType"),
        }

    def command_created(self, args):
        del self.handlers[2:]  # those of commands that are over
        self.listen(args.command.execute, adsk.core.CommandEventHandler, self.command_execute)

    def command_execute(self, args):
        step = self.step
        if step is None:
            return  # started by something else than `transact`
        note = "Mahito tried something and kept nothing."
        keep = False
        try:
            step["result"] = step["work"]()
            ok, why, _ = step["result"]
            keep = ok and step["keep"]
            if not ok:
                note = "Mahito took a script back: " + why[:200]
        except BaseException as error:  # anything that escapes here would take the command down
            step["error"] = error
        if not keep:
            args.executeFailed = True  # which makes Fusion put the design back as it was
            args.executeFailedMessage = note

    def transact(self, work, keep):
        """Runs `work` inside one command of Fusion's. Its changes stay if it went well and
        `keep` says so."""
        step = self.step = {"work": work, "keep": keep}
        refusal = "it gave no reason"
        try:
            # This runs the command to its end. The documented `CommandDefinition.execute` only
            # queues it, for a second or more.
            self.app.executeTextCommand("Commands.Start " + COMMAND)
        except RuntimeError as error:
            refusal = error  # also how a command that was taken back reports
        finally:
            self.step = None
        if "error" in step:
            raise step["error"]
        if "result" not in step:
            raise Refused("FUSION_ERROR", f"Fusion did not run the command: {refusal}.",
                          "It may be in a state that takes no commands, such as an open dialog.")
        return step["result"]

    def undo(self, request, command, steps):
        document = self.document(request.get("session"))
        self.check_idle(request)

        def look(name, **params):
            asked = json.dumps({"cmd": "builtin", "params": {"name": name, "params": params}})
            return json.loads(_mahito.run(asked, self.objects(document), self.modules, document.name)[2]).get("result")

        before = look("digest")
        done = 0
        for _ in range(max(1, steps)):
            try:
                self.app.executeTextCommand("Commands.Start " + command)
            except RuntimeError:
                break  # nothing left
            done += 1
        # The design is asked for again: after an undo it may be another object than it was.
        return {"steps": done, **look("changes", before=before), "document": document.name}

    # -- documents ----------------------------------------------------------------------------------

    def no_session(self, name):
        known = ", ".join(sorted(self.sessions)) or "none"
        return Refused("NO_DOCUMENT", f"There is no session {name!r}.",
                       f"`ma fusion session new` or `attach` makes one. There are: {known}.")

    def document(self, session):
        """The document of a session, in front. Without a session, the one that is in front."""
        if not session:
            document = self.app.activeDocument
            if document is None:
                raise Refused("NO_DOCUMENT", "No document is open in Fusion.",
                              "Open one, or `ma fusion session new <name>` for an empty design.")
            return document
        if session not in self.sessions:
            raise self.no_session(session)
        document = self.sessions[session]
        if not document.isValid:
            raise Refused("NO_DOCUMENT", f"The document of session {session!r} was closed.",
                          f"`ma fusion session attach {session}` gives it an open one.")
        if not document.isActive:
            document.activate()
        return document

    def session_new(self, request, params):
        self.check_idle(request)
        document = self.app.documents.add(adsk.core.DocumentTypes.FusionDesignDocumentType)
        units = params.get("units")
        if units:
            if units not in UNITS:
                raise Refused("BAD_PARAMS", f"There is no unit {units!r}.", "There are: " + ", ".join(UNITS) + ".")
            design = adsk.fusion.Design.cast(product(document, "DesignProductType"))
            design.fusionUnitsManager.distanceDisplayUnits = getattr(adsk.fusion.DistanceUnits, UNITS[units] + "DistanceUnits")
        self.sessions[params["name"]] = document
        return {"session": params["name"], "document": document.name}

    def session_attach(self, params):
        wanted, documents = params.get("document"), each(self.app.documents)
        if wanted is None:
            document = self.document(None)
        else:
            listed = ", ".join(f"#{i} {d.name!r}" for i, d in enumerate(documents, start=1)) or "none"
            found = [d for i, d in enumerate(documents, start=1) if wanted in (d.name, f"#{i}")]
            if len(found) != 1:
                many = f"{len(found)} open documents are" if found else "No open document is"
                raise Refused("NO_DOCUMENT", f"{many} {wanted!r}.", f"Name one, or its place as in '#2'. There are: {listed}.")
            document = found[0]
        self.sessions[params["name"]] = document
        return {"session": params["name"], "document": document.name}

    def status(self):
        active = self.app.activeDocument
        names = {}
        for name, document in self.sessions.items():
            names.setdefault(name, document if document.isValid else None)
        command = ask(self.ui, "activeCommand", "")
        return {
            "documents": [{
                "index": index,
                "name": document.name,
                "in_front": active is not None and document == active,
                "saved": bool(document.isSaved),
                "modified": bool(document.isModified),
                "design": product(document, "DesignProductType") is not None,
                "sessions": [name for name, held in names.items() if held is not None and held == document],
            } for index, document in enumerate(each(self.app.documents), start=1)],
            "closed_sessions": [name for name, held in names.items() if held is None],
            "user_command": None if command in IDLE else command,
            "workspace": ask(ask(self.ui, "activeWorkspace"), "name"),
        }
