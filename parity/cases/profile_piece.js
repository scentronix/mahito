// The piece of a circle that is on the plate stays that piece, also where the edge that divides the
// circle passes the middle of it.
const w = design.userParameters.add("w", value("31 mm"), "mm", ""), seen = []
const s = sketch(), sides = rect(s, 0, 0, 3.1, 3), across = F.DimensionOrientations.HorizontalDimensionOrientation
s.geometricConstraints.addCoincident(sides.item(0).startSketchPoint, s.originPoint)
for (const l of sides.toArray()) Math.abs(l.startSketchPoint.geometry.y - l.endSketchPoint.geometry.y) < 1e-9 ? s.geometricConstraints.addHorizontal(l) : s.geometricConstraints.addVertical(l)
s.sketchDimensions.addDistanceDimension(sides.item(0).startSketchPoint, sides.item(0).endSketchPoint, across, point(1, -1, 0)).parameter.expression = "w"
const plate = extrude(prof(s), "8 mm"), top = sketch(plate.endFaces.item(0)), at = top.modelToSketchSpace(point(3, 1.5, 0.8))
circle(top, at.x, at.y, 0.3)
const x = (p) => top.sketchToModelSpace(p.areaProperties().centroid).x
extrude(top.profiles.toArray().filter((p) => area(p) < 1).sort((p, q) => x(p) - x(q))[0], "5 mm")
for (const now of ["31 mm", "28 mm", "32 mm"]) { w.expression = now; seen.push(...measure()) }
return seen
