// Which way a part turns in a joint on a face that slants: the x axis that Fusion gives such a face points against
// the part's own. Blocks that lie at an angle, with a chamfer along one edge, onto a level face and the other way round.
const out = [], CK = F.JointKeyPointTypes.CenterKeyPoint, V = (v) => [v.x, v.y, v.z]
let at = 0
const part = (draw) => {
  const o = root.occurrences.addNewComponent(shift(at += 10)), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
  draw(s); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value("20 mm"), NEW)
  o.isGroundToParent = false
  return o
}
const shift = (x) => { const m = C.Matrix3D.create(); m.translation = vector(x, 0, 0); return m }
// 4 x 2 x 2, with its long side towards `deg`, and a chamfer at the end there: at the top or at the bottom.
const block = (deg, high) => {
  const a = deg * Math.PI / 180, p = (u, v) => point(u * Math.cos(a) - v * Math.sin(a), u * Math.sin(a) + v * Math.cos(a), 0)
  const o = part((s) => { const first = line(s, p(0, 0), p(4, 0)), two = line(s, first.endSketchPoint, p(4, 2)), three = line(s, two.endSketchPoint, p(0, 2)); line(s, three.endSketchPoint, first.startSketchPoint) })
  const own = o.component, far = (e) => { const q = e.pointOnEdge; return q.x * Math.cos(a) + q.y * Math.sin(a) > 3.9 && Math.abs(q.z - (high ? 2 : 0)) < 1e-6 }
  const input = own.features.chamferFeatures.createInput2()
  input.chamferEdgeSets.addEqualDistanceChamferEdgeSet(collection(own.bRepBodies.item(0).edges.toArray().filter(far)), value("8 mm"), false)
  own.features.chamferFeatures.add(input)
  return o
}
const box2 = () => part((s) => rect(s, 0, 0, 3, 2))
const slope = (o) => o.bRepBodies.item(0).faces.toArray().filter(isPlane).find((f) => { const n = Math.abs(f.geometry.normal.z); return n > 0.1 && n < 0.9 })
const side = (face) => F.JointGeometry.createByPlanarFace(face, null, CK)
const join = (one, two) => { const i = root.joints.createInput(one, two); i.setAsRigidJointMotion(); root.joints.add(i) }
for (const [deg, high] of [[0, true], [0, false], [180, true], [90, true], [30, true], [110, false], [250, true]]) {
  const g = side(slope(block(deg, high)))
  out.push([V(g.primaryAxisVector), V(g.secondaryAxisVector)])
  const [one, two] = [block(deg, high), box2()]
  join(side(slope(one)), side(flat(two.bRepBodies.item(0), "z", true)))
  const [three, four] = [box2(), block(deg, high)]
  join(side(flat(three.bRepBodies.item(0), "z", false)), side(slope(four)))
  out.push(one.transform2.asArray(), three.transform2.asArray())
}
return out
