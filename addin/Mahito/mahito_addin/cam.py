"""Manufacturing: the CAM side of a document.

Scripts build setups and operations through `cam`, inside the same undo step as any other
script. What a script cannot do lives here: bringing the CAM data into being, waiting for
toolpaths to compute, and posting NC code into the project folder.
"""

import os
import time

import adsk
import adsk.core

try:
    import adsk.cam as _cam
except ImportError:  # a Fusion without the Manufacture workspace
    _cam = None

from .errors import MahitoError
from .report import _get, _listing, _round, each, product

CAM_PRODUCT = "CAMProductType"
MANUFACTURE = "CAMEnvironment"
STATES = {0: "valid", 1: "out of date", 2: "suppressed", 3: "no toolpath"}
SETUP_TYPES = {0: "milling", 1: "turning", 2: "cutting", 3: "additive"}
LIBRARIES = (("local", "LocalLibraryLocation"), ("fusion", "Fusion360LibraryLocation"))


def find(document):
    """The document's CAM data, or None when the Manufacture workspace never opened on it."""
    return product(document, CAM_PRODUCT)


def need(ctx):
    cam = find(ctx.document)
    if cam is None:
        raise MahitoError("NO_CAM", f"{ctx.document.name!r} has no manufacturing data yet.",
                          hint="Run `ma cam enable` once for this document.")
    return cam


def enable(ctx, params):
    document = ctx.document  # brings the session's document to the front: a workspace is the front document's
    if find(document) is not None:
        return {"document": document.name, "enabled": True, "created": False}
    manufacture = ctx.ui.workspaces.itemById(MANUFACTURE)
    if manufacture is None:
        raise MahitoError("FUSION_ERROR", "This Fusion has no Manufacture workspace.")
    before = ctx.ui.activeWorkspace
    manufacture.activate()
    if before is not None and _get(before, "isValid", True) and _get(before, "id") != MANUFACTURE:
        before.activate()  # the person was somewhere: put them back
    if find(document) is None:
        raise MahitoError("FUSION_ERROR", "Fusion opened the Manufacture workspace without creating CAM data.",
                          retryable=True)
    return {"document": document.name, "enabled": True, "created": True}


# -- describing --------------------------------------------------------------------------------


def _tool(tool):
    parameters = _get(tool, "parameters")

    def read(name):
        try:
            return parameters.itemByName(name).value.value
        except Exception:  # noqa: BLE001 - a tool type without that parameter
            return None

    out = {"description": read("tool_description"), "type": read("tool_type"), "number": read("tool_number")}
    diameter = read("tool_diameter")
    if isinstance(diameter, (int, float)):
        out["diameter_mm"] = _round(diameter * 10, 4)
    return {key: value for key, value in out.items() if value not in (None, "")}


def _valid(operation):
    return bool(_get(operation, "hasToolpath", False)) and bool(_get(operation, "isToolpathValid", False))


def _operation(operation):
    out = {
        "name": _get(operation, "name"),
        "setup": _get(_get(operation, "parentSetup"), "name"),
        "strategy": _get(operation, "strategy"),
        "toolpath": STATES.get(_get(operation, "operationState"), "unknown"),
    }
    tool = _get(operation, "tool")
    if tool is not None:
        out["tool"] = _tool(tool)
    for key in ("warning", "error"):
        text = str(_get(operation, key, "") or "").strip()
        if text and _get(operation, "has" + key.capitalize(), True):
            out[key] = text
    return out


def _time(cam, target):
    """Fusion's estimate for an operation or a setup, or None when it has none to give."""
    try:
        # Feed scale in percent, rapid feed in cm/min and seconds per tool change: Fusion's own defaults.
        found = cam.getMachiningTime(target, 100.0, 500.0, 15.0)
        return {"seconds": _round(found.machiningTime, 1), "feed_cm": _round(found.feedDistance, 3),
                "rapid_cm": _round(found.rapidDistance, 3), "tool_changes": found.toolChangeCount}
    except Exception:  # noqa: BLE001 - no toolpath to time
        return None


def section(ctx, design, limit):
    """The `cam` section of `inspect`."""
    cam = find(ctx.document)
    if cam is None:
        return {"enabled": False, "hint": "No manufacturing data yet: `ma cam enable` creates it."}

    def setup(item):
        operations = list(each(_get(item, "allOperations")))
        out = {
            "name": _get(item, "name"),
            "type": SETUP_TYPES.get(_get(item, "operationType"), "unknown"),
            "operations": [_operation(operation) for operation in operations[:limit]],
        }
        if len(operations) > limit:
            out["truncated"] = f"showing {limit} of {len(operations)} operations; raise limit to see more"
        return out

    def program(item):
        return {"name": _get(item, "name"), "post": _get(_get(item, "postConfiguration"), "description")}

    return {
        "enabled": True,
        "setups": _listing(each(_get(cam, "setups")), limit, setup),
        "nc_programs": _listing(each(_get(cam, "ncPrograms")), limit, program),
    }


