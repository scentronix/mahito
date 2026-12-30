// Below zero a dimension measures on the other side; back above it, on the side it was drawn on.
// (At zero itself Fusion forgets which side that was, and Mahito does not.)
const across = F.DimensionOrientations.HorizontalDimensionOrientation, up = F.DimensionOrientations.VerticalDimensionOrientation
const off = design.userParameters.add("off", value("10 mm"), "mm", "")
const s = sketch(), G = s.geometricConstraints, D = s.sketchDimensions
const base = line(s, point(0, 0, 0), point(5, 0, 0)); base.isConstruction = true
base.startSketchPoint.isFixed = true; base.endSketchPoint.isFixed = true
const a = circle(s, 1, 2, 0.3), b = circle(s, -1, -2, 0.4), c = circle(s, 4, 1, 0.2), d = circle(s, 1, 6, 0.1)
for (const [round, r] of [[a, "6 mm"], [b, "8 mm"], [c, "4 mm"], [d, "2 mm"]]) D.addDiameterDimension(round, point(6, 6, 0)).parameter.expression = r
const by = (o, round, says) => { D.addDistanceDimension(s.originPoint, round.centerSketchPoint, o, point(3, 3, 0)).parameter.expression = says }
by(across, a, "off"); by(up, a, "20 mm"); by(across, b, "off"); by(up, b, "20 mm"); by(across, c, "40 mm")
D.addOffsetDimension(base, c.centerSketchPoint, point(4.5, 0.5, 0)).parameter.expression = "off"
const fixed = s.sketchPoints.add(point(0, 6, 0)); fixed.isFixed = true; G.addHorizontalPoints(fixed, d.centerSketchPoint)
D.addDistanceDimension(fixed, d.centerSketchPoint, F.DimensionOrientations.AlignedDimensionOrientation, point(0.5, 6.5, 0)).parameter.expression = "off"
s.profiles.toArray().forEach((p) => extrude(p, "10 mm"))
off.expression = "-15 mm"
const below = measure()
off.expression = "7 mm"
const above = measure()
off.expression = "-15 mm"
return [...below, ...above]
