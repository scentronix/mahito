# A tool, a facing operation, a toolpath, and how long generating takes.
import adsk.core, adsk.fusion, adsk.cam, time, traceback
app = adsk.core.Application.get()
doc = app.activeDocument
out = {}
try:
    cam = adsk.cam.CAM.cast(doc.products.itemByProductType("CAMProductType"))
    setup = cam.setups.itemByName("probe setup")
    mgr = adsk.cam.CAMManager.get()
    libs = mgr.libraryManager.toolLibraries
    url = adsk.core.URL.create("systemlibraryroot://Samples/Milling Tools (Metric).json")
    lib = libs.toolLibraryAtURL(url)
    out["tools"] = lib.count
    query = lib.createQuery()
    query.criteria.add("tool_type", adsk.core.ValueInput.createByString("face mill"))
    found = query.execute()
    out["face_mills"] = [(r.tool.parameters.itemByName("tool_description").value.value, r.tool.parameters.itemByName("tool_diameter").value.value) for r in found][:8]
    tool = found[0].tool
    oi = setup.operations.createInput("face")
    oi.tool = tool
    oi.displayName = "face top"
    op = setup.operations.add(oi)
    out["op"] = {"name": op.name, "strategy": op.strategy, "hasToolpath": op.hasToolpath, "valid": op.isToolpathValid, "state": op.operationState, "type": op.objectType}
    out["op_attrs"] = [n for n in dir(op) if not n.startswith("_")]
    t = time.time()
    future = cam.generateToolpath(op)
    n = 0
    while not future.isGenerationCompleted and time.time() - t < 60:
        adsk.doEvents()
        n += 1
    out["generate"] = {"ms": round((time.time() - t) * 1000), "spins": n, "done": future.isGenerationCompleted, "ops": future.numberOfOperations, "completed": future.numberOfCompleted}
    out["after"] = {"hasToolpath": op.hasToolpath, "valid": op.isToolpathValid, "state": op.operationState, "warning": op.hasWarning, "error": op.error if hasattr(op, "error") else None, "generating": op.isGenerating}
    try:
        mt = cam.getMachiningTime(op, 1.0, 1.0, 5.0)
        out["time"] = {"machining_s": mt.machiningTime, "rapid_cm": mt.rapidDistance, "feed_cm": mt.feedDistance, "tool_changes": mt.toolChangeCount, "total_cm": mt.totalFeedTime}
    except Exception as e:
        out["time_error"] = repr(e)
except Exception:
    out["error"] = traceback.format_exc()
result = out
