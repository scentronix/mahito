// What hangs on the lines of an outline when its face turns over and back, projected onto a plane above it and in a
// sketch on it: circles and triangles held by dimensions, a ring round it, half a circle on an edge, a triangle between
// lines from its corners, and a row, a turn and a plane along one of its lines. Then a groove divides two of the faces,
// goes, and is there again.
const thick = design.userParameters.add("thick", value("5 mm"), "mm", ""), grooves = [], above = root.constructionPlanes.createInput(); above.setByOffset(XY, value("30 mm")); const high = root.constructionPlanes.add(above)
let x = 0, height = 20
const block = () => box(x, 0, x + 4, 3, "thick").bodies.item(0)
// All that is drawn on them is as high as nothing else.
const lift = (profile) => extrude(profile, (height += 1) / 10 + " mm")
const spot = (s, dx, y) => { const p = s.modelToSketchSpace(point(x + dx, y, s.origin.z)); return point(p.x, p.y, 0) }
const lines = (s) => s.sketchCurves.sketchLines.toArray()
// The line of the outline at the smallest x or y, or the largest.
const by = (s, axis, sign) => { const at = (l) => l.startSketchPoint.worldGeometry[axis] + l.endSketchPoint.worldGeometry[axis]; return lines(s).sort((a, b) => sign * (at(b) - at(a)))[0] }
const small = (dx, y) => box(x + dx, y, x + dx + 1, y + 1, (height += 1) / 10 + " mm").bodies.item(0)
const fixed = (s, dx, y) => { const p = s.sketchPoints.add(spot(s, dx, y)); p.isFixed = true; return p }
const three = (s) => s.profiles.toArray().filter((p) => p.profileLoops.item(0).profileCurves.count === 3).sort((a, b) => area(a) - area(b))[0]
const scenes = [
  (s) => { const c = s.sketchCurves.sketchCircles.addByCenterRadius(spot(s, 1, 1), 0.2); s.sketchDimensions.addOffsetDimension(by(s, "x", -1), c.centerSketchPoint, spot(s, 0.5, 2)); lift(smallest(s)) },
  (s) => {
    const side = by(s, "x", -1), l = line(s, spot(s, 1, 0.5), spot(s, 1, 2)), to = fixed(s, 2, 1); s.geometricConstraints.addParallel(l, side)
    s.sketchDimensions.addOffsetDimension(side, l, spot(s, 0.5, 2)); line(s, l.startSketchPoint, to); line(s, l.endSketchPoint, to); lift(three(s))
  },
  (s) => {
    const foot = by(s, "y", -1), l = line(s, spot(s, 1, 1), spot(s, 2, 1.5)), to = fixed(s, 1.2, 2); l.startSketchPoint.isFixed = true
    s.sketchDimensions.addAngularDimension(foot, l, spot(s, 2, 1.2)); line(s, l.startSketchPoint, to); line(s, l.endSketchPoint, to); lift(three(s))
  },
  (s) => { s.sketchCurves.sketchCircles.addByCenterRadius(spot(s, 2, 1.5), 5); lift(s.profiles.toArray().sort((a, b) => area(b) - area(a))[0]) },
  (s) => {
    s.sketchCurves.sketchCircles.addByCenterRadius(spot(s, 4, 1.5), 1); const middle = (p) => s.sketchToModelSpace(p.areaProperties().centroid).x
    lift(s.profiles.toArray().filter((p) => area(p) < 1.7).sort((a, b) => middle(a) - middle(b))[0])
  },
  (s) => { const to = fixed(s, 1, 1.2); for (const l of lines(s)) line(s, l.startSketchPoint, to); lift(smallest(s)) },
  (s) => {
    const list = root.features.rectangularPatternFeatures, i = list.createInput(collection([small(8, 0)]), by(s, "y", -1), value("2"), value("20 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
    if ("quantityTwo" in i) i.quantityTwo = value("1") // Without it Fusion makes three.
    list.add(i)
  },
  (s) => { const list = root.features.circularPatternFeatures, i = list.createInput(collection([small(1, 5)]), by(s, "y", 1)); i.quantity = value("2"); i.totalAngle = value("40 deg"); list.add(i) },
  (s) => { const i = root.constructionPlanes.createInput(); i.setByDistanceOnPath(by(s, "y", -1), value("0.25")); const on = sketch(root.constructionPlanes.add(i)); circle(on, 0, 0, 0.3); lift(prof(on)) },
]
for (const make of scenes) for (const on of [false, true]) { const top = flat(block(), "z", true), s = sketch(on ? top : high); if (!on) s.project(top); make(s); x += 20 }
for (const on of [false, true]) {
  const b = block(), w = sketch(high); rect(w, x + 1.5, -1, x + 2, 5); const i = root.features.extrudeFeatures.createInput(prof(w), CUT); i.setSymmetricExtent(value("100 mm"), true); i.participantBodies = [b]
  const groove = root.features.extrudeFeatures.add(i); groove.isSuppressed = true; grooves.push(groove)
  const top = flat(b, "z", true), s = sketch(on ? top : high); if (!on) s.project(top)
  const from = by(s, "x", -1).startSketchPoint, [p, q] = [fixed(s, 1, 1.2), fixed(s, 1.2, 2)]; line(s, from, p); line(s, from, q); line(s, p, q); lift(three(s)); x += 20
}
// Copies are as large as what they are copies of, but for the last digits, so those don't count for the order.
const key = (b) => [-b.volume, ...b.centre].map((v) => Math.round(v * 1e6))
const all = () => measure().map((b) => [key(b), b]).sort(([p], [q]) => p.map((v, i) => v - q[i]).find((d) => d !== 0) ?? 0).map(([, b]) => b)
const seen = [all()], turn = (to) => { thick.expression = to; seen.push(all()) }
const divide = (to) => { for (const f of grooves) f.isSuppressed = !to; seen.push(all()) }
turn("-5 mm"); turn("5 mm"); divide(true); divide(false); divide(true)
return seen
