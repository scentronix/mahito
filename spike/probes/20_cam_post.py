# Post libraries: what is there, and whether an NC program posts with a config straight from Fusion's library.
import adsk.core, adsk.fusion, adsk.cam, time, traceback, os
app = adsk.core.Application.get()
doc = app.activeDocument
out = {}
try:
    cam = adsk.cam.CAM.cast(doc.products.itemByProductType("CAMProductType"))
    setup = cam.setups.item(0)
    out["setup"] = setup.name
    mgr = adsk.cam.CAMManager.get()
    posts = mgr.libraryManager.postLibrary
    out["locations"] = {}
    for name in ("Fusion360LibraryLocation", "LocalLibraryLocation", "CloudLibraryLocation", "ExternalLibraryLocation", "NetworkLibraryLocation"):
        loc = getattr(adsk.cam.LibraryLocations, name, None)
        if loc is None:
            continue
        try:
            t = time.time()
            q = posts.createQuery(loc)
            found = q.execute()
            out["locations"][name] = {"count": len(found), "ms": round((time.time() - t) * 1000), "url": posts.urlByLocation(loc).toString()}
        except Exception as e:
            out["locations"][name] = repr(e)[:200]
    q = posts.createQuery(adsk.cam.LibraryLocations.Fusion360LibraryLocation)
    q.capability = adsk.cam.PostCapabilities.Milling
    found = q.execute()
    out["milling"] = len(found)
    out["sample"] = [(c.vendor, c.description, c.extension, c.url.toString() if hasattr(c, "url") else None) for c in found[:12]]
    out["config_attrs"] = [n for n in dir(found[0]) if not n.startswith("_")] if found else []
    out["fanuc"] = [(c.vendor, c.description, c.extension) for c in found if "fanuc" in c.description.lower()][:6]
    out["grbl"] = [(c.vendor, c.description, c.extension) for c in found if "grbl" in c.description.lower()][:6]
except Exception:
    out["error"] = traceback.format_exc()
result = out
