// A joint whose first part is pinned before it afterwards, with the timeline rolled back: the other part comes to that
// one, and stays when it is let go at the end. One more is driven, which rolling the timeline undoes.
const shift = (x, y) => { const m = C.Matrix3D.create(); m.translation = vector(x, y, 0); return m }
const part = (x, y, size) => {
  const o = root.occurrences.addNewComponent(shift(x, y)), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
  rect(s, 0, 0, size, 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW); o.isGroundToParent = false
  return o
}
const side = (o, high) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", high), null, F.JointKeyPointTypes.CenterKeyPoint)
const join = (one, two) => { const i = root.joints.createInput(side(one, false), side(two, true)); i.setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection); return root.joints.add(i) }
part(-50, 0, 1)
const post = part(0, 0, 2), arm = part(5, 0, 3), turn = join(arm, post)
const pairs = [true, false].map((stays, i) => {
  const a = part(0, 10 + 10 * i, 2), b = part(5, 10 + 10 * i, 3), j = join(b, a)
  j.timelineObject.rollTo(true); b.isGrounded = true; design.timeline.moveToEnd()
  if (!stays) b.isGrounded = false
  return [a, b, j]
})
turn.jointMotion.rotationValue = 0.5
return pairs.map(([a, b, j]) => [a.transform2.asArray(), b.transform2.asArray(), j.healthState, b.isGrounded])
  .concat([[turn.jointMotion.rotationValue, arm.transform2.asArray()]])
