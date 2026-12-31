// The offset, the angle and the flip of a joint go along with its motion. The part is turned and moved by each kind
// of joint, on a part that stands at an angle. Angles are whole tenths of a degree, as Fusion rounds them to that.
const out = [], D = F.JointDirections, CK = F.JointKeyPointTypes.CenterKeyPoint, deg = Math.PI / 180
const turned = (x, y, axis, angle) => { const m = C.Matrix3D.create(); m.setToRotation(angle * deg, vector(...axis), point(0, 0, 0)); m.translation = vector(x, y, 0); return m }
const part = (place, x, y, z) => {
  const o = root.occurrences.addNewComponent(place), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
  rect(s, 0, 0, x, y); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(z), NEW)
  return o
}
const side = (face) => F.JointGeometry.createByPlanarFace(face, null, CK)
const faced = (o, n) => o.bRepBodies.item(0).faces.toArray().find((f) => { const g = side(f).primaryAxisVector; return Math.abs(g.x - n[0]) + Math.abs(g.y - n[1]) + Math.abs(g.z - n[2]) < 1e-6 })
const revolves = (axis, value) => [(i) => i.setAsRevoluteJointMotion(D[axis + "AxisJointDirection"]), "rotationValue", value * deg]
const slides = (axis, value) => [(i) => i.setAsSliderJointMotion(D[axis + "AxisJointDirection"]), "slideValue", value]
let at = 0
for (const [set, name, to] of [[(i) => i.setAsRigidJointMotion()], revolves("X", 90), revolves("X", 28.6), revolves("Y", -47.3), revolves("Z", 28.6), slides("X", 0.7), slides("Y", -0.35), slides("Z", 0.5)])
  for (const [offset, angle, flip] of [["4 mm", "0 deg", false], ["4 mm", "33 deg", true], ["-3 mm", "70 deg", false]]) {
    const two = part(turned(at += 10, 0, [1, 2, 3], 25), 3, 2, 1), one = part(turned(at, 8, [3, 1, 1], 70), 2, 1.5, 0.5)
    two.isGroundToParent = true; one.isGroundToParent = false
    const i = root.joints.createInput(side(faced(one, [1, 0, 0])), side(faced(two, [0, 0, 1])))
    set(i); i.offset = value(offset); i.angle = value(angle); i.isFlipped = flip
    const j = root.joints.add(i)
    if (name) j.jointMotion[name] = to
    out.push(one.transform2.asArray())
  }
return out
