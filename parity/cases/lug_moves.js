// A cut ring has two walls from the same place, with the same faces around them. What is put on one
// of them stays on that one, however far they move together, and is exactly as wide as it is.
const py = design.userParameters.add("py", value("50 mm"), "mm", ""), s = sketch(), outer = circle(s, 0, 5, 2), inner = circle(s, 0, 5, 1)
s.geometricConstraints.addVerticalPoints(s.originPoint, outer.centerSketchPoint); s.geometricConstraints.addConcentric(outer, inner)
for (const c of [outer, inner]) s.sketchDimensions.addDiameterDimension(c, point(2, 2, 0))
s.sketchDimensions.addDistanceDimension(s.originPoint, outer.centerSketchPoint, F.DimensionOrientations.VerticalDimensionOrientation, point(3, 1, 0)).parameter.expression = "py"
extrude(s.profiles.toArray().sort((a, b) => area(b) - area(a))[0], "10 mm")
box(0.2, -30, 5, 30, "10 mm", CUT)
const wall = (last) => body().faces.toArray().filter(isPlane).filter((f) => Math.abs(f.geometry.normal.x) > 0.9 && Math.abs(f.centroid.x - 0.2) < 1e-6).sort((a, b) => a.centroid.y - b.centroid.y).at(last ? -1 : 0)
chamfer(wall(true).edges.toArray().filter((e) => isLine(e) && e.pointOnEdge.z > 0.9), "1 mm", false)
const face = wall(false), k = sketch(face)
for (const e of face.edges.toArray()) if (!k.profiles.count) k.project(e)
extrude(prof(k), "5 mm", JOIN)
const seen = [measure()]
for (const now of ["20 mm", "-80 mm", "60 mm"]) { py.expression = now; seen.push(measure()) }
return seen.flat()
