"""Mahito's add-in for Autodesk Fusion.

Fusion calls `run` when the add-in starts and `stop` when it ends. Everything else lives in the
`mahito_addin` package next to this file; the script engine is the native module under `lib`.
"""

import os
import sys
import traceback

_HERE = os.path.dirname(os.path.abspath(__file__))


def _load():
    for path in (os.path.join(_HERE, "lib"), _HERE):
        if path not in sys.path:
            sys.path.insert(0, path)
    from mahito_addin import host

    return host


def run(context):
    try:
        _load().start()
    except Exception:
        _report(traceback.format_exc())


def stop(context):
    try:
        _load().stop()
    except Exception:
        _report(traceback.format_exc())


def _report(text):
    """A start-up failure must not block Fusion with a dialog: it goes to Fusion's log and to a
    file the command line reads."""
    try:
        home = os.environ.get("MAHITO_HOME") or os.path.join(os.path.expanduser("~"), ".mahito")
        os.makedirs(home, exist_ok=True)
        with open(os.path.join(home, "addin-error.txt"), "w", encoding="utf-8") as out:
            out.write(text)
    except OSError:
        pass
    try:
        import adsk.core

        adsk.core.Application.get().log("Mahito failed to start:\n" + text)
    except Exception:
        pass
