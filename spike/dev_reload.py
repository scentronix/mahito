# Dev only: (re)loads the real add-in into the running Fusion through the spike channel, so a
# change to the add-in or the engine does not need a Fusion restart.
import os, shutil, sys
repo = os.path.expanduser("~/Projects/local/mahito")
addin = os.path.join(repo, "addin", "Mahito")
previous = sys.modules.get("mahito_addin.host")
if previous is not None:
    previous.stop()
for name in [n for n in sys.modules if n == "mahito_addin" or n.startswith("mahito_addin.")]:
    del sys.modules[name]
# A native module cannot be reloaded in place: each build is loaded from a path of its own.
source = os.path.join(addin, "lib", "_mahito.abi3.so")
stage = os.path.expanduser("~/.mahito/dev-engine/%d" % int(os.path.getmtime(source)))
if not os.path.exists(stage):
    os.makedirs(stage)
    shutil.copy(source, stage)
loaded = sys.modules.get("_mahito")
if loaded is None or os.path.dirname(loaded.__file__) != stage:
    sys.modules.pop("_mahito", None)
    sys.path[:] = [p for p in sys.path if "dev-engine" not in p and "spike-engine" not in p]
    sys.path.insert(0, stage)
    import _mahito
if addin not in sys.path:
    sys.path.insert(0, addin)
from mahito_addin import host as mahito_host
running = mahito_host.start()
result = {"engine": sys.modules["_mahito"].__file__, "port": running.server.port, "commands": sorted(running.definitions)}
