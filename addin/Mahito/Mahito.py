"""Mahito's add-in for Autodesk Fusion.

Fusion calls `run` when the add-in starts and `stop` when it ends. The rest is in
`mahito_fusion.py` next to this file and in the native module under `lib`.
"""

import os
import sys
import traceback

_HERE = os.path.dirname(os.path.abspath(__file__))
_addin = None


def run(context):
    global _addin
    try:
        for path in (os.path.join(_HERE, "lib"), _HERE):
            if path not in sys.path:
                sys.path.insert(0, path)
        import mahito_fusion

        if _addin is None:
            _addin = mahito_fusion.Addin()
            _addin.start()
    except Exception:
        _addin = None
        _report(traceback.format_exc())


def stop(context):
    global _addin
    try:
        if _addin is not None:
            _addin.stop()
    except Exception:
        _report(traceback.format_exc())
    finally:
        _addin = None


def _report(text):
    """Leaves a note the command line reads: a dialog would block Fusion while it starts."""
    try:
        home = os.environ.get("MAHITO_HOME") or os.path.join(os.path.expanduser("~"), ".mahito")
        os.makedirs(home, exist_ok=True)
        with open(os.path.join(home, "addin-error.txt"), "w", encoding="utf-8") as note:
            note.write(text)
    except OSError:
        pass
