# Define a hidden command whose execute handler builds two boxes (four timeline items), and
# optionally marks the execution failed. Probes: is that one undo step, and does a failed
# execute roll everything back?
import adsk.core, adsk.fusion, traceback, time
app = adsk.core.Application.get()
ui = app.userInterface
CMD_ID = "MahitoSpikeTxn"
txn_state = {}
txn_handlers = []

def make_box(root, size):
    sk = root.sketches.add(root.xYConstructionPlane)
    sk.sketchCurves.sketchLines.addTwoPointRectangle(
        adsk.core.Point3D.create(0, 0, 0), adsk.core.Point3D.create(size, size, 0))
    prof = sk.profiles.item(0)
    ext = root.features.extrudeFeatures
    inp = ext.createInput(prof, adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
    inp.setDistanceExtent(False, adsk.core.ValueInput.createByReal(size))
    return ext.add(inp)

def snapshot():
    design = adsk.fusion.Design.cast(app.activeProduct)
    return {"timeline": design.timeline.count, "bodies": design.rootComponent.bRepBodies.count,
            "sketches": design.rootComponent.sketches.count}

class Exec(adsk.core.CommandEventHandler):
    def notify(self, args):
        try:
            txn_state["events"].append("execute")
            root = adsk.fusion.Design.cast(app.activeProduct).rootComponent
            make_box(root, 2)
            make_box(root, 3)
            txn_state["during"] = snapshot()
            if txn_state.get("job") == "fail":
                args.executeFailed = True
                args.executeFailedMessage = "mahito spike: failing on purpose"
        except BaseException:
            txn_state["error"] = traceback.format_exc()

class Destroy(adsk.core.CommandEventHandler):
    def notify(self, args):
        txn_state["events"].append("destroy")
        txn_state["done"] = time.time()

class Created(adsk.core.CommandCreatedEventHandler):
    def notify(self, args):
        try:
            txn_state["events"].append("created")
            cmd = args.command
            e, d = Exec(), Destroy()
            cmd.execute.add(e)
            cmd.destroy.add(d)
            txn_handlers.extend([e, d])
        except BaseException:
            txn_state["error"] = traceback.format_exc()

old = ui.commandDefinitions.itemById(CMD_ID)
if old:
    old.deleteMe()
cmd_def = ui.commandDefinitions.addButtonDefinition(CMD_ID, "Mahito Spike Txn", "Mahito spike transaction probe")
created = Created()
cmd_def.commandCreated.add(created)
txn_handlers.append(created)

def start(job):
    txn_state.clear()
    txn_state.update({"job": job, "events": [], "before": snapshot(), "started": time.time()})
    cmd_def.execute()

result = {"defined": cmd_def.id, "state": snapshot()}
