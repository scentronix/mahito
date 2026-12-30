# Dev only: stop the dev copy of the add-in, forget its modules, and start the installed add-in
# the way Fusion itself does (through its Scripts list).
import os, sys, time
previous = sys.modules.get("mahito_addin.host")
if previous is not None:
    previous.stop()
for name in [n for n in sys.modules if n == "mahito_addin" or n.startswith("mahito_addin.") or n == "_mahito"]:
    del sys.modules[name]
sys.path[:] = [p for p in sys.path if "Projects/local/mahito" not in p and "dev-engine" not in p and "spike-engine" not in p]
folder = os.path.expanduser("~/Library/Application Support/Autodesk/Autodesk Fusion 360/API/AddIns/Mahito")
scripts = app.scripts
item = scripts.itemByPath(folder)
found_by = "itemByPath"
if item is None:
    item = scripts.addExisting(folder)
    found_by = "addExisting"
out = {"found_by": found_by, "found": item is not None}
if item is not None:
    out.update({"name": item.name, "isAddIn": item.isAddIn, "isRunOnStartup": item.isRunOnStartup, "wasRunning": item.isRunning, "version": item.version})
    if item.isRunning:
        item.stop()
    out["run"] = item.run()
    out["isRunning"] = item.isRunning
loaded = sys.modules.get("mahito_addin.host")
out["host_file"] = getattr(loaded, "__file__", None)
out["engine_file"] = getattr(sys.modules.get("_mahito"), "__file__", None)
result = out
