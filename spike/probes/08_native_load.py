# Probe: does Fusion's bundled Python load Mahito's native engine, and does a Psychoscript program
# reach the real API through it?
import sys, os, json, time, threading
engine_dir = os.path.expanduser("~/.mahito/spike-engine")
if engine_dir not in sys.path:
    sys.path.insert(0, engine_dir)
import _mahito
main_thread = threading.current_thread().name

def roots():
    design = adsk.fusion.Design.cast(app.activeProduct)
    return {"app": app, "ui": ui, "doc": app.activeDocument, "design": design,
            "root": design.rootComponent if design else None, "cam": None}

def run_script(source, **options):
    return json.loads(_mahito.run(source, roots(), {"core": adsk.core, "fusion": adsk.fusion, "cam": adsk.cam},
                                  json.dumps(options)))

result = {
    "engine": _mahito.__version__,
    "file": _mahito.__file__,
    "thread": main_thread,
    "read_only": run_script('return { version: app.version, bodies: root.bRepBodies.count, first: root.bRepBodies.item(0), plane: root.xYConstructionPlane.name, op: adsk.fusion.FeatureOperations.NewBodyFeatureOperation, timeline: design.timeline.count }'),
}
