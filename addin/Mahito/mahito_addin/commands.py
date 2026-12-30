"""Mahito's commands, as they run inside Fusion.

Each handler takes a `Context` and the command's checked parameters and returns plain data. The
definitions (names, parameters, help) come from the engine module, which was built from the same
list as the command line: `HANDLERS` only supplies the code.
"""

import base64
import difflib
import json
import os
import time

import adsk.core
import adsk.fusion

from . import cam as cam_module
from . import describe as describe_module
from . import report as report_module
from .errors import MahitoError
from .sessions import DEFAULT

VIEWS = {
    "iso": "IsoTopRightViewOrientation",
    "front": "FrontViewOrientation",
    "back": "BackViewOrientation",
    "left": "LeftViewOrientation",
    "right": "RightViewOrientation",
    "top": "TopViewOrientation",
    "bottom": "BottomViewOrientation",
}

_TYPES = {
    "string": (str,),
    "integer": (int,),
    "number": (int, float),
    "boolean": (bool,),
    "array": (list,),
}


def check_params(definition, params):
    """The parameters as the handler gets them: known names, right types, required ones present."""
    schema = definition["params"]
    properties = schema["properties"]
    positional = definition.get("positional")
    if not isinstance(params, dict):
        # From a script, `ma.inspect("bodies")` is short for `ma.inspect({what: "bodies"})`.
        if positional is None or params is None:
            params = {}
        else:
            params = {positional: params}
    out = {}
    for name, value in params.items():
        expected = properties.get(name)
        if expected is None:
            near = difflib.get_close_matches(name, list(properties), n=1)
            hint = f"Did you mean {near[0]!r}? " if near else ""
            known = ", ".join(properties) or "none"
            raise MahitoError("BAD_PARAMS", f"{definition['name']} has no parameter {name!r}.",
                              hint=f"{hint}It takes: {known}.")
        if value is None:
            continue
        kind = expected.get("type")
        if kind == "array" and isinstance(value, str):
            value = [part.strip() for part in value.split(",") if part.strip()]
        if kind == "number" and isinstance(value, int) and not isinstance(value, bool):
            value = float(value)
        if kind in _TYPES and (not isinstance(value, _TYPES[kind]) or (kind != "boolean" and isinstance(value, bool))):
            raise MahitoError("BAD_PARAMS", f"{definition['name']}: {name} must be a {kind}, not {type(value).__name__}.")
        choices = expected.get("enum") or expected.get("items", {}).get("enum")
        if choices:
            for item in value if isinstance(value, list) else [value]:
                if item not in choices:
                    raise MahitoError("BAD_PARAMS", f"{definition['name']}: {name} cannot be {item!r}.",
                                      hint="One of: " + ", ".join(choices) + ".")
        out[name] = value
    for name in schema.get("required", []):
        if name not in out:
            raise MahitoError("BAD_PARAMS", f"{definition['name']} needs {name}.", hint=properties[name].get("description"))
    return out


product = report_module.product


class Context:
    """What a command has to work with: Fusion, the session's document, and what it may touch."""

    def __init__(self, host, job):
        self.host = host
        self.app = host.app
        self.ui = host.ui
        self.session = job.session or DEFAULT
        self.project = job.project or None
        unknown = [cap for cap in job.allow if cap not in host.capabilities]
        if unknown:
            raise MahitoError("BAD_PARAMS", f"There is no capability {unknown[0]!r}.",
                              hint="The capabilities are: " + ", ".join(host.capabilities) + ".")
        ceiling = host.config.get("allow_ceiling")
        if ceiling is not None:
            over = [cap for cap in job.allow if cap not in ceiling]
            if over:
                raise MahitoError("DENIED", f"This Fusion does not hand out the {over[0]!r} capability.",
                                  hint="Its owner capped it with allow_ceiling in ~/.mahito/config.json.")
        self.allow = list(job.allow)
        self._document = None

    @property
    def document(self):
        if self._document is None or not self._document.isValid:
            self._document = self.host.sessions.document(self.session)
        return self._document

    @property
    def design(self):
        design = self.design_or_none
        if design is None:
            raise MahitoError("NO_DESIGN", f"{self.document.name!r} has no design to work on.",
                              hint="Bring a design document to the front, or `ma session new <name>`.")
        return design

    @property
    def design_or_none(self):
        return adsk.fusion.Design.cast(product(self.document, "DesignProductType"))

    def roots(self):
        """The globals a script starts from."""
        document = self.document
        design = self.design_or_none
        return {
            "app": self.app,
            "ui": self.ui,
            "doc": document,
            "design": design,
            "root": design.rootComponent if design else None,
            "cam": product(document, "CAMProductType"),
        }

    def confine(self, given):
        """A file path a command was given, kept inside the project folder unless `fs` is granted."""
        if self.project is None:
            if "fs" in self.allow and os.path.isabs(given):
                return os.path.normpath(given)
            raise MahitoError("OUTSIDE_PROJECT", f"There is no project folder to put {given!r} in.",
                              hint="Run `ma` from the project's folder, or pass --project.")
        full = os.path.normpath(os.path.join(self.project, os.path.expanduser(given)))
        if "fs" in self.allow:
            return full
        project = os.path.realpath(self.project)
        # realpath follows the links of the part that exists, so a link out of the folder shows.
        if os.path.commonpath([os.path.realpath(full), project]) != project:
            raise MahitoError("OUTSIDE_PROJECT", f"{given!r} is outside the project folder ({self.project}).",
                              hint="Use a path inside it. Only the person running Mahito can lift this, with --allow fs.")
        return full

    def script_command(self, name, params):
        """Runs a command for a script (`ma.inspect(...)`). The engine only passes on the names
        it was told a script may use."""
        definition = self.host.definitions[name]
        return HANDLERS[name](self, check_params(definition, params))


