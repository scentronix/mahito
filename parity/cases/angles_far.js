// Angles set to far from what is drawn, and past 180 degrees: a line stays on the side it was on.
for (const [i, [from, to]] of [[45, 200], [30, 150], [-60, 300], [45, -100]].entries()) {
  const s = root.sketches.add(root.xYConstructionPlane), L = s.sketchCurves.sketchLines, D = s.sketchDimensions
  const at = (r, a) => point(10 * i + r * Math.cos(a * Math.PI / 180), r * Math.sin(a * Math.PI / 180), 0)
  const p = L.addByTwoPoints(at(0, 0), at(3, 0)), q = L.addByTwoPoints(p.startSketchPoint, at(2, from))
  L.addByTwoPoints(p.endSketchPoint, q.endSketchPoint)
  s.geometricConstraints.addHorizontal(p)
  p.startSketchPoint.isFixed = true
  D.addDistanceDimension(p.startSketchPoint, p.endSketchPoint, 0, at(1, -from))
  D.addDistanceDimension(q.startSketchPoint, q.endSketchPoint, 0, at(1, 2 * from))
  D.addAngularDimension(p, q, at(1, from / 2)).parameter.expression = to + " deg"
  root.features.extrudeFeatures.addSimple(prof(s), value("5 mm"), NEW)
}
return measure()
