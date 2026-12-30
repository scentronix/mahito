// A cut leaves two edges and two faces that came from the same place. What refers to one of them
// stays with it when a parameter moves everything.
const across = F.DimensionOrientations.HorizontalDimensionOrientation, up = F.DimensionOrientations.VerticalDimensionOrientation
const py = design.userParameters.add("py", value("50 mm"), "mm", "")
const s = sketch(), round = circle(s, 0, py.value, 1)
s.geometricConstraints.addVerticalPoints(s.originPoint, round.centerSketchPoint)
s.sketchDimensions.addDiameterDimension(round, point(2, 2, 0))
s.sketchDimensions.addDistanceDimension(s.originPoint, round.centerSketchPoint, up, point(3, 1, 0)).parameter.expression = "py"
extrude(prof(s), "10 mm")
box(0.8, -30, 3, 30, "10 mm", CUT)
chamfer(body().edges.toArray().filter(along("z")).filter((e) => e.pointOnEdge.y > py.value), "1 mm", false)
py.expression = "-80 mm"
return measure()