# -- status and sessions -------------------------------------------------------------------


def status_base(host):
    """What is known without asking Fusion's main thread."""
    return {
        "mahito": host.spec["version"],
        "protocol": host.spec["protocol"],
        "fusion": host.server.info.get("fusion") if host.server else None,
        "responsive": True,
        "busy": host.server.busy() if host.server else None,
        "uptime_s": round(time.time() - host.started),
    }


def status(ctx, params):
    out = status_base(ctx.host)
    out["busy"] = None  # the only command running is this one
    app = ctx.app
    active = app.activeDocument
    documents = []
    for index, document in enumerate(report_module.each(app.documents), start=1):
        documents.append({
            "index": index,  # `session attach --document '#2'` picks by it when names repeat
            "name": document.name,
            "in_front": bool(active is not None and document == active),
            "saved": bool(document.isSaved),
            "modified": bool(document.isModified),
            "design": product(document, "DesignProductType") is not None,
        })
    out["documents"] = documents
    out["sessions"] = ctx.host.sessions.listing()
    # With no document open Fusion raises for what belongs to one: status still has to answer.
    command = report_module._get(ctx.ui, "activeCommand", "")
    out["user_command"] = None if command in ("SelectCommand", "") else command
    out["workspace"] = report_module._get(report_module._get(ctx.ui, "activeWorkspace"), "name")
    out["capabilities"] = {"available": ctx.host.capabilities, "ceiling": ctx.host.config.get("allow_ceiling")}
    out["listening"] = f"{ctx.host.server.bind}:{ctx.host.server.port}"
    return out


def session_list(ctx, params):
    return {"sessions": ctx.host.sessions.listing()}


def session_new(ctx, params):
    name = params["name"]
    document = ctx.app.documents.add(adsk.core.DocumentTypes.FusionDesignDocumentType)
    units = params.get("units")
    if units:
        design = adsk.fusion.Design.cast(product(document, "DesignProductType"))
        wanted = {"mm": "MillimeterDistanceUnits", "cm": "CentimeterDistanceUnits", "m": "MeterDistanceUnits",
                  "in": "InchDistanceUnits", "ft": "FootDistanceUnits"}[units]
        design.fusionUnitsManager.distanceDisplayUnits = getattr(adsk.fusion.DistanceUnits, wanted)
    ctx.host.sessions.pin(name, document)
    return {"session": name, "document": document.name}


def session_attach(ctx, params):
    name = params["name"]
    wanted = params.get("document")
    if wanted is None:
        document = ctx.app.activeDocument
        if document is None:
            raise MahitoError("NO_DOCUMENT", "No document is open in Fusion.")
    else:
        documents = list(report_module.each(ctx.app.documents))
        listed = ", ".join(f"#{index} {document.name!r}" for index, document in enumerate(documents, start=1)) or "none"
        if wanted.startswith("#") and wanted[1:].isdigit():
            matches = documents[int(wanted[1:]) - 1:int(wanted[1:])] if int(wanted[1:]) >= 1 else []
        else:
            matches = [document for document in documents if document.name == wanted]
        if not matches:
            raise MahitoError("NO_DOCUMENT", f"No open document is {wanted!r}.", hint=f"Open documents: {listed}.")
        if len(matches) > 1:
            raise MahitoError("BAD_PARAMS", f"{len(matches)} open documents are named {wanted!r}.",
                              hint=f"Pick one by its position, as in --document '#2'. Open documents: {listed}.")
        document = matches[0]
    ctx.host.sessions.pin(name, document)
    return {"session": name, "document": document.name}


