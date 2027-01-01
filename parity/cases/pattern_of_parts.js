// Patterns of components: more of the same one, by number, turned along in a circle, and grounded as what they are
// a copy of. One that a joint has moved is repeated from where that put it.
// By name, as the ones of a pattern that has more or fewer than before come last in Fusion's list.
const told = () => root.occurrences.toArray().sort((a, b) => a.name.localeCompare(b.name)).map((o) => [o.name, ...o.transform2.asArray(), o.isGroundToParent, o.component.bRepBodies.count])
const at = (x, y, z) => { const m = C.Matrix3D.create(); m.translation = vector(x, y, z); return m }
const part = (place) => {
  const o = root.occurrences.addNewComponent(place), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
  rect(s, -0.5, -0.5, 0.5, 0.5); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value("10 mm"), NEW)
  return o
}
const rows = root.features.rectangularPatternFeatures, rings = root.features.circularPatternFeatures
const row = (what, along, count, distance) => {
  const input = rows.createInput(collection(what), along, value(count), value(distance), F.PatternDistanceType.SpacingPatternDistanceType)
  input.setDirectionTwo(root.zConstructionAxis, value("1"), value("0 mm")); return rows.add(input)
}
const ring = (what, count) => { const input = rings.createInput(collection(what), root.zConstructionAxis); input.quantity = value(count); return rings.add(input) }
const steps = []
const post = part(at(2, 0, 0)), first = row([post], root.xConstructionAxis, "2", "30 mm"); steps.push(told())
const knob = part(at(3, 20, 0)); ring([knob], "3"); steps.push(told())
first.quantityOne.expression = "3"; steps.push(told())
root.occurrences.addExistingComponent(post.component, at(0, 0, 9)); steps.push(told())
const pin = part(at(0, 40, 0)), other = root.occurrences.addExistingComponent(pin.component, at(0, 45, 0))
row([pin, other], root.xConstructionAxis, "3", "30 mm"); steps.push(told())
// A joint puts the lid on the post, and then it is repeated.
const lid = part(at(0, -20, 0)), face = (o, z) => o.bRepBodies.item(0).faces.toArray().find((f) => Math.abs(f.pointOnFace.z - z) < 1e-6)
const seat = (o, z) => F.JointGeometry.createByPlanarFace(face(o, z), null, F.JointKeyPointTypes.CenterKeyPoint)
root.joints.add(root.joints.createInput(seat(lid, 0), seat(post, 1)))
row([lid], root.yConstructionAxis, "2", "-40 mm"); steps.push(told())
// One that a joint moves afterwards leaves its copies where they are.
const late = part(at(0, -60, 0)); row([late], root.xConstructionAxis, "3", "30 mm"); root.joints.add(root.joints.createInput(seat(late, 0), seat(knob, 1))); steps.push(told())
return steps
