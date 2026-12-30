import inspect, re, sys
m = sys.modules["_mahito"]
out = {}
def doc1(x):
    return " ".join((inspect.getdoc(x) or "").split())[:260]
out["Application.token"] = doc1(adsk.core.Application.token)
out["Application.crashDescription"] = doc1(adsk.core.Application.crashDescription)
def lineage(cls):
    return [b.__name__ for b in cls.__mro__ if b.__module__.startswith("adsk")]
for name in ("CAMLibrary", "ToolLibraries", "MachineLibrary", "PostLibrary", "CloudFileDialog", "CloudFolderDialog", "FusionDocument", "DesignDataFile", "FlatPatternComponent", "MaterialLibraries", "MaterialLibrary"):
    cls = getattr(adsk.core, name, None) or getattr(adsk.fusion, name, None) or getattr(adsk.cam, name, None)
    out["lineage " + name] = lineage(cls) if cls else None
def methods(cls):
    names = []
    for b in cls.__mro__:
        if not b.__module__.startswith("adsk"):
            continue
        for n, v in vars(b).items():
            if n.startswith("_") or n in ("cast", "classType", "this", "thisown"):
                continue
            if inspect.isfunction(v) or isinstance(v, staticmethod):
                names.append(n + "()")
            elif isinstance(v, property) and v.fset is not None:
                names.append(n + "=")
    return sorted(set(names))
for name in ("DataFile", "DataFolder", "DataProject", "DataHub", "Data", "DataFolders", "DataProjects", "SharedLink", "DataFileFuture", "DataObject", "DataEvent"):
    cls = getattr(adsk.core, name, None)
    out["members " + name] = methods(cls) if cls else None
for name in ("CAMLibrary", "ToolLibraries", "ToolLibrary", "MaterialLibraries", "MaterialLibrary", "Materials", "Appearances", "FavoriteMaterials", "FavoriteAppearances"):
    cls = getattr(adsk.core, name, None) or getattr(adsk.cam, name, None)
    out["members " + name] = methods(cls) if cls else None
# Methods whose own name smells of files but that have no path-named parameter.
DOCPARAM = re.compile(r"^([A-Za-z_][A-Za-z0-9_]*) : ", re.M)
def is_path_name(n):
    l = n.lower()
    if "contents" in l or "base64" in l or l.endswith("profile"): return False
    if "filename" in l: return True
    if l.endswith("name") or l.endswith("names"): return False
    return l.endswith("path") or l.endswith("paths") or "pathfor" in l or l.endswith("folder") or l.endswith("directory") or l.endswith("file") or l == "htmlfileurl"
SMELL = re.compile(r"(?i)file|import|export|save|load|dxf|svg|image|sheet|postprocess|report")
loose = {}
for mod in (adsk.core, adsk.fusion, adsk.cam):
    for cname, cls in vars(mod).items():
        if not isinstance(cls, type) or cname.startswith("_"):
            continue
        for mname, f in vars(cls).items():
            f = f.__func__ if isinstance(f, staticmethod) else f
            if mname.startswith("_") or not inspect.isfunction(f) or not SMELL.search(mname):
                continue
            code = f.__code__
            names = list(code.co_varnames[1:code.co_argcount]) + (DOCPARAM.findall(f.__doc__ or "") if code.co_flags & 4 else [])
            if names and not any(is_path_name(n) for n in names):
                loose.setdefault(mname + "(" + ",".join(names) + ")", []).append(cname)
out["file_smell_without_path_param"] = {k: v[:3] for k, v in sorted(loose.items())}
result = out