def session_close(ctx, params):
    ctx.host.sessions.forget(params["name"])
    return {"closed": params["name"]}


# -- scripts -------------------------------------------------------------------------------


def run(ctx, params):
    probe = bool(params.get("probe"))
    atomic = params.get("atomic", True)
    if probe and not atomic:
        raise MahitoError("BAD_PARAMS", "A probe run discards its changes, which only an atomic run can do.")
    host = ctx.host
    roots = ctx.roots()
    design = roots["design"]
    document_name = roots["doc"].name
    options = json.dumps({
        "allow": ctx.allow,
        "project": ctx.project,
        "params": params.get("params") if params.get("params") is not None else {},  # `ma.params.x` never throws
        "commands": [name for name, definition in host.definitions.items() if definition["in_script"]],
        "limits": {"timeout_ms": params.get("timeout_ms", 120000)},
    })
    before = report_module.digest(design)

    def work():
        outcome = json.loads(host.engine.run(params["code"], roots, host.namespaces, options, ctx.script_command))
        # Read while the script's changes are still there: a probe run is about to lose them.
        outcome["changed"] = report_module.changes(before, report_module.digest(design))
        outcome["issues"] = report_module.issues(design)
        keep = outcome["ok"] and not probe
        if host.transaction is not None and not keep:
            host.transaction["discard"] = ("Mahito tried a script and kept nothing." if outcome["ok"] else
                                           "Mahito rolled a script back: " + _first_line(outcome["error"]["message"]))
        return outcome, keep

    if atomic:
        outcome = host.transact(work)
    else:
        outcome, _ = work()

    if not outcome["ok"]:
        error = outcome["error"]
        details = {key: error[key] for key in ("line", "column", "member", "capability", "kind", "suggestions") if key in error}
        details["rolled_back"] = bool(atomic)
        for key in ("logs", "first_error", "stats"):
            if outcome.get(key):
                details[key] = outcome[key]
        hint = error.get("hint")
        if not atomic:
            hint = ((hint + " ") if hint else "") + "The run was not atomic: what it changed before failing is still in the design."
        raise MahitoError(error["code"], _clean_message(error["message"]), hint=hint, details=details)

    # The name from before the run: with the right capability a script can close its document.
    result = {"result": outcome.get("result"), "logs": outcome["logs"], "document": document_name}
    if probe:
        result["probe"] = True
        result["would_change"] = outcome["changed"]
    else:
        result["changed"] = outcome["changed"]
    result["issues"] = outcome["issues"]
    for key in ("first_error", "truncated"):
        if outcome.get(key):
            result[key] = outcome[key]
    result["stats"] = outcome["stats"]
    if params.get("preview") and not probe and roots["doc"].isValid:
        result["preview"] = capture(ctx, {"view": params.get("view", "iso"), "inline": params.get("inline")})
    return result


def _first_line(text):
    line = _clean_message(text).splitlines()[0] if text else ""
    return line if len(line) <= 160 else line[:157] + "..."


def _clean_message(text):
    """The engine's message without the JavaScript error prefix and stack lines."""
    lines = [line for line in str(text).splitlines() if not line.lstrip().startswith("at ")]
    message = "\n".join(lines).strip()
    return message[len("Error: "):] if message.startswith("Error: ") else message


def undo(ctx, params):
    steps = params.get("steps", 1)
    if steps < 1:
        raise MahitoError("BAD_PARAMS", "steps must be at least 1.")
    design = ctx.design_or_none
    before = report_module.digest(design)
    done = 0
    for _ in range(steps):
        try:
            ctx.app.executeTextCommand("Commands.Start UndoCommand")
        except RuntimeError:
            break
        done += 1
    # Asked for again: after an undo the design may not be the object it was.
    return {"undone": done, "changed": report_module.changes(before, report_module.digest(ctx.design_or_none)),
            "document": ctx.document.name}


# -- looking --------------------------------------------------------------------------------


