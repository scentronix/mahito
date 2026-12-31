// Extrusions up to something and from something: a slanted face, a plane, a corner, round faces, a body with a
// step, on both sides, off its face, leaning, and after what it goes up to has moved.
const list = root.features.extrudeFeatures, UP = F.ExtentDirections.PositiveExtentDirection
const to = (e, d, chain = false) => F.ToEntityExtentDefinition.create(e, chain, d ? value(d) : null), at = (e, d = "0 mm") => F.FromEntityStartDefinition.create(e, value(d))
const make = (profile, set, op = NEW) => { const input = list.createInput(profile, op); set(input); return list.add(input) }
const until = (x, end, angle = "0 deg", set = () => {}) => { const s = sketch(); rect(s, x, 0, x + 1, 1); return make(prof(s), (i) => { set(i); i.setOneSideExtent(end, UP, value(angle)) }) }
const beside = (points) => { // in the plane of x and z, 2 cm to each side
  const s = sketch(XZ), p = points.map(([x, z]) => s.modelToSketchSpace(point(x, 0, z))), first = line(s, p[0], p[1]); let last = first
  for (const q of p.slice(2)) last = line(s, last.endSketchPoint, q)
  line(s, last.endSketchPoint, first.startSketchPoint)
  return make(prof(s), (i) => i.setSymmetricExtent(value("40 mm"), true)).bodies.item(0)
}
const leans = (b) => b.faces.toArray().find((f) => { const n = f.geometry.normal; return Math.abs(n.x) > 0.05 && Math.abs(n.z) > 0.05 })
const plane = (d) => { const i = root.constructionPlanes.createInput(); i.setByOffset(XY, value(d)); return root.constructionPlanes.add(i) }
const across = (x, z, r) => { const s = sketch(XZ), p = s.modelToSketchSpace(point(x, 0, z)); circle(s, p.x, p.y, r); return barrel(make(prof(s), (i) => i.setSymmetricExtent(value("40 mm"), true)).bodies.item(0), r) }
const roof = (x) => leans(beside([[x - 1, 3], [x + 2, 3.6], [x + 2, 5], [x - 1, 5]])), ramp = (x) => leans(beside([[x - 1, -1], [x + 2, -0.4], [x + 2, -2], [x - 1, -2]]))
until(0, to(roof(0), "2 mm"), "3 deg")
const high = plane("25 mm"); until(5, to(high))
const corner = roof(10).body.vertices.toArray().find((v) => Math.abs(v.geometry.z - 3.6) < 1e-6); until(10, to(corner))
until(15, to(across(15.4, 5, 2)))
const far = to(across(20.4, 5, 2)); far.isMinimumSolution = false; until(20, far)
const step = beside([[24, 2], [25.4, 2], [25.4, 3], [27, 3], [27, 4], [24, 4]]); until(25, to(step))
const [below, above] = [ramp(30), roof(30)]; until(30, to(above), "0 deg", (i) => { i.startExtent = at(below) })
const low = across(35.4, -3, 2); until(35, F.DistanceExtentDefinition.create(value("20 mm")), "0 deg", (i) => { i.startExtent = at(low) })
const [under, over] = [ramp(40), roof(40)], s = sketch(); rect(s, 40, 0, 41, 1)
make(prof(s), (i) => i.setTwoSidesExtent(to(over), to(under), value("2 deg"), value("-2 deg")))
high.definition.offset.expression = "-15 mm"
return measure().sort((a, b) => Math.round((a.centre[0] - b.centre[0]) * 1e3) || Math.round((a.centre[1] - b.centre[1]) * 1e3) || a.centre[2] - b.centre[2])
