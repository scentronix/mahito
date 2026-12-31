// What a design is made from changes, and its planes, axes and points go along with it. A sketch on a plane
// that tilts keeps its y as well as it can, and does not go all the way back with the plane.
const P = (name, says, unit = "mm") => design.userParameters.add(name, value(says), unit, "")
const tall = P("tall", "20 mm"), wide = P("wide", "10 mm"), tilt = P("tilt", "0 deg", "deg"), where = P("where", "30 mm")
const made = (list) => (kind, ...args) => { const i = list.createInput(); i["setBy" + kind](...args); return list.add(i) }
const plane = made(root.constructionPlanes), axis = made(root.constructionAxes), dot = made(root.constructionPoints)
const pin = (on) => { const s = root.sketches.addWithoutEdges(on); circle(s, 0.3, 0.7, 0.1); return extrude(prof(s), "2 mm").bodies.item(0) }
const block = box(10, 0, 14, 3, "tall").bodies.item(0), corner = (x, y, z) => block.vertices.toArray().find(({ geometry: g }) => Math.hypot(g.x - x, g.y - y, g.z - z) < 1e-6)
const s = sketch(); circle(s, 20, 1, 0.5)
s.sketchDimensions.addDiameterDimension(s.sketchCurves.sketchCircles.item(0), point(21, 2, 0)).parameter.expression = "wide"
const wall = extrude(prof(s), "20 mm").sideFaces.item(0), hinge = line(sketch(), point(2, 1, 0), point(4, 2, 0))
const tilting = plane("Angle", hinge, value("tilt"), XY)
const a = pin(tilting)
pin(plane("Offset", tilting, value("where")))
pin(plane("TwoPlanes", flat(block, "z", false), flat(block, "z", true)))
pin(plane("Tangent", wall, value("tilt"), XZ))
pin(plane("ThreePoints", dot("Point", corner(10, 0, 2)), dot("Point", corner(14, 0, 2)), sketch().sketchPoints.add(point(3, 9, 0))))
const list = root.features.circularPatternFeatures, copies = list.createInput(collection([a]), axis("TwoPoints", corner(10, 0, 0), corner(14, 3, 2)))
copies.quantity = value("2"); copies.totalAngle = value("90 deg"); list.add(copies)
const first = measure()
tilt.expression = "30 deg"; tall.expression = "25 mm"; wide.expression = "14 mm"; where.expression = "-12 mm"
const changed = measure()
tilt.expression = "0 deg"; tall.expression = "20 mm"
return [...first, ...changed, ...measure()]
