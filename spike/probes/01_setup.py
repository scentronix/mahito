# Open a fresh design to probe in and report the starting state.
import adsk.core, adsk.fusion, adsk.cam, traceback
app = adsk.core.Application.get()
ui = app.userInterface
doc = app.documents.add(adsk.core.DocumentTypes.FusionDesignDocumentType)
design = adsk.fusion.Design.cast(app.activeProduct)
root = design.rootComponent
result = {
    "doc": doc.name,
    "designType": design.designType,
    "timeline": design.timeline.count,
    "bodies": root.bRepBodies.count,
    "workspace": ui.activeWorkspace.id if ui.activeWorkspace else None,
    "documents": app.documents.count,
}