# -- finding things by name ----------------------------------------------------------------


def _names(items):
    return ", ".join(repr(_get(item, "name")) for item in items[:30])


def _setup(cam, name):
    setups = list(each(cam.setups))
    if name:
        found = [setup for setup in setups if setup.name == name]
        if not found:
            raise MahitoError("BAD_PARAMS", f"There is no setup named {name!r}.",
                              hint=("The setups: " + _names(setups) + ".") if setups else "The document has no setups.")
        return found[0]
    if len(setups) == 1:
        return setups[0]
    if not setups:
        raise MahitoError("BAD_PARAMS", "The document has no setups.",
                          hint="A script makes one with cam.setups; see `ma guide cam`.")
    raise MahitoError("BAD_PARAMS", "The document has several setups: name one.", hint="The setups: " + _names(setups) + ".")


def _operations(cam, params):
    """The operations a command is about: one by name, a setup's, or all of them."""
    setup = _setup(cam, params["setup"]) if params.get("setup") else None
    found = list(each(setup.allOperations if setup is not None else cam.allOperations))
    name = params.get("operation")
    if name:
        named = [operation for operation in found if operation.name == name]
        if not named:
            raise MahitoError("BAD_PARAMS", f"There is no operation named {name!r}.",
                              hint=("The operations: " + _names(found) + ".") if found else "There are no operations.")
        found = named
    return found


# -- toolpaths ---------------------------------------------------------------------------------


def generate(ctx, params):
    cam = need(ctx)
    timeout = params.get("timeout_ms", 600000) / 1000
    covered = [operation for operation in _operations(cam, params) if not _get(operation, "isSuppressed", False)]
    wanted = [operation for operation in covered if params.get("all") or not _valid(operation)]
    started = time.monotonic()
    if wanted:
        targets = adsk.core.ObjectCollection.create()
        for operation in wanted:
            targets.add(operation)
        future = cam.generateToolpath(targets)
        # Toolpaths compute on Fusion's own threads and land through its event loop, which only
        # turns while this command waits if we turn it. The future alone is not the end: it
        # reports done while later operations are still pending, with their old toolpaths.
        while not future.isGenerationCompleted or any(_get(operation, "isGenerating", False) for operation in wanted):
            if time.monotonic() - started > timeout:
                raise MahitoError(
                    "LIMIT", f"The toolpaths were still computing after {round(timeout)} s.",
                    hint="They go on computing in Fusion. `ma inspect cam` shows where they stand; "
                         "`ma cam generate` again waits for the rest.", retryable=True)
            adsk.doEvents()
            time.sleep(0.002)
    listed = []
    problems = 0
    for operation in covered:
        entry = _operation(operation)
        if _valid(operation):
            timing = _time(cam, operation)
            if timing:
                entry["machining"] = timing
        if not _valid(operation) or "error" in entry:
            problems += 1
        listed.append(entry)
    return {
        "document": ctx.document.name,
        "computed": len(wanted),
        "already_valid": len(covered) - len(wanted),
        "problems": problems,
        "ms": round((time.monotonic() - started) * 1000),
        "operations": listed,
    }


# -- post processing -------------------------------------------------------------------------


def _library():
    """Every post processor Fusion can reach: the person's own first, then Fusion's library."""
    if _cam is None:
        raise MahitoError("FUSION_ERROR", "This Fusion has no CAM API.")
    library = _cam.CAMManager.get().libraryManager.postLibrary
    found = []
    for label, name in LIBRARIES:
        location = getattr(_cam.LibraryLocations, name, None)
        if location is None:
            continue
        try:
            found.extend((label, config) for config in library.createQuery(location).execute())
        except Exception:  # noqa: BLE001 - a library this account does not have
            continue
    return found


def _capabilities(config):
    flags = _get(config, "capability")
    kinds = getattr(_cam, "PostCapabilities", None)
    if not isinstance(flags, int) or kinds is None:
        return None
    return [name.lower() for name in dir(kinds)
            if not name.startswith("_") and isinstance(getattr(kinds, name), int) and getattr(kinds, name) & flags]


def _describe_post(label, config):
    out = {"name": config.description, "vendor": config.vendor, "extension": config.extension, "library": label}
    kinds = _capabilities(config)
    if kinds:
        out["for"] = kinds
    return out


