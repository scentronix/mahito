"""Reading a design: the `inspect` command, and the before/after digest of a script run.

Fusion's API raises for properties that do not apply to an object's current state, so every read
here goes through `_get`: one odd object must not cost the whole report.
"""

import adsk.core
import adsk.fusion

HEALTH = {0: "healthy", 1: "warning", 2: "error", 3: "suppressed", 4: "rolled back", 5: "unknown"}
SECTIONS = ("summary", "components", "bodies", "sketches", "parameters", "joints", "cam", "timeline", "issues",
            "selection")
JOINT_TYPES = {0: "rigid", 1: "revolute", 2: "slider", 3: "cylindrical", 4: "pin-slot", 5: "planar", 6: "ball"}


def _get(target, name, default=None):
    try:
        value = getattr(target, name)
    except Exception:  # noqa: BLE001 - Fusion raises RuntimeError, SWIG raises others
        return default
    return default if value is None else value


def product(document, kind):
    """The document's product of that type, or None. Fusion raises when there is none."""
    try:
        return document.products.itemByProductType(kind)
    except Exception:  # noqa: BLE001 - RuntimeError from Fusion; anything from a document that closed
        return None


def each(collection):
    """The items of one of Fusion's collections, by `count` and `item`: every collection has
    those, and not every one can be looped over from Python."""
    if collection is None:
        return
    count = _get(collection, "count")
    if not isinstance(count, int):  # a vector or a list: `allJoints` is one, and a list's `count` is a method
        yield from collection
        return
    for index in range(count):
        item = collection.item(index)
        if item is not None:
            yield item


def _count(target, name):
    found = _get(target, name)
    count = _get(found, "count")
    if isinstance(count, int):
        return count
    try:
        return 0 if found is None else sum(1 for _ in found)  # a vector, as `allJoints` is
    except TypeError:
        return 0


def _round(value, digits=6):
    return round(value, digits) if isinstance(value, float) else value


def _box(box):
    if box is None:
        return None
    low, high = _get(box, "minPoint"), _get(box, "maxPoint")
    if low is None or high is None:
        return None
    low, high = low.asArray(), high.asArray()
    if any(h < l for l, h in zip(low, high)):
        return None  # an empty design's box is inside out
    return {
        "min": [_round(v) for v in low],
        "max": [_round(v) for v in high],
        "size_mm": [_round((h - l) * 10, 4) for l, h in zip(low, high)],
    }


def _type(target):
    kind = _get(target, "objectType", "")
    return kind.replace("::", ".") if kind else None


def _timeline(design):
    """The design's timeline, or None for a direct-modelling design, which has none."""
    if design is None or _get(design, "designType") != adsk.fusion.DesignTypes.ParametricDesignType:
        return None
    return _get(design, "timeline")


# -- the digest a run is compared by ---------------------------------------------------------


def digest(design):
    """Counts and timeline names: enough to say what a run added and removed."""
    if design is None or not _get(design, "isValid", False):
        return None  # no design, or the script closed its document
    bodies = sketches = 0
    components = _get(design, "allComponents")
    for component in each(components):
        bodies += _count(component, "bRepBodies")
        sketches += _count(component, "sketches")
    out = {
        "components": _get(components, "count", 0),
        "occurrences": _count(_get(design, "rootComponent"), "allOccurrences"),
        "bodies": bodies,
        "sketches": sketches,
        "parameters": _count(design, "allParameters"),
    }
    cam = product(_get(design, "parentDocument"), "CAMProductType")
    if cam is not None:
        operations = list(each(_get(cam, "allOperations")))
        out["setups"] = _count(cam, "setups")
        out["operations"] = len(operations)
        out["toolpaths"] = sum(1 for operation in operations
                               if _get(operation, "hasToolpath", False) and _get(operation, "isToolpathValid", False))
        out["nc_programs"] = _count(cam, "ncPrograms")
    timeline = _timeline(design)
    if timeline is not None:
        # Fusion pads an occurrence's timeline name with a space: " base:1".
        names = [str(_get(timeline.item(index), "name", "")).strip() for index in range(timeline.count)]
        out["timeline"] = len(names)
        out["_timeline_names"] = names
    return out


def changes(before, after):
    """What differs between two digests: `{"bodies": "+1", "timeline": "+2", "added": [...]}`."""
    if before is None or after is None:
        return {}
    out = {}
    for key, value in after.items():
        if key.startswith("_"):
            continue
        delta = value - before.get(key, 0)
        if delta:
            out[key] = f"{delta:+d}"
    old, new = before.get("_timeline_names"), after.get("_timeline_names")
    if old is not None and new is not None:
        was, now = set(old), set(new)
        added = [name for name in new if name not in was]
        removed = [name for name in old if name not in now]
        if added:
            out["added"] = added[:40]
        if removed:
            out["removed"] = removed[:40]
    return out


def issues(design):
    """The timeline features that carry a warning or an error."""
    timeline = _timeline(design)
    out = []
    if timeline is None:
        return out
    for index in range(timeline.count):
        item = timeline.item(index)
        state = _get(item, "healthState", 0)
        if state in (1, 2):
            out.append({"index": index, "name": str(_get(item, "name", "")).strip(), "state": HEALTH[state],
                        "message": _get(item, "errorOrWarningMessage", "")})
            if len(out) >= 50:
                break
    return out


