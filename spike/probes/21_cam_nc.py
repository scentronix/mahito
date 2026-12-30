# An NC program posted with a config taken straight from Fusion's library, into a folder we choose.
import adsk.core, adsk.fusion, adsk.cam, time, traceback, os
app = adsk.core.Application.get()
doc = app.activeDocument
out = {}
folder = OUT_FOLDER
try:
    cam = adsk.cam.CAM.cast(doc.products.itemByProductType("CAMProductType"))
    setup = cam.setups.item(0)
    future = cam.generateAllToolpaths(True)
    t = time.time()
    while not future.isGenerationCompleted and time.time() - t < 60:
        adsk.doEvents()
    out["generated"] = [(o.name, o.hasToolpath, o.isToolpathValid) for o in setup.allOperations]
    mgr = adsk.cam.CAMManager.get()
    posts = mgr.libraryManager.postLibrary
    q = posts.createQuery(adsk.cam.LibraryLocations.Fusion360LibraryLocation)
    q.capability = adsk.cam.PostCapabilities.Milling
    found = q.execute()
    exact = [c for c in found if c.description.lower() in ("fanuc", "grbl", "rs-274d")]
    out["exact"] = [(c.vendor, c.description, c.version) for c in exact]
    config = next(c for c in found if c.description.lower() == "fanuc")
    ni = cam.ncPrograms.createInput()
    ni.displayName = "probe program"
    out["nc_params"] = [(p.name, str(getattr(p.value, "value", None))[:80]) for p in ni.parameters]
    ni.parameters.itemByName("nc_program_filename").value.value = "probe"
    ni.parameters.itemByName("nc_program_openInEditor").value.value = False
    ni.parameters.itemByName("nc_program_output_folder").value.value = folder
    ni.operations = [setup]
    program = cam.ncPrograms.add(ni)
    out["program"] = program.name
    try:
        program.postConfiguration = config
        out["direct_config"] = True
    except Exception as e:
        out["direct_config"] = repr(e)[:300]
    options = adsk.cam.NCProgramPostProcessOptions.create()
    out["options_attrs"] = [n for n in dir(options) if not n.startswith("_")]
    t = time.time()
    ok = program.postProcess(options)
    out["posted"] = {"ok": ok, "ms": round((time.time() - t) * 1000)}
    out["files"] = sorted(os.listdir(folder)) if os.path.isdir(folder) else None
    out["program_attrs"] = [n for n in dir(program) if not n.startswith("_")]
except Exception:
    out["error"] = traceback.format_exc()
result = out
