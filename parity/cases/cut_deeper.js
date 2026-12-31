// A hole and a cut that get deeper keep to the upper of two plates: the only ones they changed when made.
const plate = (x, z) => {
  const level = root.constructionPlanes.createInput(); level.setByOffset(XY, value(`${z} mm`))
  const s = sketch(root.constructionPlanes.add(level)); rect(s, x, 0, x + 4, 4)
  return extrude(prof(s), "10 mm").bodies.item(0)
}
const [, left] = [plate(0, 0), plate(0, 10)], [, right] = [plate(6, 0), plate(6, 10)]
const on = sketch(flat(left, "z", true)), input = root.features.holeFeatures.createSimpleInput(value("10 mm"))
input.setPositionBySketchPoint(on.sketchPoints.add(on.modelToSketchSpace(point(2, 2, 2))))
input.setDistanceExtent(value("5 mm"))
const hole = root.features.holeFeatures.add(input)
const top = sketch(flat(right, "z", true)), at = top.modelToSketchSpace(point(8, 2, 2))
circle(top, at.x, at.y, 0.5)
const cut = extrude(smallest(top), "-5 mm", CUT)
hole.extentDefinition.distance.expression = "15 mm"
cut.extentOne.distance.expression = "-15 mm"
return measure()
