"""The `describe` command: Fusion's API, read from the modules of the Fusion that is running.

Nothing here is a copy of Autodesk's documentation. It is whatever the installed API says about
itself: names, signatures and docstrings.
"""

import difflib
import inspect
import re

from .errors import MahitoError

_index_cache = {}
_DOC_PARAMETER = re.compile(r"^([A-Za-z_][A-Za-z0-9_]*) : ", re.M)


def _public(name):
    return not name.startswith("_") and name not in ("this", "thisown")


def _index(namespaces):
    """Every public class of the API, by lower-cased name: `{"sketches": [("fusion", class)]}`."""
    key = tuple(sorted(namespaces))
    cached = _index_cache.get(key)
    if cached is None:
        cached = {}
        for namespace, module in namespaces.items():
            for name, value in vars(module).items():
                if isinstance(value, type) and _public(name) and getattr(value, "__module__", "").startswith("adsk"):
                    cached.setdefault(name.lower(), []).append((namespace, value))
        _index_cache[key] = cached
    return cached


def _members(cls):
    """A class's public members, nearest definition first: name -> (kind, object, defining class)."""
    out = {}
    for base in cls.__mro__:
        if base is object:
            continue
        for name, value in vars(base).items():
            if not _public(name) or name in out:
                continue
            if isinstance(value, property):
                out[name] = ("property", value, base)
            elif isinstance(value, staticmethod):
                out[name] = ("static", value.__func__, base)
            elif inspect.isfunction(value):
                # SWIG attaches `cast` as a plain function that takes no `self`.
                out[name] = ("static" if value.__name__ == "<lambda>" else "method", value, base)
            elif isinstance(value, (int, float, str)) and not isinstance(value, bool):
                out[name] = ("constant", value, base)
    return out


def _doc(value, whole=False):
    text = inspect.getdoc(value) or ""
    if whole:
        return text.strip()
    first = text.strip().split("\n\n")[0].replace("\n", " ").strip()
    return first if len(first) <= 220 else first[:217] + "..."


def _annotation(value):
    if value is inspect.Signature.empty:
        return None
    if isinstance(value, type):
        module = value.__module__
        return value.__name__ if module == "builtins" else f"{module}.{value.__name__}"
    return re.sub(r"\s+", " ", str(value)).replace("'", "")


def _signature(function, drop_self):
    try:
        signature = inspect.signature(function)
    except (TypeError, ValueError):
        return "(...)", []
    parameters = list(signature.parameters.values())
    if drop_self and parameters and parameters[0].name == "self":
        parameters = parameters[1:]
    described = []
    parts = []
    if any(parameter.kind is inspect.Parameter.VAR_POSITIONAL for parameter in parameters):
        # A method with several C++ signatures is declared `(*args)`. Its docstring names the
        # parameters, one `name : description` line each.
        names = list(dict.fromkeys(_DOC_PARAMETER.findall(inspect.getdoc(function) or "")))
        if names:
            result = _annotation(signature.return_annotation)
            text = "(" + ", ".join(names) + ")" + (f" -> {result}" if result else "")
            return text, [{"name": name} for name in names]
    for parameter in parameters:
        kind = _annotation(parameter.annotation)
        entry = {"name": parameter.name}
        text = parameter.name
        if parameter.kind is inspect.Parameter.VAR_POSITIONAL:
            text = "*" + text
        if kind:
            entry["type"] = kind
            text += ": " + kind
        if parameter.default is not inspect.Parameter.empty:
            entry["optional"] = True
            text += " = " + repr(parameter.default)
        described.append(entry)
        parts.append(text)
    result = _annotation(signature.return_annotation)
    return "(" + ", ".join(parts) + ")" + (f" -> {result}" if result else ""), described


def _qualified(namespace, cls):
    return f"adsk.{namespace}.{cls.__name__}"


def describe(namespaces, target, limit=40):
    target = target.strip()
    index = _index(namespaces)
    parts = [part for part in target.split(".") if part]
    if parts and parts[0] == "adsk":
        parts = parts[1:]
    namespace = None
    if parts and parts[0] in namespaces and len(parts) > 1:
        namespace, parts = parts[0], parts[1:]
    if not parts:
        raise MahitoError("BAD_PARAMS", "describe needs a type, a member or a search word.")

    found = [entry for entry in index.get(parts[0].lower(), []) if namespace in (None, entry[0])]
    if found and len(parts) == 1:
        return _describe_type(*found[0], also=[_qualified(*other) for other in found[1:]])
    if found and len(parts) == 2:
        return _describe_member(*found[0], parts[1])
    return _search(namespaces, index, target, limit)


