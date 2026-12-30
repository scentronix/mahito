// A slot cuts a bar in two. What was done to one of the pieces stays with it when the other becomes
// the larger one, goes to what is left when the piece is gone, and is back on it when that is back.
const across = F.DimensionOrientations.HorizontalDimensionOrientation, xx = design.userParameters.add("xx", value("20 mm"), "mm", "")
const seen = []
for (const [i, far] of [false, true].entries()) {
  const y = i * 5, wide = 3 - i, s = sketch()
  box(0, y, 10, y + wide, "10 mm"); rect(s, 2, y, 3.5, y + wide)
  const sides = s.sketchCurves.sketchLines.toArray(), [first] = sides
  for (const l of sides) { const [a, b] = [l.startSketchPoint.geometry, l.endSketchPoint.geometry]; Math.abs(a.y - b.y) < 1e-9 ? s.geometricConstraints.addHorizontal(l) : s.geometricConstraints.addVertical(l) }
  s.sketchDimensions.addDistanceDimension(s.originPoint, first.startSketchPoint, across, point(1, y + 1, 0)).parameter.expression = "xx"
  s.sketchDimensions.addDistanceDimension(first.startSketchPoint, first.endSketchPoint, across, point(1, y + 1, 0))
  extrude(prof(s), "10 mm", CUT)
  const pieces = root.bRepBodies.toArray().filter((b) => Math.abs(b.boundingBox.minPoint.y - y) < 1e-6).sort((a, b) => a.boundingBox.minPoint.x - b.boundingBox.minPoint.x)
  fillet(pieces.at(far ? -1 : 0).edges.toArray().filter(along("x")).filter((e) => e.pointOnEdge.z > 0.9), "2 mm", false)
}
for (const now of ["80 mm", "90 mm", "20 mm", "-20 mm", "5 mm"]) { xx.expression = now; seen.push(...measure()) }
return seen
