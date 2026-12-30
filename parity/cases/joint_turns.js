// Which way a part turns in a joint: between faces and rims of parts that stand at an angle.
const out = [], CK = F.JointKeyPointTypes.CenterKeyPoint
const turned = (deg, axis, x) => { const m = C.Matrix3D.create(); m.setToRotation(deg * Math.PI / 180, C.Vector3D.create(...axis), point(0, 0, 0)); m.translation = C.Vector3D.create(x, 0, 0); return m }
let at = 0
const part = (deg, axis) => { const o = root.occurrences.addNewComponent(turned(deg, axis, at += 10)), own = o.component, s = own.sketches.add(own.xYConstructionPlane); circle(s, 0, 0, 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value("10 mm"), NEW); return o }
const side = (o, kind, high) => { const b = o.bRepBodies.item(0)
  if (kind === "rim") return F.JointGeometry.createByCurve(b.edges.toArray().sort((p, q) => p.nativeObject.geometry.center.z - q.nativeObject.geometry.center.z).at(high ? -1 : 0), CK)
  return F.JointGeometry.createByPlanarFace(b.faces.toArray().filter((f) => f.geometry.surfaceType === 0).sort((p, q) => p.nativeObject.centroid.z - q.nativeObject.centroid.z).at(high ? -1 : 0), null, CK) }

const Z = [0, 0, 1], X = [1, 0, 0], O = [1, 2, 3]
for (const [name, da, aa, db, ab] of [["both square", 0, Z, 0, Z], ["two turned z30", 0, Z, 30, Z], ["one turned z30", 30, Z, 0, Z], ["two x40", 0, Z, 40, X], ["one x40", 40, X, 0, Z], ["two oblique", 0, Z, 25, O], ["one oblique", 25, O, 0, Z]])
  for (const [k1, k2] of [["rim", "rim"], ["face", "face"], ["rim", "face"], ["face", "rim"]]) {
    const two = part(db, ab), one = part(da, aa); two.isGroundToParent = true; one.isGroundToParent = false
    const i = root.joints.createInput(side(one, k1, false), side(two, k2, true)); i.setAsRigidJointMotion(); root.joints.add(i)
    const inv = two.transform2.copy(); inv.invert(); const m = one.transform2.copy(); m.transformBy(inv)
    out.push(m.asArray())
  }
return out
