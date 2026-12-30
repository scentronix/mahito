# Probe: every parameter and settable property in the real API whose name smells like a file
# path, so the engine's list of path names can be checked against reality.
import inspect, re
SMELL = re.compile(r"(?i)file|path|folder|directory|\bdir\b|url|uri|location")
DOCPARAM = re.compile(r"^([A-Za-z_][A-Za-z0-9_]*) : ", re.M)
params = {}
props = {}
variadic_with_names = 0
variadic_without = []
for mod in (adsk.core, adsk.fusion, adsk.cam):
    for cname, cls in vars(mod).items():
        if not isinstance(cls, type) or cname.startswith("_"):
            continue
        for mname, member in vars(cls).items():
            if mname.startswith("_"):
                continue
            if isinstance(member, property):
                if member.fset is not None and SMELL.search(mname):
                    props.setdefault(mname, []).append(cname)
                continue
            f = member.__func__ if isinstance(member, staticmethod) else member
            if not inspect.isfunction(f):
                continue
            code = f.__code__
            names = list(code.co_varnames[:code.co_argcount])
            if code.co_flags & 0x04:
                doc_names = DOCPARAM.findall(f.__doc__ or "")
                if doc_names:
                    variadic_with_names += 1
                else:
                    variadic_without.append(cname + "." + mname)
                names += doc_names
            for n in names:
                if SMELL.search(n):
                    params.setdefault(n, []).append(cname + "." + mname)
result = {
    "params": {k: (v if len(v) <= 6 else v[:6] + ["+%d" % (len(v) - 6)]) for k, v in sorted(params.items())},
    "props": {k: (v if len(v) <= 6 else v[:6] + ["+%d" % (len(v) - 6)]) for k, v in sorted(props.items())},
    "variadic_with_names": variadic_with_names,
    "variadic_without": [n for n in variadic_without if "Vector." not in n][:60],
    "variadic_without_count": len(variadic_without),
}
