# Probe: the whole loop. A Psychoscript program edits the design inside one Fusion command.
# A script that succeeds commits as one undo step; one that throws rolls everything back.
import time, traceback
SCRIPT_CMD = "MahitoSpikeScript"
script_job = {}
script_handlers = []

class ScriptExec(adsk.core.CommandEventHandler):
    def notify(self, args):
        try:
            outcome = run_script(script_job["source"])
            script_job["outcome"] = outcome
            if not outcome["ok"] or script_job.get("probe"):
                args.executeFailed = True
                args.executeFailedMessage = "mahito: " + (outcome.get("error", {}).get("message", "probe run discarded"))
        except BaseException:
            script_job["crash"] = traceback.format_exc()
            args.executeFailed = True

class ScriptCreated(adsk.core.CommandCreatedEventHandler):
    def notify(self, args):
        h = ScriptExec()
        args.command.execute.add(h)
        script_handlers.append(h)

old = ui.commandDefinitions.itemById(SCRIPT_CMD)
if old:
    old.deleteMe()
script_def = ui.commandDefinitions.addButtonDefinition(SCRIPT_CMD, "Mahito Script", "Runs a Mahito script")
sc = ScriptCreated()
script_def.commandCreated.add(sc)
script_handlers.append(sc)

def run_in_command(source, probe=False):
    script_job.clear()
    script_job.update({"source": source, "probe": probe})
    before = snapshot()
    t = time.time()
    try:
        ret = app.executeTextCommand("Commands.Start " + SCRIPT_CMD)
    except RuntimeError as e:
        ret = "raised: " + str(e)
    return {"returned": ret, "ms": round((time.time() - t) * 1000, 1), "before": before, "after": snapshot(),
            "outcome": script_job.get("outcome"), "crash": script_job.get("crash")}

GOOD = '''
const sketch = root.sketches.add(root.xYConstructionPlane)
sketch.name = "mahito plate"
sketch.sketchCurves.sketchLines.addTwoPointRectangle(point(10, 0, 0), point(10 + mm(40), mm(25), 0))
const extrudes = root.features.extrudeFeatures
const input = extrudes.createInput(sketch.profiles.item(0), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
input.setDistanceExtent(false, value("6 mm"))
const feature = extrudes.add(input)
const body = feature.bodies.item(0)
body.name = "plate"
return { feature: feature.name, body, volume_cm3: body.volume, faces: body.faces.count }
'''
BAD = GOOD.replace('return {', 'root.sketches.add("not a plane")\nreturn {')

report = {}
report["good"] = run_in_command(GOOD)
t = time.time()
app.executeTextCommand("Commands.Start UndoCommand")
report["after_one_undo"] = snapshot()
report["bad"] = run_in_command(BAD)
report["probe"] = run_in_command(GOOD, probe=True)
report["denied"] = run_in_command('return app.executeTextCommand("Commands.Start UndoCommand")')
report["typo"] = run_in_command('return root.sketchs.count')
result = report
