// The edges in the plane of the sketch: the straight ones by what a pattern about each of them turns, the round ones by `turns`.
const block = box(30, 0, 31, 2, "5 mm").bodies.item(0), rings = root.features.circularPatternFeatures; let by = 20
const about = (body, z = 0) => {
  for (const e of body.edges.toArray().filter((e) => isLine(e) && ends(e).every((p) => Math.abs(p.z - z) < 1e-6)).sort((a, b) => middle(a) - middle(b))) {
    const i = rings.createInput(collection([block]), e); i.quantity = value("2"); i.totalAngle = value(`${(by += 2)} deg`); rings.add(i)
  }
}
const middle = (e) => { const [a, b] = ends(e); return (a.x + b.x) * Math.PI + a.y + b.y }
const most = (s) => s.profiles.toArray().sort((a, b) => area(b) - area(a))[0]
// A plate whose lines go to and fro, with a notch, a half round end and a hole.
const plate = (x, y, hole = 1) => {
  const s = sketch(), at = (a, b) => point(x + a, y + b, 0)
  for (const [a, b, c, d] of [[0, 0, 2, 0], [2, 3, 2, 0], [2, 3, 0, 3], [0, 0, 0, 3]]) line(s, at(a, b), at(c, d))
  rect(s, x + 1.7, y + 1, x + 2.3, y + 2); circle(s, x, y + 1.5, 0.4); circle(s, x + hole, y + 1.5, 0.3)
  return s
}
const up = (s, by, taper, op = NEW) => { const list = root.features.extrudeFeatures, i = list.createInput(most(s), op); i.setDistanceExtent(false, value(by)); if (taper) i.taperAngle = value(taper); return list.add(i).bodies.item(0) }
about(up(plate(0, 0), "5 mm")); about(up(plate(0, 5), "-5 mm"))
const tapered = sketch(); rect(tapered, 0, 10, 2, 12); circle(tapered, 1, 11, 0.3); up(tapered, "5 mm", "5 deg"); up(tapered, "-5 mm", "5 deg")
// Two circles that overlap, without what both have.
const pair = sketch(); circle(pair, 1, 15, 1); circle(pair, 1.6, 15, 0.7); up(pair, "5 mm")
// Swept from the sketch: straight, round a bend and round a slanted corner.
for (const [y, draw] of [[20, (s, at) => line(s, at(0, 0), at(0, 2))], [25, (s, at) => { const l = line(s, at(0, 0), at(0, 2)); s.sketchCurves.sketchArcs.addFillet(l, at(0, 1), line(s, l.endSketchPoint, at(-4, 2)), at(-1, 2), 1.5); return l }], [30, (s, at) => { const l = line(s, at(0, 0), at(0, 3)); line(s, l.endSketchPoint, at(-3, 5)); return l }]]) {
  const planes = root.constructionPlanes, i = planes.createInput(); i.setByOffset(XZ, value(`${y * 10} mm`)); const s = sketch(planes.add(i))
  about(sweep(most(plate(0, y - 1.5)), draw(s, (x, z) => s.modelToSketchSpace(point(x, s.origin.y, z)))).bodies.item(0))
}
// Part of a turn, towards either side.
for (const [y, angle] of [[35, "100 deg"], [40, "-100 deg"]]) { const i = root.features.revolveFeatures.createInput(most(plate(3, y)), root.yConstructionAxis, NEW); i.setAngleExtent(false, value(angle)); about(root.features.revolveFeatures.add(i).bodies.item(0)) }
// A side on the axis, where the two ends meet.
for (const [y, angle, corners] of [[60, "90 deg", [[0, 0], [0, 3], [2, 3], [2, 0]]], [65, "-90 deg", [[0, 3], [0, 0], [2, 0], [2, 3]]]]) {
  const s = sketch(), P = corners.map(([a, b]) => s.sketchPoints.add(point(a, y + b, 0))); P.forEach((p, i) => line(s, p, P[(i + 1) % 4]))
  const i = root.features.revolveFeatures.createInput(prof(s), root.yConstructionAxis, NEW); i.setAngleExtent(false, value(angle)); about(root.features.revolveFeatures.add(i).bodies.item(0))
}
// On the outline of a face that looks the other way afterwards, so that its lines turn round.
const slab = box(0, 70, 3, 72, "10 mm"); about(up(sketch(flat(slab.bodies.item(0), "z", true)), "2 mm"), 1)
slab.extentOne.distance.expression = "-10 mm"
// Back in the plane of the sketch, where only the edges at the start run as drawn: half a turn to either side, one with both
// ends and a slab in one face, and a sweep along half a circle.
const four = (y, corners) => { const s = sketch(), P = corners.map(([a, b]) => s.sketchPoints.add(point(a, y + b, 0))); P.forEach((p, i) => line(s, p, P[(i + 1) % 4])); return prof(s) }
const left = [[1, 0], [5, 0], [5, 3], [1, 3]], right = [[1, 3], [5, 3], [5, 0], [1, 0]]
box(-1, 81, 1, 82, "5 mm")
for (const [y, angle, corners, op] of [[80, "180 deg", left, JOIN], [85, "-180 deg", right, NEW]]) {
  const i = root.features.revolveFeatures.createInput(four(y, corners), root.yConstructionAxis, op); i.setAngleExtent(false, value(angle)); about(root.features.revolveFeatures.add(i).bodies.item(0))
}
const bow = sketch(XZ), spot = (x, z) => bow.modelToSketchSpace(point(x, 0, z))
about(sweep(four(90, left), bow.sketchCurves.sketchArcs.addByThreePoints(spot(3, 0), spot(-3, 6), spot(-9, 0))).bodies.item(0))
// What was a hole goes on as one where it comes over the rim, and a notch as a notch.
const moved = []
for (const [y, from, to] of [[45, 1, 1.9], [50, 1.9, 1], [55, 1, 1.2]]) {
  const s = sketch(); rect(s, 0, y, 2, y + 3); const c = circle(s, from, y + 1.5, 0.3); up(s, "5 mm")
  c.centerSketchPoint.move(C.Vector3D.create(to - from, 0, 0)); moved.push([c, from - to])
}
design.computeAll()
const said = root.bRepBodies.toArray().map(measureBody)
// Back again: a push or a pull cannot tell what a curve was before, nor which way round a profile was listed.
for (const [c, by] of moved) c.centerSketchPoint.move(C.Vector3D.create(by, 0, 0))
slab.extentOne.distance.expression = "10 mm"
return said
