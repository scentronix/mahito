"""A small stand-in for Fusion's `adsk` package, for testing Mahito without Fusion.

It is hand-written to behave like the real API where Mahito depends on it, and to be shaped like
it: SWIG-style classes in `adsk.core`, `adsk.fusion` and `adsk.cam`, properties attached after each class,
`cast` as a lambda, enumerations as classes of integers, strict argument types. It is not derived
from Autodesk's files and models only a few dozen classes.
"""

from . import cam, core, fusion  # noqa: F401


def doEvents():
    """Lets Fusion's event loop turn once: what a wait for a toolpath spins on."""
    cam._do_events()
