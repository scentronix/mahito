// A pin of 0.1 x 2 mm on a plane of each kind, at (0.3, 0.7) of its sketch: where it stands shows the
// plane, the axes of its sketch and their origin. The planes are made from what goes before.
const planes = root.constructionPlanes
const plane = (kind, ...args) => { const i = planes.createInput(); i["setBy" + kind](...args); return planes.add(i) }
const pin = (kind, ...args) => { const s = root.sketches.addWithoutEdges(plane(kind, ...args)); circle(s, 0.3, 0.7, 0.1); return extrude(prof(s), "2 mm") }
const drawn = sketch(), slant = line(drawn, point(1, 2, 0), point(3, 3, 0)), spots = [[1, 0], [4, 1], [2, 5]].map(([x, y]) => drawn.sketchPoints.add(point(x, y, 0)))
const block = box(10, 0, 14, 3, "20 mm").bodies.item(0), corner = (x, y, z) => block.vertices.toArray().find(({ geometry: g }) => Math.hypot(g.x - x, g.y - y, g.z - z) < 1e-6)
const up = barrel(rod(20, 1, 1, "20 mm").bodies.item(0), 1), down = barrel(rod(20, -9, 1, "-20 mm").bodies.item(0), 1)
const tilted = plane("Angle", slant, value("25 deg"), XY)
pin("Offset", tilted, value("5 mm"))
pin("OffsetThroughPoint", tilted, corner(14, 3, 2))
pin("Angle", slant, value("12.34 deg"), tilted)
pin("Angle", root.zConstructionAxis, value("30 deg"), XZ)
pin("Angle", slant, value("40 deg"), YZ) // the line slants to the plane it is measured from
pin("TwoPlanes", XZ, YZ); pin("TwoPlanes", YZ, XZ); pin("TwoPlanes", tilted, XY)
pin("TwoPlanes", flat(block, "x", false), flat(block, "x", true))
pin("Tangent", up, value("30 deg"), XZ); pin("Tangent", down, value("30 deg"), XZ); pin("Tangent", up, value("0 deg"), YZ)
pin("TangentAtPoint", up, spots[1])
pin("ThreePoints", spots[0], corner(14, 3, 2), spots[2])
pin("TwoEdges", slant, line(drawn, point(5, 0, 0), point(7, 1, 0)))
pin("DistanceOnPath", slant, value(0.25))
pin("DistanceOnPath", turning(drawn, point(-5, 0, 0), point(-3, 0, 0), Math.PI / 2), value(0.5))
return measure()
