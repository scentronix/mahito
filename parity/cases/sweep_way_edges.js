// The same round the edges of bodies: the rims of a rod that was extruded up and of one down, that of a hole, and
// those of plates with round corners, of which the near one runs as it was drawn, here with two sides the other way.
const disc = (x, y, z) => { const i = root.constructionPlanes.createInput(); i.setByOffset(YZ, value(x)); const s = root.sketches.add(root.constructionPlanes.add(i)), m = s.modelToSketchSpace(point(x, y, z)); circle(s, m.x, m.y, 0.2); return prof(s) }
const go = (x, y, z, edge) => sweep(disc(x, y, z), edge, NEW, (input) => { input.distanceOne = value("0.15") })
const rim = (b, z) => b.edges.toArray().filter((e) => Math.abs(e.startVertex.geometry.z - z) + Math.abs(e.endVertex.geometry.z - z) < 1e-6)
const bar = (y, h) => rod(0, y, 3, h).bodies.item(0)
go(0, -3, 1, rim(bar(0, 1), 1)[0]); go(0, 7, -1, rim(bar(10, -1), -1)[0]); go(0, 17, 0, rim(bar(20, 1), 0)[0])
{ const s = sketch(); rect(s, -5, 25, 5, 35); circle(s, 0, 30, 3); const b = extrude(s.profiles.toArray().find((p) => p.profileLoops.count === 2), 1).bodies.item(0); go(0, 27, 1, rim(b, 1).find((e) => !isLine(e))) }
const plate = (y) => {
  const s = sketch(), A = s.sketchCurves.sketchArcs, a = line(s, point(-2, y - 3, 0), point(2, y - 3, 0)), b = line(s, point(3, y + 2, 0), point(3, y - 2, 0)), c = line(s, point(2, y + 3, 0), point(-2, y + 3, 0)), d = line(s, point(-3, y - 2, 0), point(-3, y + 2, 0))
  A.addByCenterStartEnd(point(2, y - 2, 0), a.endSketchPoint, b.endSketchPoint); A.addByCenterStartEnd(point(2, y + 2, 0), b.startSketchPoint, c.startSketchPoint)
  A.addByCenterStartEnd(point(-2, y + 2, 0), c.endSketchPoint, d.endSketchPoint); A.addByCenterStartEnd(point(-2, y - 2, 0), d.startSketchPoint, a.startSketchPoint)
  return extrude(prof(s), 1).bodies.item(0)
}
const at = (b, z, x, y) => rim(b, z).find((e) => Math.hypot(e.pointOnEdge.x - x, e.pointOnEdge.y - y) < 1.2)
go(0, 37, 1, at(plate(40), 1, 0, 37)); go(0, 47, 0, at(plate(50), 0, 0, 47)); go(0, 57, 0, at(plate(60), 0, 2.7, 57.3))
return measure()
