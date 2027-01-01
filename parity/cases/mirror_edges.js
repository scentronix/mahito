// Which way the edges of a mirrored feature and of a mirrored body run: the round ones by `turns`, all by `ways`.
const mirrors = root.features.mirrorFeatures, mirror = (it, plane = XZ) => mirrors.add(mirrors.createInput(collection(it), plane))
// Another plane for the bodies, as two alike in one place cannot be told apart.
const planes = root.constructionPlanes, off = planes.createInput(); off.setByOffset(XZ, value("600 mm")); const far = planes.add(off)
// Two lines and two arcs between x = 4.5 and 5.9.
const bent = (y) => {
  const s = sketch(), a = turning(s, point(4.5, y, 0), point(5.9, y - 0.3, 0), 0.5), b = turning(s, point(4.5, y, 0), point(5.3, y - 0.2, 0), 0.6)
  line(s, a.startSketchPoint, b.startSketchPoint); line(s, a.endSketchPoint, b.endSketchPoint); return prof(s)
}
const revolve = (y, by) => { const list = root.features.revolveFeatures, i = list.createInput(bent(y), root.yConstructionAxis, NEW); i.setAngleExtent(false, value(by)); return list.add(i) }
const round = (y, by) => { const s = sketch(XZ), at = (t) => s.modelToSketchSpace(point(5 * Math.cos(t), 0, 5 * Math.sin(t))); return sweep(bent(y), s.sketchCurves.sketchArcs.addByThreePoints(at(0), at(by / 2), at(by))) }
const both = (made) => { const own = made.bodies.item(0); mirror([made]); mirror([own], far) }
// Part of a turn to either side, as far as the plane of the sketch again, and all round.
both(revolve(5, "90 deg")); both(revolve(10, "-90 deg")); both(revolve(15, "180 deg")); both(revolve(20, "-180 deg")); both(revolve(25, "360 deg"))
both(round(30, Math.PI / 2)); both(round(35, Math.PI)); both(round(40, -Math.PI))
// A mirror of a mirror.
mirror([mirror([revolve(45, "90 deg")])], YZ)
// A hole in steps.
const plate = box(3, 49, 7, 51, "10 mm").bodies.item(0), on = sketch(flat(plate, "z", true)), holes = root.features.holeFeatures
const bore = holes.createCounterboreInput(value("5 mm"), value("9 mm"), value("3 mm"))
bore.setPositionBySketchPoint(on.sketchPoints.add(on.modelToSketchSpace(point(5.2, 50.1, 1)))); bore.setDistanceExtent(value("6 mm")); holes.add(bore)
mirror([plate])
// Each edge from end to end, and more so the farther out it is.
const ways = (b) => b.edges.toArray().filter((e) => e.geometry !== null).reduce((sum, e) => {
  const [p, q] = ends(e), far = (Math.abs(p.x + q.x) + 2 * Math.abs(p.y + q.y) + 3 * Math.abs(p.z + q.z)) / 100
  return [sum[0] + (q.x - p.x) * far, sum[1] + (q.y - p.y) * far, sum[2] + (q.z - p.z) * far]
}, [0, 0, 0])
return root.bRepBodies.toArray().map((b) => ({ ...measureBody(b), ways: ways(b) })).sort((a, b) => Math.round((a.centre[1] - b.centre[1]) * 1e3) || a.centre[0] - b.centre[0])
