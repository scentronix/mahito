// Chains of four rods that nothing holds, driven once all is there: the first rod stays where it is. In the last two the
// second joint takes the first two rods to the third.
const D = F.JointDirections
const kinds = [["setAsSliderJointMotion", "YAxisJointDirection", "slideValue"], ["setAsSliderJointMotion", "XAxisJointDirection", "slideValue"], ["setAsRevoluteJointMotion", "XAxisJointDirection", "rotationValue"]]
root.occurrences.addNewComponent(C.Matrix3D.create()) // The first of all is grounded by itself.
let at = 0
const chain = ([set, axis, name], pairs) => {
  const y = (at += 30)
  const parts = [0, 1, 2, 3].map((n) => { const m = C.Matrix3D.create(); m.translation = vector(10 * n, y, 0); const o = root.occurrences.addNewComponent(m), s = o.component.sketches.add(o.component.xYConstructionPlane); circle(s, 0, 0, 1); o.component.features.extrudeFeatures.addSimple(s.profiles.item(0), value("20 mm"), NEW); return o })
  const rim = (o, high) => F.JointGeometry.createByCurve(o.component.bRepBodies.item(0).edges.toArray().find((e) => e.pointOnEdge.z > 1 === high).createForAssemblyContext(o), F.JointKeyPointTypes.CenterKeyPoint)
  const joints = pairs.map(([one, two]) => { const i = root.joints.createInput(rim(parts[one], false), rim(parts[two], true)); i.angle = value("20 deg"); i[set](D[axis]); return root.joints.add(i) })
  return [parts, () => joints.forEach((j, n) => { j.jointMotion[name] = [0.4, 0.3, 0.2][n] })]
}
const chains = [...kinds.map((kind) => chain(kind, [[1, 0], [2, 1], [3, 2]])), ...[kinds[0], kinds[2]].map((kind) => chain(kind, [[1, 0], [1, 2], [3, 2]]))]
for (const [, drive] of chains) drive()
return chains.map(([parts]) => parts.map((o) => o.transform2.asArray()))
