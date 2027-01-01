// Bodies and cuts with elliptical and spline sides: mirrored, in a row, round an axis, drilled, with a sketch on
// the end, and joined on the end.
const list = root.features, spline = (s, x, k = 1) => { s.sketchCurves.sketchFittedSplines.add(collection([[0, 0], [3, 1], [4, 4], [1, 3]].map(([a, b]) => point(x + a * k, b * k, 0)))).isClosed = true }
const ellipse = (s, x, y, R, r) => s.sketchCurves.sketchEllipses.add(point(x, y, 0), point(x + R, y, 0), point(x, y + r, 0))
const blob = sketch(); spline(blob, 1); const one = extrude(prof(blob), "10 mm")
list.mirrorFeatures.add(list.mirrorFeatures.createInput(collection([one.bodies.item(0)]), YZ))
const small = sketch(); spline(small, 10, 0.5)
const row = list.rectangularPatternFeatures.createInput(collection([extrude(prof(small), "5 mm")]), root.xConstructionAxis, value("3"), value("30 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
row.setDirectionTwo(root.yConstructionAxis, value("1"), value("0 mm")); list.rectangularPatternFeatures.add(row)
const disc = rod(0, 20, 6, "10 mm"), slot = sketch(); ellipse(slot, 4, 20, 1, 0.5)
const centre = sketch(XZ), foot = centre.modelToSketchSpace(point(0, 0, 0)); foot.z = 0
const round = list.circularPatternFeatures.createInput(collection([extrude(prof(slot), "10 mm", CUT)]), disc.faces.toArray().find((f) => !isPlane(f)))
round.quantity = value("5"); round.totalAngle = value("360 deg"); list.circularPatternFeatures.add(round)
const oval = sketch(); ellipse(oval, 45, 0, 3, 1.5); const bar = extrude(prof(oval), "20 mm"), seen = root.sketches.add(flat(bar.bodies.item(0), "z", true))
const last = sketch(); spline(last, 30); const top = extrude(prof(last), "20 mm"), end = flat(top.bodies.item(0), "z", true), on = root.sketches.addWithoutEdges(end)
const hole = list.holeFeatures.createSimpleInput(value("6 mm")); hole.setPositionBySketchPoint(on.sketchPoints.add(on.modelToSketchSpace(point(32.2, 2, 2)))); hole.setDistanceExtent(value("10 mm")); list.holeFeatures.add(hole)
const boss = root.sketches.addWithoutEdges(flat(bar.bodies.item(0), "z", true)); circle(boss, 45, 0, 0.7); extrude(prof(boss), "5 mm", JOIN)
return [...measure(), seen.profiles.toArray().map(area), seen.sketchCurves.sketchEllipses.toArray().map((e) => [e.majorAxisRadius, e.minorAxisRadius, e.length])]