def _describe_type(namespace, cls, also=()):
    members = _members(cls)
    properties, methods, statics, constants = [], [], [], {}
    for name in sorted(members, key=str.lower):
        kind, value, _ = members[name]
        if kind == "property":
            entry = {"name": name, "doc": _doc(value)}
            getter_type = _annotation(inspect.signature(value.fget).return_annotation) if value.fget else None
            if getter_type:
                entry["type"] = getter_type
            if value.fset is None:
                entry["readonly"] = True
            properties.append(entry)
        elif kind in ("method", "static"):
            if name in ("cast", "classType"):
                continue
            text, _ = _signature(value, drop_self=kind == "method")
            (methods if kind == "method" else statics).append({"name": name, "signature": name + text, "doc": _doc(value)})
        else:
            constants[name] = value
    out = {
        "type": _qualified(namespace, cls),
        "doc": _doc(cls, whole=True),
        "extends": [f"{base.__module__}.{base.__name__}" for base in cls.__mro__[1:] if base is not object],
    }
    if constants:
        out["constants"] = constants
    if properties:
        out["properties"] = properties
    if methods:
        out["methods"] = methods
    if statics:
        out["static_methods"] = statics
    if also:
        out["also"] = list(also)
    out["next"] = f"describe {cls.__name__}.<member> for one member's full documentation"
    return out


def _describe_member(namespace, cls, wanted):
    members = _members(cls)
    name = next((candidate for candidate in members if candidate.lower() == wanted.lower()), None)
    if name is None:
        near = difflib.get_close_matches(wanted, list(members), n=3, cutoff=0.5)
        raise MahitoError("NO_MEMBER", f"{_qualified(namespace, cls)} has no member {wanted!r}.",
                          hint=("Did you mean " + ", ".join(near) + "? " if near else "") +
                          f"describe {cls.__name__} lists its members.")
    kind, value, owner = members[name]
    out = {"member": f"{_qualified(namespace, cls)}.{name}", "kind": kind}
    if owner is not cls:
        out["defined_in"] = f"{owner.__module__}.{owner.__name__}"
    if kind == "property":
        getter_type = _annotation(inspect.signature(value.fget).return_annotation) if value.fget else None
        if getter_type:
            out["type"] = getter_type
        out["readonly"] = value.fset is None
        out["doc"] = _doc(value, whole=True)
    elif kind == "constant":
        out["value"] = value
    else:
        text, parameters = _signature(value, drop_self=kind == "method")
        out["signature"] = name + text
        out["parameters"] = parameters
        out["doc"] = _doc(value, whole=True)
    return out


def _search(namespaces, index, word, limit):
    needle = word.lower().replace(" ", "")
    types, members = [], []
    for name in sorted(index):
        for namespace, cls in index[name]:
            if needle in name:
                types.append({"type": _qualified(namespace, cls), "doc": _doc(cls)})
            for member, value in vars(cls).items():
                if _public(member) and needle in member.lower() and not isinstance(value, (int, float, str)):
                    members.append(f"{_qualified(namespace, cls)}.{member}")
    if not types and not members:
        near = difflib.get_close_matches(needle, list(index), n=5, cutoff=0.6)
        names = [_qualified(*index[name][0]) for name in near]
        raise MahitoError("BAD_PARAMS", f"Nothing in Fusion's API is named like {word!r}.",
                          hint=("Closest types: " + ", ".join(names) + "." if names else "Try a shorter word."))
    # Exact and shorter names first: `fillet` should lead with FilletFeature, not a distant mention.
    types.sort(key=lambda entry: (len(entry["type"]), entry["type"]))
    members.sort(key=lambda entry: (len(entry.rsplit(".", 1)[1]), entry))
    out = {"search": word, "types": types[:limit], "members": members[:limit]}
    if len(types) > limit or len(members) > limit:
        out["truncated"] = f"{len(types)} types and {len(members)} members match; showing {limit} of each"
    return out
