// Axes and points of each kind, by what is made with them: a small block turned by 50 degrees about each
// axis, and a pin on a plane through three of the points at a time. A mirror goes in a tilted plane.
const made = (list) => (kind, ...args) => { const i = list.createInput(); i["setBy" + kind](...args); return list.add(i) }
const plane = made(root.constructionPlanes), axis = made(root.constructionAxes), dot = made(root.constructionPoints)
const turned = (a) => {
  const list = root.features.circularPatternFeatures, i = list.createInput(collection([block]), a)
  i.quantity = value("2"); i.totalAngle = value("50 deg"); return list.add(i)
}
const pin = (...points) => { const s = root.sketches.addWithoutEdges(plane("ThreePoints", ...points)); circle(s, 0.3, 0.7, 0.1); return extrude(prof(s), "2 mm") }
const drawn = sketch(), slant = line(drawn, point(1, 2, 0), point(3, 3, 0)), other = line(drawn, point(5, 0, 0), point(5, 1, 0)), rim = circle(drawn, 7, 7, 1)
const block = box(10, 0, 14, 3, "20 mm").bodies.item(0), corner = (x, y, z) => block.vertices.toArray().find(({ geometry: g }) => Math.hypot(g.x - x, g.y - y, g.z - z) < 1e-6)
const low = barrel(rod(20, 1, 1, "-20 mm").bodies.item(0), 1), end = sketch().sketchPoints.add(point(24, 4, 0))
const tilted = plane("Angle", slant, value("25 deg"), XY)
turned(axis("CircularFace", low)); turned(axis("Edge", slant)); turned(axis("TwoPoints", corner(10, 0, 0), corner(14, 3, 0)))
turned(axis("TwoPlanes", XZ, tilted)); turned(axis("NormalToFaceAtPoint", low, end)); turned(axis("PerpendicularAtPoint", flat(block, "x", true), corner(14, 3, 2)))
const at = {
  corner: dot("Point", corner(14, 3, 2)), centre: dot("Center", rim), crossing: dot("TwoEdges", slant, other), // (5, 4), past the end of both
  pierced: dot("EdgePlane", axis("Edge", slant), YZ), planes: dot("ThreePlanes", flat(block, "x", true), tilted, XZ), part: dot("DistanceOnPath", slant, value(0.25)),
}
pin(at.corner, at.centre, at.crossing); pin(at.pierced, at.planes, at.centre); pin(at.part, at.corner, at.centre)
const mirrors = root.features.mirrorFeatures
mirrors.add(mirrors.createInput(collection([block]), tilted))
// Parts of a ring about an axis beside it, forwards, back and both ways, a hole drilled on a tilted plane, and a sweep begun on a plane across its path.
for (const [x, both, angle] of [[30, false, "200 deg"], [50, false, "-200 deg"], [60, true, "60 deg"]]) {
  const round = sketch(), beside = line(round, point(x + 2, 0, 0), point(x + 2, 1, 0)); circle(round, x, 0, 0.5)
  const turn = root.features.revolveFeatures.createInput(prof(round), axis("Edge", beside), NEW)
  turn.setAngleExtent(both, value(angle)); root.features.revolveFeatures.add(turn)
}
const path = line(sketch(), point(40, 0, 0), point(43, 4, 0)), start = sketch(plane("DistanceOnPath", path, value(0))); circle(start, 0, 0, 0.5)
sweep(prof(start), path)
return measure()
