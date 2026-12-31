// Arcs of one circle, and lines in one line, that follow each other in an outline make one face, whatever sweeps it.
const on = (x, y, r, deg) => [x + r * Math.cos(deg * Math.PI / 180), y + r * Math.sin(deg * Math.PI / 180)]
// A closed outline from `from`: [x, y] is a line to there, and [x, y, mx, my] an arc to there by way of m.
const outline = (s, from, steps) => {
  let first, last, was = from
  steps.forEach((to, i) => {
    const begin = last ?? point(...was, 0), end = i + 1 < steps.length ? point(to[0], to[1], 0) : first
    const c = to.length === 2 ? line(s, begin, end) : s.sketchCurves.sketchArcs.addByThreePoints(begin, point(to[2], to[3], 0), end)
    // An arc can have its ends the other way about.
    const at = (p) => [c.startSketchPoint, c.endSketchPoint].sort((a, b) => Math.hypot(a.geometry.x - p[0], a.geometry.y - p[1]) - Math.hypot(b.geometry.x - p[0], b.geometry.y - p[1]))[0]
    first ??= at(was); last = at(to); was = to
  })
}
const ring = (s, x, y, r, ...at) => outline(s, on(x, y, r, at[0]), at.map((a, i) => { const b = at[i + 1] ?? at[0] + 360; return [...on(x, y, r, b), ...on(x, y, r, (a + b) / 2)] }))
const plate = (s, x, ...at) => { outline(s, [x, 0], [[x + 1, 0], [x + 4, 0], [x + 4, 4], [x, 4], [x, 0]]); ring(s, x + 2, 2, 1, ...at) }
const largest = (s) => s.profiles.toArray().sort((a, b) => area(b) - area(a))[0]
let s = sketch(); plate(s, 0, 0, 180); extrude(largest(s), "10 mm")
s = sketch(); plate(s, 10, 0, 180); extrude(largest(s), "-12 mm")
s = sketch(); ring(s, 22, 2, 1.5, 20, 140, 260); extrude(prof(s), "10 mm")
const half = Math.SQRT1_2
s = sketch(); outline(s, [31, 0], [[30, 1, 30 + half, half], [29, 0, 30 - half, half], [31, 0]]); extrude(prof(s), "14 mm")
// With a taper.
let input
for (const draw of [(s) => outline(s, [40, 0], [[41, 0], [44, 0], [44, 4], [40, 4], [40, 0]]), (s) => ring(s, 47, 2, 1, 30, 90)]) {
  s = sketch(); draw(s); input = root.features.extrudeFeatures.createInput(prof(s), NEW)
  input.setDistanceExtent(false, value("10 mm")); input.taperAngle = value("5 deg"); root.features.extrudeFeatures.add(input)
}
// Cut, and then a fillet round what is one edge.
box(50, 0, 54, 4, "20 mm")
s = sketch(); ring(s, 52, 2, 1, 0, 120, 240); extrude(prof(s), "20 mm", CUT)
fillet(body(6).edges.toArray().filter((e) => e.geometry.curveType === C.Curve3DTypes.Circle3DCurveType && e.geometry.center.z > 1), "2 mm")
// Turned about y: an upright side, a slanted and a level one, and a disc that makes a ring.
const turn = (steps, angle) => { s = sketch(); outline(s, ...steps); input = root.features.revolveFeatures.createInput(prof(s), root.yConstructionAxis, NEW); input.setAngleExtent(false, value(angle)); root.features.revolveFeatures.add(input) }
turn([[1, 10], [[1.5, 10], [3, 10], [3, 11], [3, 12], [2, 13], [1, 14], [1, 10]]], "360 deg")
turn([[1, 20], [[1.5, 20], [3, 20], [3, 21], [3, 22], [2, 23], [1, 24], [1, 20]]], "100 deg")
turn([[4, 30], [[2, 30, 3, 31], [4, 30, 3, 29]]], "90 deg")
// Along a line and round a bend.
const first = elbow(0, 60); s = facing((s, at) => { const [x, y] = at(60, 0); ring(s, x, y, 0.5, 0, 180) })
sweep(prof(s), first)
// A base flange with a corner cut off by two lines, a round one of two arcs and a hole of two halves, and an edge flange on it.
s = sketch(); outline(s, [60, 0], [[62, 0], [65, 0], [65.5, 0.5], [66, 1], [66, 3], [65 + half, 3 + half, ...on(65, 3, 1, 22.5)], [65, 4, ...on(65, 3, 1, 67.5)], [60, 4], [60, 0]]); ring(s, 62, 2, 1, 0, 180)
input = SM.flanges().createBaseFlangeInput([largest(s)]); input.orientation = F.FlangeOrientations.SideOneFlangeOrientation; SM.flanges().add(input)
SM.edge(SM.at(62.5, 0, 0), "10 mm")
// A joint on a rim in three pieces.
const move = C.Matrix3D.create(); move.translation = C.Vector3D.create(0, 20, 0)
const part = (draw) => { const o = root.occurrences.addNewComponent(move), own = o.component, s = own.sketches.add(own.xYConstructionPlane); draw(s); own.features.extrudeFeatures.addSimple(largest(s), value("10 mm"), NEW); return o }
const base = part((s) => plate(s, 0, 20, 140, 260)), pin = part((s) => ring(s, 0.5, 0, 1, 70, 200))
const rim = (o, high) => o.bRepBodies.item(0).edges.toArray().filter((e) => e.geometry.curveType === C.Curve3DTypes.Circle3DCurveType).sort((a, b) => b.geometry.center.z - a.geometry.center.z).at(high ? 0 : -1)
const spot = (e) => F.JointGeometry.createByCurve(e, F.JointKeyPointTypes.CenterKeyPoint)
const joint = root.joints.createInput(spot(rim(pin, false)), spot(rim(base, true))); joint.setAsRigidJointMotion(); root.joints.add(joint)
return [...measure(), ...root.occurrences.toArray().map((o) => { const { min, max, ...rest } = measureBody(o.bRepBodies.item(0)); return { ...rest, at: o.transform2.asArray() } })]
