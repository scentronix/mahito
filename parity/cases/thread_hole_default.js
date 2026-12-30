// A tapped hole that is not told how long its thread is gets 10 mm of it, below its counterbore.
box(0, 0, 6, 3, "25 mm")
const s = sketch(flat(body(), "z", true)), holes = root.features.holeFeatures
const lengths = [holes.createSimpleInput(value("6.8 mm")), holes.createCounterboreInput(value("6.8 mm"), value("14 mm"), value("6 mm"))].map((input, i) => {
  input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(1.5 + 3 * i, 1.5, 2.5))))
  input.setDistanceExtent(value("20 mm"))
  input.setToTappedHole(screw("M8x1.25", "6H", true))
  const { thread } = holes.add(input)
  return [thread.threadLength.value, thread.threadOffset.value]
})
return { lengths, bodies: measure() }