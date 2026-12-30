// Joints on the rims of rods and of holes, each a new part put onto the one before it.
const place = (x) => { const m = C.Matrix3D.create(); m.translation = C.Vector3D.create(x, 0, 0); return m }
const part = (x, distance, hole) => {
  const o = root.occurrences.addNewComponent(place(x)), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
  circle(s, 0, 0, 2); if (hole) circle(s, 0.5, 0, 1)
  own.features.extrudeFeatures.addSimple(s.profiles.toArray().sort((a, b) => area(b) - area(a))[0], value(distance), NEW)
  return o
}
const rim = (o, r, high) => o.bRepBodies.item(0).edges.toArray().filter((e) => Math.abs(e.geometry.radius - r) < 1e-6)
  .sort((a, b) => b.geometry.center.z - a.geometry.center.z).at(high ? 0 : -1)
const spot = (e) => F.JointGeometry.createByCurve(e, F.JointKeyPointTypes.CenterKeyPoint)
const join = (a, b, angle = "0 deg") => { const i = root.joints.createInput(spot(a), spot(b)); i.angle = value(angle); i.setAsRigidJointMotion(); root.joints.add(i) }
const base = part(0, "10 mm", true), one = part(10, "20 mm", false), two = part(20, "-5 mm", true), three = part(30, "15 mm", true)
join(rim(one, 2, false), rim(base, 2, true))
join(rim(two, 1, true), rim(one, 2, true), "30 deg")
join(rim(three, 1, true), rim(two, 1, false))
return root.occurrences.toArray().map((o) => { const { min, max, ...rest } = measureBody(o.bRepBodies.item(0)); return { ...rest, at: o.transform2.asArray() } })