def inspect(ctx, params):
    return report_module.report(ctx, params)


def describe(ctx, params):
    return describe_module.describe(ctx.host.namespaces, params["target"], params.get("limit", 40))


def preview(ctx, params):
    return capture(ctx, params)


def capture(ctx, params):
    document = ctx.document  # brings the session's document to the front
    viewport = ctx.app.activeViewport
    if viewport is None:
        raise MahitoError("FUSION_ERROR", "Fusion has no viewport to capture.", retryable=True)
    view = params.get("view", "iso")
    width = params.get("width", 1280)
    height = params.get("height", 960)
    if not (16 <= width <= 8192 and 16 <= height <= 8192):
        raise MahitoError("BAD_PARAMS", "A preview is between 16 and 8192 pixels on each side.")
    out = params.get("out")
    if out:
        path = ctx.confine(out if os.path.splitext(out)[1] else out + ".png")
    else:
        folder = os.path.join(ctx.project, ".mahito", "previews") if ctx.project else os.path.join(ctx.host.home, "previews")
        stamp = time.strftime("%Y%m%d-%H%M%S") + f"-{int(time.time() * 1000) % 1000:03d}"
        path = os.path.join(folder, f"{ctx.session}-{view}-{stamp}.png")
    os.makedirs(os.path.dirname(path), exist_ok=True)

    restore = None
    if view != "current":
        restore = viewport.camera
        camera = viewport.camera
        camera.isSmoothTransition = False
        camera.viewOrientation = getattr(adsk.core.ViewOrientations, VIEWS[view])
        camera.isFitView = bool(params.get("fit", True))
        viewport.camera = camera
    elif params.get("fit"):
        viewport.fit()
    try:
        viewport.refresh()
        if not viewport.saveAsImageFile(path, width, height) or not os.path.exists(path):
            raise MahitoError("FUSION_ERROR", f"Fusion did not write the picture to {path}.", retryable=True)
    finally:
        if restore is not None:
            restore.isSmoothTransition = False
            viewport.camera = restore
    result = {"path": path, "view": view, "width": width, "height": height, "bytes": os.path.getsize(path),
              "document": document.name}
    if params.get("inline"):
        with open(path, "rb") as source:
            result["image_base64"] = base64.b64encode(source.read()).decode("ascii")
    return result


_EXPORTERS = {
    # format: (method on ExportManager, takes the geometry before the file name)
    "f3d": ("createFusionArchiveExportOptions", False),
    "step": ("createSTEPExportOptions", False),
    "iges": ("createIGESExportOptions", False),
    "sat": ("createSATExportOptions", False),
    "smt": ("createSMTExportOptions", False),
    "stl": ("createSTLExportOptions", True),
    "3mf": ("createC3MFExportOptions", True),
    "obj": ("createOBJExportOptions", True),
    "usdz": ("createUSDExportOptions", False),
}
_EXTENSIONS = {"stp": "step", "igs": "iges"}


def export(ctx, params):
    design = ctx.design
    out = params["out"]
    extension = os.path.splitext(out)[1].lstrip(".").lower()
    kind = params.get("format") or _EXTENSIONS.get(extension, extension)
    if kind not in _EXPORTERS:
        raise MahitoError("BAD_PARAMS", f"Cannot tell the format of {out!r}.",
                          hint="Name it with --format, one of: " + ", ".join(_EXPORTERS) + ".")
    path = ctx.confine(out if extension else f"{out}.{kind}")
    component = design.rootComponent
    wanted = params.get("component")
    if wanted:
        component = next((c for c in report_module.each(design.allComponents) if c.name == wanted), None)
        if component is None:
            names = [c.name for c in report_module.each(design.allComponents)]
            raise MahitoError("BAD_PARAMS", f"The design has no component named {wanted!r}.",
                              hint="Its components: " + ", ".join(repr(n) for n in names[:30]) + ".")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    manager = design.exportManager
    method, geometry_first = _EXPORTERS[kind]
    maker = getattr(manager, method, None)
    if maker is None:
        raise MahitoError("FUSION_ERROR", f"This Fusion cannot export {kind}.")
    options = maker(component, path) if geometry_first else maker(path, component)
    if hasattr(options, "sendToPrintUtility"):
        options.sendToPrintUtility = False  # write the file; never hand it to a print program
    if not manager.execute(options) or not os.path.exists(path):
        raise MahitoError("FUSION_ERROR", f"Fusion did not write {path}.")
    return {"path": path, "format": kind, "bytes": os.path.getsize(path), "component": component.name,
            "document": ctx.document.name}


