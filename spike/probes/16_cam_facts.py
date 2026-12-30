# What the CAM product looks like from the API: how it comes into being, what it lists.
import adsk.core, adsk.fusion, adsk.cam
app = adsk.core.Application.get()
ui = app.userInterface
doc = app.activeDocument
out = {"doc": doc.name, "workspace_before": ui.activeWorkspace.id}
def product(kind):
    try:
        return doc.products.itemByProductType(kind)
    except RuntimeError as e:
        return None
out["cam_before"] = product("CAMProductType") is not None
out["products"] = [p.productType for p in doc.products]
out["workspaces"] = [w.id for w in ui.workspaces if w.isValid and ("CAM" in w.id or "Solid" in w.id)]
result = out