# -- the inspect command -----------------------------------------------------------------------


def report(ctx, params):
    document = ctx.document
    design = ctx.design
    wanted = params.get("what") or ["summary"]
    limit = max(1, params.get("limit", 100))
    out = {"document": document.name, "units": "cm and radians; size_mm is millimetres"}
    for section in wanted:
        out[section] = _SECTIONS[section](ctx, design, limit)
    return out


def _listing(items, limit, describe):
    """`limit` items described, and how many there are when that is more."""
    shown = []
    total = 0
    for item in items:
        total += 1
        if total <= limit:
            shown.append(describe(item))
    out = {"count": total, "items": shown}
    if total > limit:
        out["truncated"] = f"showing {limit} of {total}; raise limit to see more"
    return out


def _summary(ctx, design, limit):
    root = design.rootComponent
    counts = {key: value for key, value in digest(design).items() if not key.startswith("_")}
    counts["user_parameters"] = _count(design, "userParameters")
    counts["joints"] = _count(root, "allJoints" if _get(root, "allJoints") is not None else "joints")
    parametric = _get(design, "designType") == adsk.fusion.DesignTypes.ParametricDesignType
    out = {
        "saved": bool(_get(ctx.document, "isSaved", False)),
        "modified": bool(_get(ctx.document, "isModified", False)),
        "design_type": "parametric" if parametric else "direct",
        "display_units": _get(_get(design, "unitsManager"), "defaultLengthUnits"),
        "root": _get(root, "name"),
        "active_component": _get(_get(design, "activeComponent"), "name"),
        "counts": counts,
        "bounding_box": _box(_get(root, "boundingBox")),
        "issues": len(issues(design)),
    }
    timeline = _timeline(design)
    if timeline is not None and _get(timeline, "markerPosition", timeline.count) != timeline.count:
        out["timeline_marker"] = f"rolled back to {timeline.markerPosition} of {timeline.count}: new features go there, not at the end"
    editing = _get(design, "activeEditObject")
    if editing is not None and _type(editing) != "adsk.fusion.Component":
        out["editing"] = {"type": _type(editing), "name": _get(editing, "name")}
    return out


def _components(ctx, design, limit):
    root = design.rootComponent

    def one(component):
        return {
            "name": _get(component, "name"),
            "root": component == root,
            "bodies": _count(component, "bRepBodies"),
            "sketches": _count(component, "sketches"),
            "children": [_get(occurrence, "name") for occurrence in list(each(_get(component, "occurrences")))[:50]],
            "joints": _count(component, "joints"),
        }

    out = _listing(each(_get(design, "allComponents")), limit, one)

    def placed(occurrence):
        return {
            "path": _get(occurrence, "fullPathName"),
            "component": _get(_get(occurrence, "component"), "name"),
            "visible": bool(_get(occurrence, "isLightBulbOn", True)),
            "grounded": bool(_get(occurrence, "isGroundToParent", _get(occurrence, "isGrounded", False))),
        }

    out["occurrences"] = _listing(each(_get(root, "allOccurrences")), limit, placed)
    return out


def _all(design, collection):
    for component in each(_get(design, "allComponents")):
        for item in each(_get(component, collection)):
            yield component, item


def _bodies(ctx, design, limit):
    def one(pair):
        component, body = pair
        return {
            "name": _get(body, "name"),
            "component": _get(component, "name"),
            "solid": bool(_get(body, "isSolid", False)),
            "visible": bool(_get(body, "isLightBulbOn", True)),
            "volume_cm3": _round(_get(body, "volume")),
            "area_cm2": _round(_get(body, "area")),
            "faces": _count(body, "faces"),
            "edges": _count(body, "edges"),
            "bounding_box": _box(_get(body, "boundingBox")),
            "material": _get(_get(body, "material"), "name"),
            "appearance": _get(_get(body, "appearance"), "name"),
        }

    return _listing(_all(design, "bRepBodies"), limit, one)


def _sketches(ctx, design, limit):
    def one(pair):
        component, sketch = pair
        plane = _get(sketch, "referencePlane")
        return {
            "name": _get(sketch, "name"),
            "component": _get(component, "name"),
            "visible": bool(_get(sketch, "isLightBulbOn", True)),
            "plane": _get(plane, "name") or _type(plane),
            "curves": _count(sketch, "sketchCurves"),
            "profiles": _count(sketch, "profiles"),
            "dimensions": _count(sketch, "sketchDimensions"),
            "fully_constrained": _get(sketch, "isFullyConstrained"),
        }

    return _listing(_all(design, "sketches"), limit, one)