# -- snapshots ------------------------------------------------------------------------------


def _snapshot_folder(ctx):
    base = os.path.join(ctx.project, ".mahito") if ctx.project else ctx.host.home
    return os.path.join(base, "snapshots")


def _snapshot_index(folder):
    try:
        with open(os.path.join(folder, "index.json"), encoding="utf-8") as source:
            entries = json.load(source)
    except (OSError, ValueError):
        return []
    # A snapshot whose file was deleted by hand is gone.
    return [entry for entry in entries if os.path.exists(os.path.join(folder, entry["file"]))]


def snapshot_save(ctx, params):
    design = ctx.design
    folder = _snapshot_folder(ctx)
    os.makedirs(folder, exist_ok=True)
    name = params.get("name") or ""
    slug = "".join(c if c.isalnum() or c in "-_" else "-" for c in name).strip("-")[:40]
    stamp = time.strftime("%Y%m%d-%H%M%S")
    entries = _snapshot_index(folder)
    identity = f"{stamp}-{slug}" if slug else stamp
    taken = {entry["id"] for entry in entries}
    suffix = 1
    while identity in taken:  # two in one second
        suffix += 1
        identity = f"{stamp}-{suffix}" + (f"-{slug}" if slug else "")
    path = os.path.join(folder, identity + ".f3d")
    manager = design.exportManager
    if not manager.execute(manager.createFusionArchiveExportOptions(path, design.rootComponent)) or not os.path.exists(path):
        raise MahitoError("FUSION_ERROR", f"Fusion did not write the snapshot to {path}.")
    counts = {key: value for key, value in (report_module.digest(design) or {}).items() if not key.startswith("_")}
    entry = {"id": identity, "name": name or None, "note": params.get("note"), "file": identity + ".f3d",
             "document": ctx.document.name, "session": ctx.session, "taken": time.strftime("%Y-%m-%d %H:%M:%S"),
             "bytes": os.path.getsize(path), "counts": counts}
    entries.append(entry)
    scratch = os.path.join(folder, "index.json.new")
    with open(scratch, "w", encoding="utf-8") as out:
        json.dump(entries, out, indent=1)
    os.replace(scratch, os.path.join(folder, "index.json"))
    return dict(entry, path=path)


def snapshot_list(ctx, params):
    folder = _snapshot_folder(ctx)
    entries = _snapshot_index(folder)
    return {"folder": folder, "snapshots": list(reversed(entries))}


def snapshot_restore(ctx, params):
    folder = _snapshot_folder(ctx)
    entries = _snapshot_index(folder)
    wanted = params["name"]
    if wanted == "latest":
        matches = entries[-1:]
    else:
        matches = [entry for entry in entries if entry["id"] == wanted] or [entry for entry in entries if entry["name"] == wanted]
    if not matches:
        known = ", ".join(entry["name"] or entry["id"] for entry in reversed(entries[-12:])) or "none yet"
        raise MahitoError("BAD_PARAMS", f"There is no snapshot {wanted!r}.", hint=f"Snapshots here: {known}.")
    entry = matches[-1]  # the newest of that name
    path = os.path.join(folder, entry["file"])
    manager = ctx.app.importManager
    document = manager.importToNewDocument(manager.createFusionArchiveImportOptions(path))
    if document is None:
        raise MahitoError("FUSION_ERROR", f"Fusion could not open the snapshot {path}.")
    if ctx.session != DEFAULT:
        ctx.host.sessions.pin(ctx.session, document)
    return {"restored": entry["id"], "name": entry["name"], "taken": entry["taken"], "document": document.name,
            "session": ctx.session, "note": "opened as a new, unsaved document; the one it was taken from is untouched"}


HANDLERS = {
    "status": status,
    "run": run,
    "inspect": inspect,
    "preview": preview,
    "describe": describe,
    "export": export,
    "undo": undo,
    "snapshot.save": snapshot_save,
    "snapshot.list": snapshot_list,
    "snapshot.restore": snapshot_restore,
    "cam.enable": cam_module.enable,
    "cam.generate": cam_module.generate,
    "cam.posts": cam_module.posts,
    "cam.post": cam_module.post,
    "session.list": session_list,
    "session.new": session_new,
    "session.attach": session_attach,
    "session.close": session_close,
}
