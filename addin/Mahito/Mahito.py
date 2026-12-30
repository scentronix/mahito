"""Fusion loads an add-in as a Python file, and calls `run` and `stop` in it. They pass that on to
`_mahito`, the native module under `lib`, which is the add-in."""

import os
import sys
import traceback

LIB = os.path.join(os.path.dirname(os.path.abspath(__file__)), "lib")


def run(context):
    try:
        if LIB not in sys.path:
            sys.path.insert(0, LIB)
        import _mahito

        _mahito.start()
    except BaseException:  # a panic in the module is no Exception
        note(traceback.format_exc())


def stop(context):
    try:
        if "_mahito" in sys.modules:
            sys.modules["_mahito"].stop()
    except BaseException:
        note(traceback.format_exc())


def note(text):
    """Leaves what went wrong where `ma` finds it: a dialog would block Fusion while it starts."""
    home = os.environ.get("MAHITO_HOME") or os.path.join(os.path.expanduser("~"), ".mahito")
    try:
        os.makedirs(home, exist_ok=True)
        with open(os.path.join(home, "addin-error.txt"), "w", encoding="utf-8") as file:
            file.write(text)
    except OSError:
        pass