def _matches(found, text):
    """The posts whose name or vendor has every word, the closest names first."""
    words = text.lower().split()
    query = " ".join(words)
    hits = [(label, config) for label, config in found
            if all(word in f"{config.description} {config.vendor}".lower() for word in words)]

    def rank(pair):
        name = pair[1].description.lower()
        return (name != query, not name.startswith(query), name)

    return sorted(hits, key=rank)


def posts(ctx, params):
    limit = max(1, params.get("limit", 40))
    found = _matches(_library(), params.get("query") or "")
    out = {"count": len(found), "posts": [_describe_post(label, config) for label, config in found[:limit]]}
    if len(found) > limit:
        out["truncated"] = f"showing {limit} of {len(found)}; add a word or raise limit"
    return out


def _post(name):
    found = _library()
    exact = [pair for pair in found if pair[1].description.lower() == name.lower()]
    if exact:
        return exact[0]  # the person's own copy comes first
    close = _matches(found, name)
    if len(close) == 1:
        return close[0]
    if not close:
        raise MahitoError("BAD_PARAMS", f"Fusion's library has no post processor named {name!r}.",
                          hint="`ma cam posts <word>` searches it by control or machine maker.")
    raise MahitoError("BAD_PARAMS", f"{len(close)} post processors match {name!r}: use a full name.",
                      hint="Among them: " + ", ".join(repr(config.description) for _, config in close[:12]) + ".")


def _set(parameters, name, value):
    parameter = parameters.itemByName(name)
    if parameter is None:
        raise MahitoError("FUSION_ERROR", f"This Fusion's NC programs have no {name} setting.")
    parameter.value.value = value


def _written(folder, before):
    out = []
    for entry in sorted(os.listdir(folder)):
        path = os.path.join(folder, entry)
        if os.path.isfile(path) and before.get(entry) != os.path.getmtime(path):
            out.append(path)
    return out


def post(ctx, params):
    cam = need(ctx)
    setup = _setup(cam, params.get("setup"))
    operations = [operation for operation in each(setup.allOperations) if not _get(operation, "isSuppressed", False)]
    if not operations:
        raise MahitoError("BAD_PARAMS", f"The setup {setup.name!r} has no operations to post.")
    stale = [operation for operation in operations if not _valid(operation)]
    if stale:
        raise MahitoError("NO_TOOLPATH",
                          f"{len(stale)} of the {len(operations)} operations in {setup.name!r} have no valid toolpath: "
                          + _names(stale) + ".",
                          hint="Run `ma cam generate` and read what it reports for them.")
    name = str(params.get("name", "1001"))
    if not name or name in (".", "..") or os.path.basename(name) != name or "\\" in name:
        raise MahitoError("BAD_PARAMS", f"{name!r} is not a program name.", hint="A name or a number; the folder is `out`.")
    label, config = _post(params["post"])
    folder = ctx.confine(params.get("out", "nc"))
    os.makedirs(folder, exist_ok=True)
    before = {entry: os.path.getmtime(os.path.join(folder, entry)) for entry in os.listdir(folder)}

    def work():
        # The NC program is only the vehicle Fusion posts through: it is made inside a command
        # that is then discarded, so the file stays and the document gains nothing.
        made = cam.ncPrograms.createInput()
        made.displayName = "Mahito post"
        _set(made.parameters, "nc_program_name", name)
        _set(made.parameters, "nc_program_filename", name)
        _set(made.parameters, "nc_program_output_folder", folder)
        _set(made.parameters, "nc_program_openInEditor", False)
        made.operations = [setup]
        program = cam.ncPrograms.add(made)
        program.postConfiguration = config
        try:
            return bool(program.postProcess(_cam.NCProgramPostProcessOptions.create())), False
        except RuntimeError as error:
            raise MahitoError("FUSION_ERROR", f"The post processor failed: {error}",
                              hint="Some posts want a number as the program name, or a machine the setup lacks.")

    posted = ctx.host.transact(work, discard="Mahito: the NC file is written; the document is unchanged.")
    files = _written(folder, before)
    if not posted or not files:
        raise MahitoError("FUSION_ERROR", f"The post processor {config.description!r} wrote no file to {folder}.",
                          hint="Some posts want a number as the program name, or a machine the setup lacks.")
    return {
        "document": ctx.document.name,
        "setup": setup.name,
        "operations": len(operations),
        "post": _describe_post(label, config),
        "files": [{"path": path, "bytes": os.path.getsize(path)} for path in files],
    }
