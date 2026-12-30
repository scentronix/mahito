# A setup, a tool from the sample library and a facing operation, by plain API calls.
import adsk.core, adsk.fusion, adsk.cam, time, traceback
app = adsk.core.Application.get()
doc = app.activeDocument
out = {}
try:
    cam = adsk.cam.CAM.cast(doc.products.itemByProductType("CAMProductType"))
    design = adsk.fusion.Design.cast(doc.products.itemByProductType("DesignProductType"))
    body = design.rootComponent.bRepBodies.itemByName("plate")
    setups = cam.setups
    si = setups.createInput(adsk.cam.OperationTypes.MillingOperation)
    si.models = [body]
    setup = setups.add(si)
    setup.name = "probe setup"
    out["setup"] = setup.name
    out["stockMode"] = setup.stockMode
    out["setup_params"] = [p.name for p in setup.parameters][:400]
    mgr = adsk.cam.CAMManager.get()
    libs = mgr.libraryManager.toolLibraries
    root_url = libs.urlByLocation(adsk.cam.LibraryLocations.Fusion360LibraryLocation)
    out["fusion_lib_root"] = root_url.toString()
    out["child_folders"] = [u.toString() for u in libs.childFolderURLs(root_url)]
    out["child_assets"] = [u.toString() for u in libs.childAssetURLs(root_url)][:40]
    out["strategies"] = [s.name for s in setup.operations.compatibleStrategies][:200]
except Exception:
    out["error"] = traceback.format_exc()
result = out
