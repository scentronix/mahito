"""Loads the built engine and the add-in against the fake `adsk` package.

Nothing here needs Fusion. `run` drives the engine directly; `Addin` starts the real add-in
code on the fake and talks to it over its real socket.
"""

import json
import os
import shutil
import sys
import tempfile
import threading

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "fake"))
sys.path.insert(0, os.path.join(ROOT, "addin", "Mahito"))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))


def _load_engine():
    profile = os.environ.get("MAHITO_PROFILE", "debug")
    names = {"darwin": "libmahito_engine.dylib", "win32": "mahito_engine.dll"}
    built = os.path.join(ROOT, "target", profile, names.get(sys.platform, "libmahito_engine.so"))
    if not os.path.exists(built):
        raise SystemExit(f"build the engine first (cargo build -p mahito-engine): {built} is missing")
    # Python finds an extension module by file name, not by the name cargo gives the library.
    staged = os.path.join(tempfile.mkdtemp(prefix="mahito-engine-"), "_mahito.pyd" if sys.platform == "win32" else "_mahito.abi3.so")
    shutil.copyfile(built, staged)
    sys.path.insert(0, os.path.dirname(staged))
    import _mahito

    return _mahito


engine = _load_engine()

import adsk.core  # noqa: E402
import adsk.fusion  # noqa: E402

import client  # noqa: E402


def run(source, app=None, command=None, **options):
    """Runs `source` in the engine against a fake Fusion and returns (outcome, app)."""
    app = app or adsk.fusion.new_application()
    design = app.activeProduct
    roots = {
        "app": app,
        "ui": app.userInterface,
        "doc": app.activeDocument,
        "design": design,
        "root": design.rootComponent if design else None,
        "cam": None,
    }
    namespaces = {"core": adsk.core, "fusion": adsk.fusion}
    outcome = json.loads(engine.run(source, roots, namespaces, json.dumps(options), command))
    return outcome, app


class Addin:
    """The real add-in running on a fake Fusion, with its own home folder.

    The test's thread plays Fusion's main thread: `call` sends a request from another thread
    and delivers the fake's events until the answer is back.
    """

    def __init__(self, config=None):
        from mahito_addin import host

        self.home = tempfile.mkdtemp(prefix="mahito-home-")
        self.project = os.path.realpath(tempfile.mkdtemp(prefix="mahito-project-"))
        if config is not None:
            with open(os.path.join(self.home, "config.json"), "w", encoding="utf-8") as out:
                json.dump(config, out)
        os.environ["MAHITO_HOME"] = self.home
        self.app = adsk.fusion.new_application()
        self.host = host.start()

    def stop(self):
        from mahito_addin import host

        host.stop()
        shutil.rmtree(self.home, ignore_errors=True)
        shutil.rmtree(self.project, ignore_errors=True)

    def call(self, cmd, params=None, pump=True, **fields):
        fields.setdefault("project", self.project)
        answer = {}

        def send():
            answer["response"] = client.request(cmd, params, home=self.home, **fields)

        thread = threading.Thread(target=send)
        thread.start()
        while thread.is_alive():
            if pump:
                self.app._pump(0.01)
            else:
                thread.join(0.01)
        return answer["response"]

    def ok(self, cmd, params=None, **fields):
        response = self.call(cmd, params, **fields)
        if not response["ok"]:
            raise AssertionError(f"{cmd} failed: {json.dumps(response['error'], indent=2)}")
        return response["result"]

    def error(self, cmd, params=None, **fields):
        response = self.call(cmd, params, **fields)
        if response["ok"]:
            raise AssertionError(f"{cmd} succeeded: {json.dumps(response['result'], indent=2)}")
        return response["error"]

    @property
    def design(self):
        return self.app.activeProduct
