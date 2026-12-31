// Cuts in a part that has a copy in a part older than itself: an extrusion, a revolve, a sweep and two holes.
const at = (x) => { const m = C.Matrix3D.create(); m.translation = C.Vector3D.create(x, 0, 0); return m }
const older = root.occurrences.addNewComponent(at(5)), part = root.occurrences.addNewComponent(at(0)), c = part.component, X = c.features
const drawn = c.sketches.add(c.xYConstructionPlane); rect(drawn, -2, -1, 2, 1)
const plate = X.extrudeFeatures.addSimple(prof(drawn), value(1), NEW).bodies.item(0)
const copy = older.component.occurrences.addExistingComponent(c, at(3)).createForAssemblyContext(older)
const cut = (list, input, set) => { set(input); return list.add(input) }
const round = (x, r) => { const s = c.sketches.add(c.xYConstructionPlane); circle(s, x, 0, r); return prof(s) }
cut(X.extrudeFeatures, X.extrudeFeatures.createInput(round(-1.5, 0.3), CUT), (i) => i.setDistanceExtent(false, value(0.6)))
const slot = c.sketches.add(c.xYConstructionPlane); rect(slot, -0.9, 0.2, -0.5, 0.5)
cut(X.revolveFeatures, X.revolveFeatures.createInput(prof(slot), c.xConstructionAxis, CUT), (i) => i.setAngleExtent(false, value("200 deg")))
const up = c.sketches.add(c.xZConstructionPlane), to = (z) => up.modelToSketchSpace(point(0.2, 0, z)), way = line(up, to(0), to(0.7))
cut(X.sweepFeatures, X.sweepFeatures.createInput(round(0.2, 0.2), X.createPath(way, false), CUT), () => {})
for (const [x, extent] of [[0.9, (i) => i.setDistanceExtent(value(0.5))], [1.5, (i) => i.setAllExtent(F.ExtentDirections.PositiveExtentDirection)]]) {
  const s = c.sketches.addWithoutEdges(flat(plate, "z", true)), where = s.sketchPoints.add(s.modelToSketchSpace(point(x, 0, 1)))
  cut(X.holeFeatures, X.holeFeatures.createSimpleInput(value(0.4)), (i) => { i.setPositionBySketchPoint(where); extent(i) })
}
return [part, copy].map((o) => measureBody(o.bRepBodies.item(0)))
