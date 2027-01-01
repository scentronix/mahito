// The axes of an ellipse with its third point on either side of the first axis, and after a dimension for the second.
const P = (p) => [p.geometry.x, p.geometry.y], tips = (l) => [P(l.startSketchPoint), P(l.endSketchPoint)]
const look = (c) => [c.geometry.normal.z, c.majorAxis.x, c.majorAxis.y, c.majorAxisRadius, c.minorAxisRadius, ...tips(c.majorAxisLine), ...tips(c.minorAxisLine)]
return [[[2, 0], [0, 1]], [[2, 0], [0, -1]], [[1, 0], [0, 2]], [[1, 0], [0, -2]], [[2, 0], [0.5, -1]]].map(([a, b]) => {
  const s = sketch(), c = s.sketchCurves.sketchEllipses.add(point(3, 3, 0), point(3 + a[0], 3 + a[1], 0), point(3 + b[0], 3 + b[1], 0)), was = look(c)
  s.sketchDimensions.addEllipseMinorRadiusDimension(c, point(5, 5, 0)).parameter.expression = "15 mm"
  return [was, look(c)]
})
