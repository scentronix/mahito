// Chains of rods with pins, driven once all is there: any pin that is on counts, also one set after the joints. In the
// third nothing can move, in the fourth the rod between two pins does and the other joint gives way. The last is pinned
// once it was driven, and driven again.
root.occurrences.addNewComponent(C.Matrix3D.create()) // The first of all is grounded by itself.
const rim = (o, high) => F.JointGeometry.createByCurve(o.component.bRepBodies.item(0).edges.toArray().find((e) => e.pointOnEdge.z > 1 === high).createForAssemblyContext(o), F.JointKeyPointTypes.CenterKeyPoint)
const go = (j, to) => { j.jointMotion[j.jointMotion.objectType.includes("Slider") ? "slideValue" : "rotationValue"] = to }
let at = 0
const chain = (n, pairs, pins, to) => {
  const y = (at += 30)
  const parts = Array.from({ length: n }, (_, i) => { const m = C.Matrix3D.create(); m.translation = vector(10 * i, y, 0); const o = root.occurrences.addNewComponent(m), s = o.component.sketches.add(o.component.xYConstructionPlane); circle(s, 0, 0, 1); o.component.features.extrudeFeatures.addSimple(s.profiles.item(0), value("20 mm"), NEW); return o })
  const joints = pairs.map(([one, two, angle, turns]) => { const i = root.joints.createInput(rim(parts[one], false), rim(parts[two], !!turns)); i.angle = value(angle); if (turns) i.setAsRevoluteJointMotion(F.JointDirections.XAxisJointDirection); else i.setAsSliderJointMotion(F.JointDirections.YAxisJointDirection); return root.joints.add(i) })
  for (const p of pins) parts[p].isGrounded = true
  return [parts, joints, () => joints.forEach((j, i) => go(j, to[i]))]
}
const chains = [
  chain(3, [[1, 0, "20 deg"], [1, 2, "20 deg"]], [0], [0.4, 0.3]),
  chain(4, [[1, 0, "20 deg", true], [0, 2, "35 deg", true], [0, 3, "20 deg"]], [1], [0.5, -0.2, 0.7]),
  chain(3, [[1, 0, "35 deg"], [2, 1, "35 deg"]], [0, 2], [-0.5, -0.6]),
  chain(4, [[1, 0, "35 deg"], [2, 0, "0 deg"], [3, 0, "0 deg"]], [1, 3], [0.9, 0.5, 0.2]),
  chain(3, [[2, 0, "20 deg"], [2, 1, "20 deg"]], [], [0.8, -0.8]),
]
for (const [, , drive] of chains) drive()
const [parts, [first]] = chains.at(-1)
parts[1].isGrounded = true
go(first, -0.4)
return chains.map(([parts]) => parts.map((o) => o.transform2.asArray()))
