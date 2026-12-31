// A pin that is let go after a joint, which stays as it was; and copies whose source is in another component.
const at = (o) => { const a = o.transform2.asArray(); return [a[3], a[7], a[11], a[0], a[1]] }
const shift = (x, y, z = 0, angle = 0) => { const m = C.Matrix3D.create(); m.setToRotation(angle * Math.PI / 180, vector(0, 0, 1), point(0, 0, 0)); m.translation = vector(x, y, z); return m }
const part = (place, to = root) => {
  const o = to.occurrences.addNewComponent(place), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
  rect(s, 0, 0, 3, 2); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW)
  return o
}
const side = (o, high) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", high), null, F.JointKeyPointTypes.CenterKeyPoint)
const join = (one, two) => { const i = root.joints.createInput(side(one, false), side(two, true)); i.setAsRigidJointMotion(); return root.joints.add(i) }
const out = {}
part(shift(-20, 0))
const a = part(shift(0, 50)), b = part(shift(5, 50)), c = part(shift(10, 50))
b.isGroundToParent = true; a.isGrounded = true
const j = join(b, a); out.held = [at(b), at(a), j.healthState]
a.isGrounded = false; out.letGo = [at(b), at(a), j.healthState]
join(c, a); out.next = [at(b), at(a), at(c), j.healthState]
const nest = root.occurrences.addNewComponent(shift(0, 80, 0, 90)).component, inner = part(shift(3, 0), nest)
const copy = root.occurrences.addExistingComponent(inner.component, shift(0, 0))
const other = root.occurrences.addNewComponent(shift(0, 95)).component, first = other.occurrences.addExistingComponent(a.component, shift(1, 1))
out.copies = [at(copy), copy.isGroundToParent, at(first), first.isGroundToParent]
return out