def _parameters(ctx, design, limit):
    def one(parameter):
        out = {
            "name": _get(parameter, "name"),
            "expression": _get(parameter, "expression"),
            "value": _round(_get(parameter, "value")),
            "unit": _get(parameter, "unit", ""),
        }
        comment = _get(parameter, "comment", "")
        if comment:
            out["comment"] = comment
        return out

    def model(parameter):
        out = one(parameter)
        out["role"] = _get(parameter, "role", "")
        out["feature"] = _get(_get(parameter, "createdBy"), "name")
        return out

    user = list(each(_get(design, "userParameters")))
    user_names = {_get(parameter, "name") for parameter in user}
    cast = getattr(getattr(adsk.fusion, "ModelParameter", None), "cast", lambda parameter: parameter)
    others = (cast(parameter) or parameter
              for parameter in each(_get(design, "allParameters")) if _get(parameter, "name") not in user_names)
    return {"user": _listing(user, limit, one), "model": _listing(others, limit, model)}


def _gathered(root, everything, local):
    """The root's `all…` list, which reaches into every component and is a plain list, or the
    root's own collection where there is no such list."""
    found = _get(root, everything)
    return each(found if found is not None else _get(root, local))


def _joints(ctx, design, limit):
    """How the assembly is held together: joints, as-built joints and rigid groups, across every
    component. A joint's motion values are where it stands now: an angle in radians, a slide in
    centimetres."""
    root = design.rootComponent

    def one(joint):
        motion = _get(joint, "jointMotion")
        out = {
            "name": _get(joint, "name"),
            "type": JOINT_TYPES.get(_get(motion, "jointType"), "unknown"),
            "component": _get(_get(joint, "parentComponent"), "name"),
            "one": _get(_get(joint, "occurrenceOne"), "fullPathName"),
            "two": _get(_get(joint, "occurrenceTwo"), "fullPathName"),
            "health": HEALTH.get(_get(joint, "healthState", 0), "unknown"),
        }
        for key, name in (("angle", "rotationValue"), ("slide", "slideValue"), ("pitch", "pitchValue"),
                          ("yaw", "yawValue"), ("roll", "rollValue")):
            value = _get(motion, name)
            if value is not None:
                out[key] = _round(value)
        for key, name in (("angle_limits", "rotationLimits"), ("slide_limits", "slideLimits")):
            limits = _get(motion, name)
            low = _get(limits, "minimumValue") if _get(limits, "isMinimumValueEnabled", False) else None
            high = _get(limits, "maximumValue") if _get(limits, "isMaximumValueEnabled", False) else None
            if low is not None or high is not None:
                out[key] = [_round(low), _round(high)]
        for key, name in (("suppressed", "isSuppressed"), ("locked", "isLocked"), ("flipped", "isFlipped")):
            if _get(joint, name, False):
                out[key] = True
        return out

    def group(rigid):
        return {
            "name": _get(rigid, "name"),
            "component": _get(_get(rigid, "parentComponent"), "name"),
            "occurrences": [_get(occurrence, "fullPathName") for occurrence in each(_get(rigid, "occurrences"))][:50],
        }

    return {
        "joints": _listing(_gathered(root, "allJoints", "joints"), limit, one),
        "as_built": _listing(_gathered(root, "allAsBuiltJoints", "asBuiltJoints"), limit, one),
        "rigid_groups": _listing(_gathered(root, "allRigidGroups", "rigidGroups"), limit, group),
    }


def _cam(ctx, design, limit):
    from . import cam  # it builds on this module

    return cam.section(ctx, design, limit)


def _timeline_section(ctx, design, limit):
    timeline = _timeline(design)
    if timeline is None:
        return {"count": 0, "items": [], "note": "a direct-modelling design has no timeline"}

    def one(item):
        out = {
            "index": _get(item, "index"),
            "name": str(_get(item, "name", "")).strip(),
            "type": _type(_get(item, "entity")) or ("group" if _get(item, "isGroup") else None),
            "health": HEALTH.get(_get(item, "healthState", 0), "unknown"),
        }
        if _get(item, "isSuppressed", False):
            out["suppressed"] = True
        if _get(item, "isRolledBack", False):
            out["rolled_back"] = True
        return out

    count = timeline.count
    first = max(0, count - limit)  # the end of the timeline is where the work is
    out = {"count": count, "marker": _get(timeline, "markerPosition"),
           "items": [one(timeline.item(index)) for index in range(first, count)]}
    if first:
        out["truncated"] = f"showing the last {limit} of {count}; raise limit to see more"
    return out


def _issues_section(ctx, design, limit):
    found = issues(design)
    return {"count": len(found), "items": found[:limit]}


def _selection(ctx, design, limit):
    def one(selection):
        entity = _get(selection, "entity")
        out = {"type": _type(entity), "name": _get(entity, "name")}
        component = _get(entity, "parentComponent")
        if component is not None:
            out["component"] = _get(component, "name")
        body = _get(entity, "body")
        if body is not None:
            out["body"] = _get(body, "name")
        return out

    return _listing(each(_get(ctx.ui, "activeSelections")), limit, one)


_SECTIONS = {
    "summary": _summary,
    "components": _components,
    "bodies": _bodies,
    "sketches": _sketches,
    "parameters": _parameters,
    "joints": _joints,
    "cam": _cam,
    "timeline": _timeline_section,
    "issues": _issues_section,
    "selection": _selection,
}
