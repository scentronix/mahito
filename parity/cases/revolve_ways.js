// Revolutions by an angle each way, one of them below zero, and up to a plane, a slanted plane and a corner.
const list = root.features.revolveFeatures
const turn = (y, set) => { const s = sketch(); rect(s, 1, y, 2, y + 1); const input = list.createInput(prof(s), root.yConstructionAxis, NEW); set(input); return list.add(input) }
const two = turn(0, (i) => i.setTwoSideAngleExtent(value("50.25 deg"), value("20 deg")))
turn(2, (i) => i.setTwoSideAngleExtent(value("90 deg"), value("-30 deg")))
turn(4, (i) => i.setOneSideToExtent(YZ))
const beside = root.constructionPlanes.createInput(); beside.setByOffset(XY, value("6 mm")); const level = root.constructionPlanes.add(beside)
turn(6, (i) => i.setOneSideToExtent(level))
const s = sketch(YZ), at = (y, z) => s.modelToSketchSpace(point(0, y, z)), p = [[7.5, 0.4], [10.5, 0.7], [10.5, 3], [7.5, 3]].map((q) => at(...q))
const first = line(s, p[0], p[1]), next = line(s, first.endSketchPoint, p[2]), last = line(s, next.endSketchPoint, p[3]); line(s, last.endSketchPoint, first.startSketchPoint)
const input = root.features.extrudeFeatures.createInput(prof(s), NEW); input.setSymmetricExtent(value("60 mm"), true)
const wedge = root.features.extrudeFeatures.add(input).bodies.item(0)
turn(8.5, (i) => i.setOneSideToExtent(wedge.faces.toArray().find((f) => Math.abs(f.geometry.normal.y) > 0.05 && Math.abs(f.geometry.normal.z) > 0.05)))
two.extentDefinition.angleTwo.expression = "35 deg"; level.definition.offset.expression = "8 mm"
return measure().sort((a, b) => Math.round((a.centre[0] - b.centre[0]) * 1e3) || Math.round((a.centre[1] - b.centre[1]) * 1e3) || a.centre[2] - b.centre[2])
