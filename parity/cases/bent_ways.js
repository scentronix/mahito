// Ellipses and splines the ways that are exact for any curve: from an offset, to both sides, up to and from a level
// plane, by two angles on one side and up to a plane through the axis. Which way their edges run, and where they start.
const all = root.features.extrudeFeatures, spins = root.features.revolveFeatures, UP = F.ExtentDirections.PositiveExtentDirection
const dist = (x) => F.DistanceExtentDefinition.create(value(x)), level = (z) => { const i = root.constructionPlanes.createInput(); i.setByOffset(XY, value(z)); return root.constructionPlanes.add(i) }
const oval = (x) => { const s = sketch(); s.sketchCurves.sketchEllipses.add(point(x, 5, 0), point(x + 2, 5, 0), point(x, 6, 0)); return prof(s) }
const blob = (x) => { const s = sketch(); s.sketchCurves.sketchFittedSplines.add(collection([point(x, 5, 0), point(x + 3, 5, 0), point(x + 1, 8, 0)])).isClosed = true; return prof(s) }
const make = (p, set) => { const i = all.createInput(p, NEW); set(i); return all.add(i) }, turn = (p, set) => { const i = spins.createInput(p, root.yConstructionAxis, NEW); set(i); return spins.add(i) }
const aside = (angle) => { const i = root.constructionPlanes.createInput(); i.setByAngle(root.yConstructionAxis, value(angle), XY); return root.constructionPlanes.add(i) }
let x = 0
const ways = [
  (p) => make(p, (i) => { i.startExtent = F.OffsetStartDefinition.create(value("5 mm")); i.setDistanceExtent(false, value("10 mm")) }),
  (p) => make(p, (i) => i.setTwoSidesExtent(dist("10 mm"), dist("5 mm"))),
  (p) => make(p, (i) => i.setTwoSidesExtent(dist("10 mm"), dist("-5 mm"))),
  (p) => make(p, (i) => i.setOneSideExtent(F.ToEntityExtentDefinition.create(level("20 mm"), false), UP)),
  (p) => make(p, (i) => { i.startExtent = F.FromEntityStartDefinition.create(level("20 mm"), value("0 mm")); i.setDistanceExtent(false, value("10 mm")) }),
  (p) => turn(p, (i) => i.setTwoSideAngleExtent(value("70 deg"), value("-20 deg"))),
  (p) => turn(p, (i) => i.setOneSideToExtent(aside("-50 deg"))),
]
const numbers = ({ x, y, z }) => [x, y, z], told = (e) => { const g = e.geometry; return [CURVE[g.curveType], ["NurbsCurve3D", "Line3D"].includes(CURVE[g.curveType]) ? numbers(e.startVertex.geometry) : numbers(g.normal), numbers(e.pointOnEdge)] }
const edges = ways.flatMap((way) => [oval, blob].map((p) => way(p((x += 10))).bodies.item(0).edges.toArray().map(told)))
return { edges, all: measure() }
