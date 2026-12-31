// Where copies of a part are: with an identity matrix where the first one is, and otherwise where the matrix says. One
// that is put in the origin afterwards has to be there after a push too, with the joint before it still turned.
const deg = Math.PI / 180
const shift = (x, y, z, angle = 0) => { const m = C.Matrix3D.create(); m.setToRotation(angle * deg, vector(0, 0, 1), point(0, 0, 0)); m.translation = vector(x, y, z); return m }
const part = (place, x, to = root) => {
  const o = to.occurrences.addNewComponent(place), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
  rect(s, 0, 0, x, 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW)
  return o
}
const side = (o, high) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", high), null, F.JointKeyPointTypes.CenterKeyPoint)
const join = (one, two) => { const i = root.joints.createInput(side(one, false), side(two, true)); i.setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection); return root.joints.add(i) }
const post = part(shift(0, 20, 0), 2), arm = part(shift(5, 20, 0), 4)
const turn = join(arm, post)
const first = part(shift(1, 2, 3, 40), 3)
const same = root.occurrences.addExistingComponent(first.component, shift(0, 0, 0))
const other = root.occurrences.addExistingComponent(first.component, shift(5, 0, 1, -23))
const nest = root.occurrences.addNewComponent(shift(0, -20, 0, 90)).component, inner = part(shift(1, 2, 3, 40), 3, nest)
const nested = nest.occurrences.addExistingComponent(inner.component, shift(0, 0, 0))
const origin = root.occurrences.addExistingComponent(first.component, shift(9, 9, 9))
const last = part(shift(0, 40, 0), 1)
origin.timelineObject.rollTo(false); origin.initialTransform = shift(0, 0, 0); design.timeline.moveToEnd()
turn.jointMotion.rotationValue = 28.6 * deg // rolling the timeline undoes it
return [post, arm, first, same, other, inner, nested, origin, last].map((o) => o.transform2.asArray())
