// Unified threads: a coarse and a fine shaft, and tapped holes.
thread(barrel(rod(0, 0, 0.635, "30 mm").bodies.item(0), 0.635), screw("1/2-13 UNC", "2A", false))
thread(barrel(rod(3, 0, 0.3175, "30 mm").bodies.item(0), 0.3175), screw("1/4-28 UNF", "3A", false))
const block = box(5, 0, 11, 3, "20 mm").bodies.item(0)
const s = sketch(flat(block, "z", true)), holes = root.features.holeFeatures
for (const [x, wide, name] of [[6.5, "5.1 mm", "1/4-20 UNC"], [9.5, "9.9 mm", "7/16-20 UNF"]]) {
  const input = holes.createSimpleInput(value(wide))
  input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(x, 1.5, 2)))); input.setAllExtent(F.ExtentDirections.PositiveExtentDirection)
  input.setToTappedHole(screw(name, "2B", true)); input.isFullLength = true
  holes.add(input)
}
return measure()