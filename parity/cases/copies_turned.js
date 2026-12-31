// Where copies are when they or what they are in are turned: Fusion does not take the matrix as it is then. In
// components one and two deep, one of them there twice, with the first one in the root and in either.
const deg = Math.PI / 180, SLANTED = vector(1, 2, 3)
const at = (x, y, z, angle = 0, axis = vector(0, 0, 1)) => { const m = C.Matrix3D.create(); m.setToRotation(angle * deg, axis, point(0, 0, 0)); m.translation = vector(x, y, z); return m }
const part = (place, x, to) => {
  const o = to.occurrences.addNewComponent(place), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
  rect(s, 0, 0, x, 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW)
  return own
}
const nest = (place, to = root) => to.occurrences.addNewComponent(place).component
const one = nest(at(0, -20, 0, 90)), two = nest(at(30, 3, 1, 25, SLANTED), one)
const inRoot = part(at(1, 2, 3, 40, SLANTED), 2, root), inOne = part(at(4, 5, 6, 70), 3, one)
root.occurrences.addExistingComponent(one, at(0, 50, 0, 35)) // from here on both are there twice
const inTwo = part(at(7, 8, 9, -50), 4, two), copies = []
for (const to of [root, one, two]) for (const own of [inRoot, inOne, inTwo])
  for (const place of [at(5, 6, 7, 10), at(-3, 4, 0), at(0, 0, 0)]) copies.push(to.occurrences.addExistingComponent(own, place))
return copies.map((o) => [...o.transform2.asArray(), ...o.initialTransform.asArray()])
