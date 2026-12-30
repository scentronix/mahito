# Probe: facts the real add-in depends on.
out = {}
def attempt(name, fn):
    try:
        out[name] = fn()
    except BaseException as e:
        out[name] = "ERR " + type(e).__name__ + ": " + str(e)[:200]
doc = app.activeDocument
design = adsk.fusion.Design.cast(app.activeProduct)
attempt("activeCommand", lambda: ui.activeCommand)
attempt("scripts_members", lambda: [m for m in dir(app.scripts) if not m.startswith("_")])
attempt("script_members", lambda: [m for m in dir(adsk.core.Script) if not m.startswith("_")])
attempt("doc", lambda: {"name": doc.name, "isSaved": doc.isSaved, "isModified": doc.isModified, "dataFile": str(doc.dataFile), "type": doc.objectType, "version": getattr(doc, "version", None)})
attempt("documents", lambda: [d.name for d in app.documents])
attempt("products", lambda: [p.productType for p in doc.products])
attempt("designType", lambda: design.designType)
attempt("units", lambda: design.unitsManager.defaultLengthUnits)
attempt("workspace", lambda: ui.activeWorkspace.id)
attempt("camera", lambda: [m for m in dir(app.activeViewport.camera) if not m.startswith("_")])
attempt("viewport", lambda: [m for m in dir(app.activeViewport) if not m.startswith("_")])
tl = design.timeline
attempt("timeline_item", lambda: [m for m in dir(tl.item(0)) if not m.startswith("_")])
attempt("tl0", lambda: {"name": tl.item(0).name, "health": tl.item(0).healthState, "entity": tl.item(0).entity.objectType, "msg": tl.item(0).errorOrWarningMessage})
attempt("markerPosition", lambda: tl.markerPosition)
attempt("userParams", lambda: design.userParameters.count)
attempt("allParams", lambda: design.allParameters.count)
attempt("param0", lambda: {k: getattr(design.allParameters.item(0), k) for k in ("name", "expression", "value", "unit", "comment")})
b = design.rootComponent.bRepBodies.item(0)
attempt("bbox", lambda: [b.boundingBox.minPoint.asArray(), b.boundingBox.maxPoint.asArray()])
attempt("body", lambda: {"material": b.material.name, "isSolid": b.isSolid, "visible": b.isVisible, "token": len(b.entityToken), "phys": [b.physicalProperties.mass, b.physicalProperties.centerOfMass.asArray()]})
attempt("userName", lambda: bool(app.userName))
attempt("isOffLine", lambda: app.isOffLine)
attempt("doc_members", lambda: [m for m in dir(doc) if not m.startswith("_")])
attempt("design_members", lambda: [m for m in dir(design) if not m.startswith("_")][:80])
result = out
