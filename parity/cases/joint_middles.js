// The middle of a flat face, for a joint: of a chamfer across a rod with a flat, and of the end of a sector, each
// drawn at some angles. Then of sectors with a short and a long arc, and of a plate whose hole has control points past
// the outline. Where a sketch goes on the end of a part turn that turns further, and a part that is joined to a
// slanting face with an arc.
const middle = (f) => { const { origin: o, primaryAxisVector: n } = F.JointGeometry.createByPlanarFace(f, null, F.JointKeyPointTypes.CenterKeyPoint); return [o.x, o.y, o.z, n.x, n.y, n.z] }
const ring = (s, points) => { const first = line(s, points[0], points[1]); let last = first; for (const p of points.slice(2)) last = line(s, last.endSketchPoint, p); line(s, last.endSketchPoint, first.startSketchPoint) }
const middles = []
for (const [i, degrees] of [0, 20, 50, 110].entries()) {
  const a = degrees * Math.PI / 180, at = (x, y, low = 0) => point(20 * i + x * Math.cos(a) - y * Math.sin(a), low + x * Math.sin(a) + y * Math.cos(a), 0)
  const bar = rod(20 * i, 0, 2, "60 mm").bodies.item(0), tool = sketch(); ring(tool, [at(1, -3), at(4, -3), at(4, 3), at(1, 3)]); extrude(prof(tool), "60 mm", CUT)
  chamfer(bar.edges.toArray().filter(isLine).filter((e) => ends(e).every((p) => Math.abs(p.z - 6) < 1e-6)), "7 mm", false)
  middles.push(bar.faces.toArray().filter(isPlane).map(middle))
  const s = sketch(), arc = s.sketchCurves.sketchArcs.addByCenterStartSweep(at(0, 0, 20), at(3, 0, 20), 2.2), side = line(s, arc.endSketchPoint, at(0, 0, 20)); line(s, side.endSketchPoint, arc.startSketchPoint)
  middles.push(extrude(prof(s), "10 mm").bodies.item(0).faces.toArray().filter(isPlane).map(middle))
}
for (const [i, sweep] of [1.1, 5.2].entries()) {
  const s = sketch(), c = point(20 * i, 40, 0), arc = s.sketchCurves.sketchArcs.addByCenterStartSweep(c, point(20 * i + 3 * Math.cos(0.35), 40 + 3 * Math.sin(0.35), 0), sweep), side = line(s, arc.endSketchPoint, c); line(s, side.endSketchPoint, arc.startSketchPoint)
  middles.push(extrude(prof(s), "10 mm").bodies.item(0).faces.toArray().filter(isPlane).map(middle))
}
const plate = sketch(), arcs = plate.sketchCurves.sketchArcs, d = 1.5 * Math.SQRT1_2
rect(plate, 38.4, 38.3, 44, 41.7); const half = arcs.addByCenterStartSweep(point(40, 40, 0), point(40 + d, 40 + d, 0), Math.PI); arcs.addByCenterStartSweep(point(40, 40, 0), half.endSketchPoint, Math.PI)
middles.push(extrude(plate.profiles.toArray().sort((a, b) => area(b) - area(a))[0], "10 mm").bodies.item(0).faces.toArray().filter(isPlane).map(middle))
const drawn = sketch(), hub = point(5, -20, 0), rim = drawn.sketchCurves.sketchArcs.addByCenterStartSweep(hub, point(5 + 3 * Math.cos(0.35), -20 + 3 * Math.sin(0.35), 0), 2.2), spoke = line(drawn, rim.endSketchPoint, hub); line(drawn, spoke.endSketchPoint, rim.startSketchPoint)
const input = root.features.revolveFeatures.createInput(prof(drawn), root.yConstructionAxis, NEW); input.setAngleExtent(false, value("40 deg"))
const turned = root.features.revolveFeatures.add(input), on = root.sketches.add(turned.endFaces.item(0)), lies = () => [on.origin, on.xDirection, on.yDirection].map((v) => [v.x, v.y, v.z]), was = lies()
turned.extentDefinition.angle.expression = "75 deg"
const part = (draw, h) => { const o = root.occurrences.addNewComponent(C.Matrix3D.create()), c = o.component, s = c.sketches.add(c.xYConstructionPlane); draw(s); c.features.extrudeFeatures.addSimple(prof(s), value(h), NEW); return o }
const a = 50 * Math.PI / 180, at = (x, y) => point(x * Math.cos(a) - y * Math.sin(a), x * Math.sin(a) + y * Math.cos(a), 0)
const bar = part((s) => { const arc = s.sketchCurves.sketchArcs.addByCenterStartSweep(point(0, 0, 0), at(1, Math.sqrt(3)), 4 * Math.PI / 3); line(s, arc.endSketchPoint, arc.startSketchPoint) }, "60 mm"), own = bar.component
const top = own.bRepBodies.item(0).edges.toArray().filter(isLine).filter((e) => ends(e).every((p) => p.z > 5.9)), cut = own.features.chamferFeatures.createInput2()
cut.chamferEdgeSets.addEqualDistanceChamferEdgeSet(collection(top), value("7 mm"), false); own.features.chamferFeatures.add(cut)
const lid = part((s) => rect(s, -1, -1, 1, 1), "5 mm"), side = (o, up) => F.JointGeometry.createByPlanarFace(o.bRepBodies.item(0).faces.toArray().filter(isPlane).find((f) => up(f.centroid.z)), null, F.JointKeyPointTypes.CenterKeyPoint)
const joint = root.joints.createInput(side(lid, (z) => z < 1e-6), side(bar, (z) => z > 5 && z < 5.99)); joint.setAsRigidJointMotion(); root.joints.add(joint)
const byPlace = (a, b) => { for (const i of a.keys()) if (Math.abs(a[i] - b[i]) > 1e-6) return a[i] - b[i]; return 0 }
return [middles.map((list) => list.sort(byPlace)), was, lies(), lid.transform2.asArray()]
