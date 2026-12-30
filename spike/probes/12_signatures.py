# Probe: how the real API declares file-path parameters, and where a relative path lands.
import inspect, os
out = {"cwd": os.getcwd()}
em = adsk.fusion.ExportManager
for name in ("createSTEPExportOptions", "createSTLExportOptions", "createFusionArchiveExportOptions", "execute"):
    out[name] = str(inspect.signature(getattr(em, name)))
out["saveAsImageFile"] = str(inspect.signature(adsk.core.Viewport.saveAsImageFile))
out["importToTarget"] = str(inspect.signature(adsk.core.ImportManager.importToTarget))
out["doc"] = (em.createSTEPExportOptions.__doc__ or "")[:600]
# How many public methods hide their parameters behind *args?
total = star = 0
star_names = []
for mod in (adsk.core, adsk.fusion, adsk.cam):
    for cname, cls in vars(mod).items():
        if not isinstance(cls, type) or cname.startswith("_"):
            continue
        for mname, fn in vars(cls).items():
            f = fn.__func__ if isinstance(fn, staticmethod) else fn
            if mname.startswith("_") or not inspect.isfunction(f):
                continue
            total += 1
            try:
                ps = list(inspect.signature(f).parameters.values())
            except Exception:
                continue
            if any(p.kind is inspect.Parameter.VAR_POSITIONAL for p in ps):
                star += 1
                if len(star_names) < 400:
                    star_names.append(cname + "." + mname)
out["total_methods"] = total
out["star_methods"] = star
import re
pathy = [n for n in star_names if re.search(r"(?i)file|path|folder|export|import|save|open|load|url|image", n)]
out["star_pathy"] = pathy[:120]
for stray in ("/tmp/x.step", os.path.join(os.getcwd(), "out", "x.step")):
    out["stray " + stray] = os.path.exists(stray)
result = out
