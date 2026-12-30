# Probe: walk the whole real API and list members that look dangerous but that the policy lets
# through without a capability. The list is for a person to read: most entries are harmless.
import inspect, re, sys
m = sys.modules["_mahito"]
RISKY = re.compile(r"(?i)^(save|delete|remove|upload|download|open|close|execute|run|import|register|unregister|fire|quit|exit|terminate|install|share|publish|invite|move|copy|rename|promote|unlink|stop|edit|post|send|show|create.*dialog|messagebox|inputbox|select|prompt|log|write|read|load|export|generate|attach|detach|activate)|url|http|token|credential|password|script|addin|prefer|folder$|file$|filename|path$", )
gated = {}
ungated = {}
classes = 0
for ns, mod in (("core", adsk.core), ("fusion", adsk.fusion), ("cam", adsk.cam)):
    for cname, cls in vars(mod).items():
        if not isinstance(cls, type) or cname.startswith("_") or not cls.__module__.startswith("adsk"):
            continue
        classes += 1
        lineage = [b.__name__ for b in cls.__mro__ if b.__module__.startswith("adsk")]
        class_cap = m.policy_check(lineage, "", "call")
        if class_cap:
            gated.setdefault(class_cap, set()).add(cname + " (class)")
            continue
        for mname, member in vars(cls).items():
            if mname.startswith("_") or mname in ("this", "thisown", "cast", "classType"):
                continue
            if isinstance(member, property):
                uses = ["set"] if member.fset is not None else []
            elif inspect.isfunction(member) or isinstance(member, staticmethod):
                uses = ["call"]
            else:
                continue
            for how in uses:
                cap = m.policy_check(lineage, mname, how)
                label = "%s.%s%s" % (cname, mname, "=" if how == "set" else "()")
                if cap:
                    gated.setdefault(cap, set()).add(label)
                elif RISKY.search(mname):
                    ungated.setdefault(mname + ("=" if how == "set" else "()"), []).append(cname)
result = {
    "classes": classes,
    "gated_counts": {k: len(v) for k, v in gated.items()},
    "ungated": {k: (v if len(v) <= 4 else v[:4] + ["+%d" % (len(v) - 4)]) for k, v in sorted(ungated.items())},
}
