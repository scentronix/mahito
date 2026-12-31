// Joints on both rims of partial revolves of a disc: each part is put onto one.
const place = (x, y = 0) => { const m = C.Matrix3D.create(); m.translation = C.Vector3D.create(x, y, 0); return m }
const spot = (e) => F.JointGeometry.createByCurve(e, F.JointKeyPointTypes.CenterKeyPoint)
const rims = (o, r) => o.bRepBodies.item(0).edges.toArray().filter((e) => e.geometry.objectType.endsWith("Circle3D") && Math.abs(e.geometry.radius - r) < 1e-6)
const parts = []
for (const [y, angle] of [[0, "130 deg"], [5, "-130 deg"], [10, "200 deg"]]) {
  const ring = root.occurrences.addNewComponent(place(0, y)), own = ring.component, s = own.sketches.add(own.xYConstructionPlane); circle(s, 3, 0, 0.5)
  const turn = own.features.revolveFeatures.createInput(prof(s), own.yConstructionAxis, NEW); turn.setAngleExtent(false, value(angle)); own.features.revolveFeatures.add(turn)
  for (const start of [true, false]) {
    const pin = root.occurrences.addNewComponent(place(20, y)), c = pin.component, drawn = c.sketches.add(c.xYConstructionPlane)
    rect(drawn, -0.1, -0.1, 0.1, 1); c.features.extrudeFeatures.addSimple(prof(drawn), value("4 mm"), NEW)
    const foot = c.sketches.add(c.xYConstructionPlane); circle(foot, 3, 0, 0.3); c.features.extrudeFeatures.addSimple(prof(foot), value("4 mm"), NEW)
    const low = pin.bRepBodies.item(1).edges.toArray().find((e) => Math.abs(e.geometry.center.z) < 1e-6)
    const onto = rims(ring, 0.5).find((e) => (Math.abs(e.geometry.center.z) < 1e-6 && e.geometry.center.x > 0) === start)
    const i = root.joints.createInput(spot(low), spot(onto)); i.setAsRigidJointMotion(); root.joints.add(i); parts.push(pin)
  }
}
return parts.map((o) => { const { min, max, ...rest } = measureBody(o.bRepBodies.item(0)); return { ...rest, at: o.transform2.asArray() } })
