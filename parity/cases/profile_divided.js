// The edge of a plate moves in under a circle on it, and divides the circle. A feature made from the
// whole circle goes on with the whole circle, and one made from both profiles with both of them.
const w = design.userParameters.add("w", value("40 mm"), "mm", ""), seen = []
const s = sketch(), sides = rect(s, 0, 0, 4, 3), across = F.DimensionOrientations.HorizontalDimensionOrientation
s.geometricConstraints.addCoincident(sides.item(0).startSketchPoint, s.originPoint)
for (const l of sides.toArray()) Math.abs(l.startSketchPoint.geometry.y - l.endSketchPoint.geometry.y) < 1e-9 ? s.geometricConstraints.addHorizontal(l) : s.geometricConstraints.addVertical(l)
s.sketchDimensions.addDistanceDimension(sides.item(0).startSketchPoint, sides.item(0).endSketchPoint, across, point(1, -1, 0)).parameter.expression = "w"
const plate = extrude(prof(s), "8 mm"), top = sketch(plate.endFaces.item(0)), at = top.modelToSketchSpace(point(3, 1.5, 0.8))
circle(top, at.x, at.y, 0.3)
extrude(smallest(top), "5 mm")
extrude(collection(top.profiles.toArray()), "2 mm")
const input = root.features.extrudeFeatures.createInput(smallest(top), CUT)
input.setDistanceExtent(false, value("-8 mm")); input.participantBodies = [plate.bodies.item(0)]
root.features.extrudeFeatures.add(input)
for (const now of ["31 mm", "28 mm", "40 mm"]) { w.expression = now; seen.push(...measure()) }
return seen
