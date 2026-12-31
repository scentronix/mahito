// Through all in components that stand away from the origin: moved, turned, in another one, twice, and with a joint.
const all = () => F.ThroughAllExtentDefinition.create(), against = (i) => i.setAllExtent(F.ExtentDirections.NegativeExtentDirection)
const placed = (x, turn = 0) => {
  const m = C.Matrix3D.create(); m.setToRotation(turn, C.Vector3D.create(0, 1, 0), point(0, 0, 0))
  m.translation = C.Vector3D.create(x, 0, 0)
  return m
}
// A plate, and a sketch on its top with a hole to be.
const plate = (c) => {
  const s = c.sketches.add(c.xYConstructionPlane); rect(s, -1.5, -1.5, 1.5, 1.5)
  const body = c.features.extrudeFeatures.addSimple(prof(s), value(2), NEW).bodies.item(0), on = c.sketches.addWithoutEdges(flat(body, "z", true))
  on.sketchCurves.sketchCircles.addByCenterRadius(on.modelToSketchSpace(point(0.5, 0, 2)), 0.21)
  return { body, on }
}
// Fusion finds nothing to cut away from the origin, so the part goes there for as long as the cut takes. That undoes what
// joints were driven to, so they are driven again. A part that is grounded to its parent Fusion puts back by itself.
const cut = (o, { body, on }, extent, drive = () => {}) => {
  const list = body.parentComponent.features.extrudeFeatures, input = list.createInput(prof(on), CUT), was = o.transform2
  extent(input); input.participantBodies = [body]
  o.transform2 = C.Matrix3D.create(); list.add(input); drive()
  const is = o.transform2.asArray(); if (was.asArray().some((v, i) => Math.abs(v - is[i]) > 1e-9)) { o.transform2 = was; drive() }
}
const moved = root.occurrences.addNewComponent(placed(5)); cut(moved, plate(moved.component), against)
const turned = root.occurrences.addNewComponent(placed(12, 1.1)); cut(turned, plate(turned.component), (i) => i.setTwoSidesExtent(all(), all()))
const outer = root.occurrences.addNewComponent(placed(20)), inner = outer.component.occurrences.addNewComponent(placed(5, 0.7))
const deep = inner.createForAssemblyContext(outer); cut(deep, plate(inner.component), against)
const twice = root.occurrences.addNewComponent(placed(35)), again = plate(twice.component)
const other = root.occurrences.addExistingComponent(twice.component, placed(42)); cut(twice, again, against)
// The lid stays as far open as it was, also after a cut in what it turns on and in a part of its own.
const base = root.occurrences.addNewComponent(placed(50)), lid = root.occurrences.addNewComponent(placed(60)), below = plate(base.component), above = plate(lid.component)
const knob = lid.component.occurrences.addNewComponent(placed(4)), small = plate(knob.component)
const top = (o, { body }) => F.JointGeometry.createByPlanarFace(flat(body, "z", true).createForAssemblyContext(o), null, F.JointKeyPointTypes.CenterKeyPoint)
const input = root.joints.createInput(top(lid, above), top(base, below)); input.setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection)
const hinge = root.joints.add(input), open = () => { hinge.jointMotion.rotationValue = 0.6 }; open()
cut(base, below, against, open); const held = knob.createForAssemblyContext(lid); cut(held, small, against, open)
return [moved, turned, deep, twice, other, base, lid, held].map((o) => measureBody(o.bRepBodies.item(0)))
