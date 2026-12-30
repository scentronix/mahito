# Bring the CAM product into being by visiting the Manufacture workspace, then come back.
import adsk.core, adsk.fusion, adsk.cam, time
app = adsk.core.Application.get()
ui = app.userInterface
doc = app.activeDocument
out = {}
t = time.time()
ui.workspaces.itemById("CAMEnvironment").activate()
out["activate_ms"] = round((time.time() - t) * 1000)
def product(kind):
    try:
        return doc.products.itemByProductType(kind)
    except RuntimeError:
        return None
cam = adsk.cam.CAM.cast(product("CAMProductType"))
out["cam"] = cam is not None
if cam:
    out["setups"] = cam.setups.count
    out["generic_posts"] = cam.genericPostFolder
    out["personal_posts"] = cam.personalPostFolder
    out["ncPrograms"] = cam.ncPrograms.count
    out["attrs"] = [n for n in dir(cam) if not n.startswith("_")]
t = time.time()
ui.workspaces.itemById("FusionSolidEnvironment").activate()
out["back_ms"] = round((time.time() - t) * 1000)
out["workspace_after"] = ui.activeWorkspace.id
out["cam_after_back"] = product("CAMProductType") is not None
out["active_product"] = app.activeProduct.productType
result = out
