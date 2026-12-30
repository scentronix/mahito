# How long an operation still says it is generating after the future says it is done.
import adsk.core, adsk.fusion, adsk.cam, time
app = adsk.core.Application.get()
doc = app.activeDocument
cam = adsk.cam.CAM.cast(doc.products.itemByProductType("CAMProductType"))
ops = [o for o in cam.allOperations]
targets = adsk.core.ObjectCollection.create()
for o in ops:
    targets.add(o)
t = time.time()
future = cam.generateToolpath(targets)
while not future.isGenerationCompleted:
    adsk.doEvents()
done = time.time() - t
at_done = [(o.name, o.hasToolpath, o.isToolpathValid, o.isGenerating, o.operationState, o.generatingProgress) for o in ops]
while any(o.isGenerating for o in ops) and time.time() - t < 20:
    adsk.doEvents()
    time.sleep(0.002)
settled = time.time() - t
result = {"done_ms": round(done * 1000), "settled_ms": round(settled * 1000), "at_done": at_done,
          "after": [(o.name, o.hasToolpath, o.isToolpathValid, o.isGenerating, o.operationState, o.generatingProgress) for o in ops]}
