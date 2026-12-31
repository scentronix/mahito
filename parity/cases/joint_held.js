// Which part of a joint moves, by what holds the two, and what is held without being asked.
const out = {}, at = (o) => { const t = o.transform2.translation; return [t.x, t.y, t.z] }
const shift = (x, y, z = 0) => { const m = C.Matrix3D.create(); m.translation = vector(x, y, z); return m }
const part = (x, y, to = root) => {
  const o = to.occurrences.addNewComponent(shift(x, y)), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
  rect(s, 0, 0, 3, 2); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW)
  return o
}
// The bottom of one on the top of the other.
const side = (o, high) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", high), null, F.JointKeyPointTypes.CenterKeyPoint)
const join = (one, two) => { const i = root.joints.createInput(side(one, false), side(two, true)); i.setAsRigidJointMotion(); return root.joints.add(i) }

// The first part of every component is grounded, and a copy if its source is at that moment.
const first = part(-20, 0), second = part(-20, 5), nest = root.occurrences.addNewComponent(shift(-20, 10)).component
out.first = [first, second, part(0, 0, nest), part(5, 0, nest)].map((o) => o.isGroundToParent)
const copies = [root.occurrences.addExistingComponent(first.component, shift(-30, 0)), root.occurrences.addExistingComponent(second.component, shift(-30, 5))]
first.isGroundToParent = false
copies.push(root.occurrences.addExistingComponent(first.component, shift(-40, 0)))
out.copies = copies.map((o) => o.isGroundToParent)
// It goes back to where it was put when it is grounded.
second.transform2 = shift(-7, -8, 9)
out.moved = [at(second), at({ transform2: second.initialTransform })]
second.isGroundToParent = true
out.moved.push(at(second))

const HOLD = { free: () => {}, parent: (o) => { o.isGroundToParent = true }, pinned: (o) => { o.isGrounded = true } }
let row = 0
for (const [a, hold] of Object.entries(HOLD)) for (const [b, too] of Object.entries(HOLD)) {
  const one = part(8, row += 10), two = part(0, row)
  hold(one); too(two)
  let how
  try { how = join(one, two).healthState } catch { how = "refused" }
  out[`${a} on ${b}`] = [at(one), at(two), how]
}
// Held after the joint is there: pinned it still follows, grounded it does not.
for (const [name, hold] of [["pinned later", (o) => HOLD.pinned(o[0])], ["grounded later", (o) => HOLD.parent(o[0])], ["both later", (o) => o.forEach(HOLD.parent)]]) {
  const parts = [part(8, row += 10), part(0, row)], j = join(...parts), seen = out[name] = []
  hold(parts); seen.push(...parts.map(at), j.healthState)
  j.offset.expression = "20 mm"; seen.push(...parts.map(at), j.healthState)
}
// Of three in a row the last is held, so what is joined to the first comes to it.
const [a, b, c] = [part(0, row += 10), part(8, row), part(16, row)]
a.isGroundToParent = true
join(b, a); join(b, c)
out.row = [a, b, c].map(at)
return out
