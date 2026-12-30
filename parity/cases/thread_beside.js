// What a comparison goes by: how wide each thread is, and which faces go along one. Tapped holes in a row, one of
// them countersunk, and a shaft with a chamfer, once more in a component of its own that is placed twice.
box(0, 0, 9, 3, "20 mm")
const s = sketch(flat(body(), "z", true)), holes = root.features.holeFeatures
const tap = (input, x) => { input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(x, 1.5, 2)))); input.setDistanceExtent(value("15 mm")); input.setToTappedHole(screw("M10x1.5", "6H", true)); return holes.add(input) }
const first = tap(holes.createSimpleInput(value("8.5 mm")), 1.5)
tap(holes.createCountersinkInput(value("8.5 mm"), value("16 mm"), value("90 deg")), 7.5)
const row = root.features.rectangularPatternFeatures.createInput(collection([first]), root.xConstructionAxis, value("2"), value("30 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
root.features.rectangularPatternFeatures.add(row)
const shaft = rod(20, 0, 0.5, "30 mm").bodies.item(0)
chamfer([shaft.edges.toArray().find((e) => e.pointOnEdge.z > 2.9)], "1 mm")
thread(barrel(shaft, 0.5), screw("M10x1.5", "6g", false))
const own = root.occurrences.addNewComponent(C.Matrix3D.create()).component, t = own.sketches.add(own.xYConstructionPlane)
circle(t, 0, 0, 0.5)
const pin = own.features.extrudeFeatures.addSimple(t.profiles.item(0), value("30 mm"), NEW).sideFaces
own.features.threadFeatures.add(own.features.threadFeatures.createInput(collection([pin.item(0)]), screw("M10x1.5", "6g", false)))
const moved = C.Matrix3D.create(); moved.translation = vector(0, 9, 0); root.occurrences.addExistingComponent(own, moved)
const numbers = (list) => list.flat().sort((a, b) => a - b), sum = (list) => list.reduce((a, b) => a + b, 0)
return {
  wide: ma.threads().map((t) => t.diameter),
  beside: ma.measure({ each_face: true }).map((b) => b.each_face.filter((f) => f.beside).map((f) => ({ kind: f.kind, area: f.area, radii: numbers(f.beside.map((b) => b[0])), along: sum(f.beside.map((b) => b[1])) })).sort((a, b) => (a.kind < b.kind ? -1 : a.kind > b.kind ? 1 : a.area - b.area || a.along - b.along))),
}
