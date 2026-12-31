// Makes screws with what they are screwed into, for the test that tells threads and overlaps apart.
const at = (x, y, z) => { const m = C.Matrix3D.create(); m.translation = C.Vector3D.create(x, y, z); return m }
const S = (o, x, r) => { const s = o.sketches.add(o.xYConstructionPlane); circle(s, x, 0, r); return s }
// A screw: head up, shank down from z = 0, with a chamfer at its end.
const bolt = (name, r, long, info, m, tip = "0.5 mm", reach) => {
  const o = root.occurrences.addNewComponent(m), c = o.component; c.name = name
  const s = S(c, 0, r), shank = c.features.extrudeFeatures.addSimple(prof(s), value(-long), NEW)
  const h = S(c, 0, r * 1.7); c.features.extrudeFeatures.addSimple(prof(h), value(r * 2), JOIN)
  if (tip) { const i = c.features.chamferFeatures.createInput2(); const e = shank.bodies.item(0).edges.toArray().find((e) => Math.abs(e.pointOnEdge.z + long) < 1e-6); i.chamferEdgeSets.addEqualDistanceChamferEdgeSet(collection([e]), value(tip), true); c.features.chamferFeatures.add(i) }
  const side = c.bRepBodies.item(0).faces.toArray().find((f) => f.geometry.surfaceType === C.SurfaceTypes.CylinderSurfaceType && Math.abs(f.geometry.radius - r) < 1e-6)
  const i = c.features.threadFeatures.createInput(side, info)
  if (reach) { i.isFullLength = false; i.threadLength = value(reach); i.threadLocation = side.geometry.axis.z > 0 ? 1 : 0 }
  c.features.threadFeatures.add(i); return o
}
const plate = (name, info, x, y, high, make, deep, reach) => {
  const o = root.occurrences.addNewComponent(at(x, y, -high)), c = o.component; c.name = name
  const s = c.sketches.add(c.xYConstructionPlane); rect(s, -1.5, -1.5, 1.5, 1.5); const b = c.features.extrudeFeatures.addSimple(prof(s), value(high), NEW).bodies.item(0)
  const on = c.sketches.addWithoutEdges(flat(b, "z", true)), holes = c.features.holeFeatures, input = make(holes)
  input.setPositionBySketchPoint(on.sketchPoints.add(on.modelToSketchSpace(point(0, 0, high))))
  if (deep) input.setDistanceExtent(value(deep)); else input.setAllExtent(F.ExtentDirections.PositiveExtentDirection)
  input.setToTappedHole(info); if (reach) input.setLengthAndOffset(...reach.map(value)); else input.isFullLength = true
  holes.add(input); return o
}
const m5 = screw("M5x0.8", "6H", true), m5g = screw("M5x0.8", "6g", false), fine = screw("M5x0.5", "6g", false)
const simple = (h) => h.createSimpleInput(value("4.2 mm")), bored = (h) => h.createCounterboreInput(value("4.2 mm"), value("10 mm"), value("4 mm"))
let x = 0; const two = (name, b, p) => { x += 4; b(at(x, 0, 0), name + " screw"); p(name + " plate", x) }
// The round faces of what is in a component that are thinner than this, from below.
const cyl = (c, r = 1) => c.bRepBodies.item(0).faces.toArray().filter((f) => f.geometry.surfaceType === C.SurfaceTypes.CylinderSurfaceType && f.geometry.radius < r).sort((a, b) => a.pointOnFace.z - b.pointOnFace.z)
// Copies along x, 20 mm apart.
const row = (c, what, many) => {
  const rows = c.features.rectangularPatternFeatures, i = rows.createInput(collection([what]), c.xConstructionAxis, value(many), value("20 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
  if ("quantityTwo" in i) i.quantityTwo = value("1") // Without it Fusion makes three rows.
  return rows.add(i)
}
const down = (m, z) => { m.translation = C.Vector3D.create(m.translation.x, 0, z); return m }
two("bored", (m, n) => bolt(n, 0.25, 1, m5g, down(m, -0.3)), (n, x) => plate(n, m5, x, 0, 2, bored, "15 mm", ["14 mm", "0 mm"]))
two("sunk", (m, n) => bolt(n, 0.25, 0.6, m5g, m), (n, x) => plate(n, m5, x, 0, 2, (h) => h.createCountersinkInput(value("4.2 mm"), value("7 mm"), value("90 deg")), "15 mm", ["10 mm", "0 mm"]))
two("left", (m, n) => bolt(n, 0.25, 1, m5g, m), (n, x) => plate(n, screw("M5x0.8", "6H", true, false), x, 0, 2, simple, "15 mm"))
// a nut: ring with a thread feature, tilted, together with its screw
{ const m = C.Matrix3D.create(); m.setToRotation(0.7, C.Vector3D.create(1, 2, 0.5), point(1, 1, 1)); m.translation = C.Vector3D.create(0, 8, 3)
  bolt("tilted screw", 0.25, 1.6, m5g, m)
  const k = C.Matrix3D.create(); k.translation = C.Vector3D.create(0, 0, -1); k.transformBy(m)
  const o = root.occurrences.addNewComponent(k), c = o.component; c.name = "tilted nut"
  const s = c.sketches.add(c.xYConstructionPlane); circle(s, 0, 0, 0.5); circle(s, 0, 0, 0.2); const p = s.profiles.toArray().find((p) => p.profileLoops.count === 2)
  const f = c.features.extrudeFeatures.addSimple(p, value("4 mm"), NEW)
  const t = c.features.threadFeatures, inner = cyl(c, 0.3)[0]; t.add(t.createInput(inner, m5))
}

// a pattern of holes along x, with a copy of the screw in each, and one that goes too deep
{ const o = root.occurrences.addNewComponent(at(0, 12, -1)), c = o.component; c.name = "row plate"
  const s = c.sketches.add(c.xYConstructionPlane); rect(s, -1.5, -1.5, 8, 1.5); const b = c.features.extrudeFeatures.addSimple(prof(s), value(1), NEW).bodies.item(0)
  const on = c.sketches.addWithoutEdges(flat(b, "z", true)), i = simple(c.features.holeFeatures); i.setPositionBySketchPoint(on.sketchPoints.add(on.modelToSketchSpace(point(0, 0, 1)))); i.setAllExtent(F.ExtentDirections.PositiveExtentDirection); i.setToTappedHole(m5); i.setLengthAndOffset(value("8 mm"), value("0 mm"))
  const h = c.features.holeFeatures.add(i); row(c, h, "4")
  const first = bolt("row screw", 0.25, 0.7, m5g, at(0, 12, 0)); for (const k of [1, 2, 3]) root.occurrences.addExistingComponent(first.component, at(2 * k, 12, 0))
}
// a body with two studs in a plate with two holes: one body each
{ const o = root.occurrences.addNewComponent(at(16, 12, 0)), c = o.component; c.name = "studs screw"
  const s = c.sketches.add(c.xYConstructionPlane); rect(s, -1, -1, 3, 1); c.features.extrudeFeatures.addSimple(prof(s), value(0.5), NEW)
  const s2 = c.sketches.add(c.xYConstructionPlane); circle(s2, 0, 0, 0.25); circle(s2, 2, 0, 0.25); c.features.extrudeFeatures.addSimple(collection(s2.profiles.toArray()), value(-1), JOIN)
  const t = c.features.threadFeatures; t.add(t.createInput(collection(cyl(c)), m5g))
  const q = root.occurrences.addNewComponent(at(16, 12, -2)), d = q.component; d.name = "studs plate"
  const s3 = d.sketches.add(d.xYConstructionPlane); rect(s3, -1, -1, 3, 1); const b = d.features.extrudeFeatures.addSimple(prof(s3), value(2), NEW).bodies.item(0)
  for (const x of [0, 2]) { const on = d.sketches.addWithoutEdges(flat(b, "z", true)), i = simple(d.features.holeFeatures); i.setPositionBySketchPoint(on.sketchPoints.add(on.modelToSketchSpace(point(x, 0, 2)))); i.setDistanceExtent(value("15 mm")); i.setToTappedHole(m5); i.isFullLength = true; d.features.holeFeatures.add(i) }
}
// a plate with a slanted top, and one with a slot across the hole, and a cross hole
for (const [k, kind] of [[0, "slant"], [1, "slot"], [2, "cross"]]) {
  const o = root.occurrences.addNewComponent(at(28 + 5 * k, 12, -2)), c = o.component; c.name = kind + " plate"
  const s = c.sketches.add(c.xYConstructionPlane); rect(s, -1.5, -1.5, 1.5, 1.5); const b = c.features.extrudeFeatures.addSimple(prof(s), value(2), NEW).bodies.item(0)
  const on = c.sketches.addWithoutEdges(flat(b, "z", true)), i = simple(c.features.holeFeatures); i.setPositionBySketchPoint(on.sketchPoints.add(on.modelToSketchSpace(point(0, 0, 2)))); i.setAllExtent(F.ExtentDirections.PositiveExtentDirection); i.setToTappedHole(m5); i.isFullLength = true
  c.features.holeFeatures.add(i)
  const v = c.sketches.add(c.xZConstructionPlane), P = (x, z) => v.modelToSketchSpace(point(x, 0, z))
  const poly = (...ps) => ps.forEach((p, n) => line(v, P(...p), P(...ps[(n + 1) % ps.length])))
  if (kind === "slant") poly([-1.6, 1.2], [1.6, 1.9], [1.6, 2.2], [-1.6, 2.2])
  if (kind === "slot") poly([-0.1, 1.5], [0.1, 1.5], [0.1, 2.2], [-0.1, 2.2])
  if (kind === "cross") v.sketchCurves.sketchCircles.addByCenterRadius(P(0, 1.4), 0.15)
  const e = c.features.extrudeFeatures, input = e.createInput(prof(v), CUT); input.setSymmetricExtent(value("40 mm"), true); e.add(input)
  bolt(kind + " screw", 0.25, 1.6, m5g, at(28 + 5 * k, 12, 0.3))
}
two("through", (m, n) => bolt(n, 0.25, 1.6, m5g, m), (n, x) => plate(n, m5, x, 0, 1, simple))
two("blind", (m, n) => bolt(n, 0.25, 1, m5g, m), (n, x) => plate(n, m5, x, 0, 2, simple, "15 mm"))
two("bottoms", (m, n) => bolt(n, 0.25, 1.52, m5g, m), (n, x) => plate(n, m5, x, 0, 2, simple, "15 mm"))
two("bottoms flat", (m, n) => bolt(n, 0.25, 1.501, m5g, m, null), (n, x) => plate(n, m5, x, 0, 2, simple, "15 mm"))
two("pitch", (m, n) => bolt(n, 0.25, 1, fine, m), (n, x) => plate(n, m5, x, 0, 2, simple, "15 mm"))
two("aside", (m, n) => { m.translation = C.Vector3D.create(m.translation.x + 0.01, 0, 0); bolt(n, 0.25, 1, m5g, m) }, (n, x) => plate(n, m5, x, 0, 2, simple, "15 mm"))
two("head", (m, n) => { m.translation = C.Vector3D.create(m.translation.x, 0, -0.1); bolt(n, 0.25, 1, m5g, m) }, (n, x) => plate(n, m5, x, 0, 2, simple, "15 mm"))
two("shank", (m, n) => bolt(n, 0.25, 1.6, m5g, m, "0.5 mm", "6 mm"), (n, x) => plate(n, m5, x, 0, 1.6, simple))
two("short", (m, n) => bolt(n, 0.25, 1, m5g, m, "0.5 mm"), (n, x) => plate(n, m5, x, 0, 2, simple, "15 mm", ["7 mm", "0 mm"]))
two("half", (m, n) => bolt(n, 0.25, 1.6, m5g, m, "0.5 mm", "10 mm"), (n, x) => plate(n, m5, x, 0, 2, simple, "17 mm", ["5 mm", "8 mm"]))
// What was threaded and is cut later: the thread stays where it was, and what is plain stays plain.
const cut = (o, x0, x1, z0, z1) => {
  const c = o.component, v = c.sketches.add(c.xZConstructionPlane), P = (x, z) => v.modelToSketchSpace(point(x, 0, z)), ps = [[x0, z0], [x1, z0], [x1, z1], [x0, z1]]
  ps.forEach((p, n) => line(v, P(...p), P(...ps[(n + 1) % 4]))); const e = c.features.extrudeFeatures, i = e.createInput(prof(v), CUT); i.setSymmetricExtent(value("60 mm"), true); e.add(i); return o
}
const fork = (n, x) => cut(plate(n, m5, x, 0, 2, simple, null, ["5 mm", "0 mm"]), -1, 2, 0.5, 1.5)
two("fork", (m, n) => bolt(n, 0.25, 2.2, m5g, m), fork)
two("fork below", (m, n) => bolt(n, 0.25, 0.4, m5g, down(m, -1.5)), fork)
two("milled", (m, n) => bolt(n, 0.25, 0.8, m5g, down(m, -0.5)), (n, x) => cut(plate(n, m5, x, 0, 2, simple, null, ["8 mm", "0 mm"]), -2, 2, 1.5, 2.5))
two("milled fits", (m, n) => bolt(n, 0.25, 0.3, m5g, down(m, -0.5), null), (n, x) => cut(plate(n, m5, x, 0, 2, simple, null, ["8 mm", "0 mm"]), -2, 2, 1.5, 2.5))
// A round bar from one height to another, and a ring with a thread in it.
const bar = (c, r, z0, z1, op = NEW) => {
  const p = c.constructionPlanes.createInput(); p.setByOffset(c.xYConstructionPlane, value(z0)); const s = c.sketches.add(c.constructionPlanes.add(p)); circle(s, 0, 0, r)
  const e = c.features.extrudeFeatures, i = e.createInput(prof(s), op); i.setDistanceExtent(false, value(z1 - z0)); return e.add(i)
}
const wind = (c, f, info, long, end) => {
  const t = c.features.threadFeatures, i = t.createInput(f, info); if (long) { i.isFullLength = false; i.threadLength = value(long); i.threadLocation = end }
  i.isRightHanded = info.isRightHanded; t.add(i)
}
const made = (n, m) => { const o = root.occurrences.addNewComponent(m); o.component.name = n; return o }
const nut = (n, x, z, info = m5) => { const c = made(n, at(x, 0, z)).component, s = c.sketches.add(c.xYConstructionPlane); circle(s, 0, 0, 0.5); circle(s, 0, 0, 0.2); c.features.extrudeFeatures.addSimple(s.profiles.toArray().find((p) => p.profileLoops.count === 2), value("4 mm"), NEW); wind(c, cyl(c, 0.3)[0], info) }
const left = [screw("M5x0.8", "6g", false, false), screw("M5x0.8", "6H", true, false)]
// Threads at both ends of one bar and nothing between them, and one of another hand at the other side of a collar.
{ x += 4; const c = made("stud screw", at(x, 0, 0)).component; bar(c, 0.25, 0, 5); for (const end of [0, 1]) wind(c, cyl(c, 0.3)[0], m5g, "10 mm", end); [0.2, 2.3, 4.3].forEach((z, i) => nut(`stud ${i} nut`, x, z)) }
{ x += 4; const c = made("collar screw", at(x, 0, 0)).component; bar(c, 0.25, 0, 5); bar(c, 0.6, 2, 3, JOIN); wind(c, cyl(c, 0.3)[0], m5g); wind(c, cyl(c, 0.3)[1], left[0]); nut("collar 0 nut", x, 0.5); nut("collar 1 nut", x, 4, left[1]); nut("collar 2 nut", x, 3.2) }
// A plain pin as wide as the thread of the screw next to it.
{ x += 4; const o = bolt("pin screw", 0.25, 1, m5g, at(x, 0, 0)), c = o.component, s = c.sketches.add(c.xYConstructionPlane); circle(s, 2, 0, cyl(c, 0.3)[0].geometry.radius); c.features.extrudeFeatures.addSimple(prof(s), value(-1), NEW); nut("pin nut", x + 2, -0.6); x += 2 }
// Copies of a body with a thread.
{ x += 4; const o = bolt("copied screw", 0.25, 1, m5g, at(x, 0, 0)), c = o.component, one = collection([c.bRepBodies.item(0)]), mirrors = c.features.mirrorFeatures, p = c.constructionPlanes.createInput()
  row(c, c.bRepBodies.item(0), "2"); p.setByOffset(c.yZConstructionPlane, value(3)); mirrors.add(mirrors.createInput(one, c.constructionPlanes.add(p))); nut("copied 1 nut", x + 2, -0.6); nut("copied 2 nut", x + 6, -0.6); x += 6 }
// It reaches less than a turn into the bottom of the hole, and only where the thread is.
two("sleeve", (m, n) => { const o = made(n, m), c = o.component; bar(c, 0.25, -1.55, 0); wind(c, cyl(c, 0.3)[0], m5g); bar(c, 0.215, -2, 1, CUT) }, (n, x) => plate(n, m5, x, 0, 2, simple, "15 mm"))
two("slotted", (m, n) => cut(bolt(n, 0.25, 1.57, m5g, m, null), -0.22, 0.22, -2, -0.5), (n, x) => plate(n, m5, x, 0, 2, simple, "15 mm"))
// A cross hole that is wider than the thread divides it.
two("crossed", (m, n) => bolt(n, 0.25, 1.8, m5g, m), (n, x) => { const c = plate(n, m5, x, 0, 2, simple).component, v = c.sketches.add(c.xZConstructionPlane), e = c.features.extrudeFeatures; v.sketchCurves.sketchCircles.addByCenterRadius(v.modelToSketchSpace(point(0, 0, 1)), 0.22); const i = e.createInput(prof(v), CUT); i.setSymmetricExtent(value("60 mm"), true); e.add(i) })
// Cut short and made long again: what is new is plain, though it is as wide.
for (const [op, kind] of [[JOIN, "joined"], [NEW, "new"]]) {
  x += 4; const c = made(kind + " screw", at(x, 0, 0)).component; bar(c, 0.25, 0, 5); wind(c, cyl(c, 0.3)[0], m5g); bar(c, 1, 2, 6, CUT)
  const e = c.features.extrudeFeatures, i = e.createInput(prof(c.sketches.add(flat(c.bRepBodies.item(0), "z", true))), op); i.setDistanceExtent(false, value("30 mm")); e.add(i); nut(kind + " nut", x, 3); if (op === NEW) nut("new low nut", x, 0.5)
}
// Two threads on one face: the later one counts where it is.
{ x += 4; const c = made("hands screw", at(x, 0, 0)).component; bar(c, 0.25, 0, 5); wind(c, cyl(c, 0.3)[0], m5g); wind(c, cyl(c, 0.3)[0], left[0], "20 mm", 1); [["low", 0.2], ["high", 3]].forEach(([n, z]) => { nut(`hands ${n} nut`, x, z); nut(`hands ${n} left nut`, x, z + 1, left[1]) }) }
// The tip is cut by a bar across, turned, and goes furthest in the middle of a curved edge: too deep, and just not.
for (const [n, far, deg] of [["round tip", 1.02, 30], ["round tip fits", 0.95, 30]]) two(n, (m, n) => {
  const c = made(n, m).component, r = 0.3, p = c.constructionPlanes.createInput(); bar(c, 0.25, -1.6, 0.4); wind(c, cyl(c, 0.3)[0], m5g); p.setByAngle(c.zConstructionAxis, value(`${deg} deg`), c.xZConstructionPlane)
  const v = c.sketches.add(c.constructionPlanes.add(p)), e = c.features.extrudeFeatures, a = (deg * Math.PI) / 180, P = (x, z) => v.modelToSketchSpace(point(x * Math.cos(a), x * Math.sin(a), z)), [L, B, T] = [[-r, r - far], [0, -far], [r, r - far]].map((q) => P(...q))
  v.sketchCurves.sketchArcs.addByThreePoints(L, B, T); line(v, L, P(-r, -2)); line(v, P(-r, -2), P(r, -2)); line(v, P(r, -2), T); const i = e.createInput(prof(v), CUT); i.setSymmetricExtent(value("60 mm"), true); e.add(i)
}, (n, x) => plate(n, m5, x, 0, 2, simple, "15 mm", ["9 mm", "0 mm"]))
return ma.interference()
