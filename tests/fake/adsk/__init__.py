"""A small stand-in for Fusion's `adsk` package: enough of its shape, and of its odd ways with
commands, events and undo, to run Mahito's add-in without Fusion."""


def doEvents():
    from . import core

    core.Application.get().turns += 1
