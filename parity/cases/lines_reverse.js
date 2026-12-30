// A length below zero turns a line round. What is measured from that line stays where it was: on the
// same side of it, and at the same slant.
const O = F.DimensionOrientations, ALONG = O.AlignedDimensionOrientation, w = design.userParameters.add("w", value("30 mm"), "mm", "")
const begin = (x) => { const s = sketch(); return { s, x, G: s.geometricConstraints, D: s.sketchDimensions, L: s.sketchCurves.sketchLines, at: (a, b) => point(x + a, b, 0) } }
const by = (dimension) => { dimension.parameter.expression = "w" }
const loop = ({ L, at }, ...corners) => {
  const lines = [L.addByTwoPoints(at(...corners[0]), at(...corners[1]))]
  for (const c of corners.slice(2)) lines.push(L.addByTwoPoints(lines.at(-1).endSketchPoint, at(...c)))
  lines.push(L.addByTwoPoints(lines.at(-1).endSketchPoint, lines[0].startSketchPoint)); lines[0].startSketchPoint.isFixed = true
  return lines
}
{ // square corners, aligned lengths
  const k = begin(0), { s, G, D, at } = k, [a, b, c, d] = loop(k, [0, 0], [3, 0], [3, 3], [0, 3])
  G.addHorizontal(a); G.addPerpendicular(a, b); G.addParallel(a, c); G.addPerpendicular(c, d)
  D.addDistanceDimension(a.startSketchPoint, a.endSketchPoint, ALONG, at(1, -1)); by(D.addDistanceDimension(b.startSketchPoint, b.endSketchPoint, ALONG, at(4, 1)))
  extrude(prof(s), "10 mm")
}
{ // distances between opposite sides, both of them
  const k = begin(20), { s, G, D, at } = k, [a, b, c, d] = loop(k, [0, 0], [3, 0], [3, 3], [0, 3])
  G.addHorizontal(a); G.addHorizontal(c); G.addVertical(b); G.addVertical(d)
  by(D.addOffsetDimension(a, c, at(5, 1))); by(D.addOffsetDimension(d, b, at(1, 5)))
  extrude(prof(s), "10 mm")
}
{ // a slanted side at an angle
  const k = begin(40), { s, G, D, at } = k, [a, b, c, d] = loop(k, [0, 0], [4, 0], [5.5, 2.598], [1.5, 2.598])
  G.addHorizontal(a); G.addParallel(a, c); G.addParallel(b, d); D.addDistanceDimension(a.startSketchPoint, a.endSketchPoint, ALONG, at(2, -1))
  D.addAngularDimension(a, d, at(1, 0.5)); by(D.addDistanceDimension(b.startSketchPoint, b.endSketchPoint, ALONG, at(6, 1)))
  extrude(prof(s), "10 mm")
}
{ // a pin at a distance from a line, and the line's own length
  const { s, G, D, L, at } = begin(60), a = L.addByTwoPoints(at(0, 0), at(3, 0)), pin = s.sketchCurves.sketchCircles.addByCenterRadius(at(1, 1), 0.3)
  a.startSketchPoint.isFixed = true; G.addHorizontal(a); D.addDiameterDimension(pin, at(2, 2)); D.addOffsetDimension(a, pin.centerSketchPoint, at(2, 0.5))
  D.addDistanceDimension(a.startSketchPoint, pin.centerSketchPoint, O.HorizontalDimensionOrientation, at(0.5, 2))
  by(D.addDistanceDimension(a.startSketchPoint, a.endSketchPoint, O.HorizontalDimensionOrientation, at(1, -1)))
  extrude(prof(s), "10 mm")
}
{ // round where two sides meet
  const k = begin(80), { s, G, D, L, at } = k, a = L.addByTwoPoints(at(0, 0), at(3, 0)), b = L.addByTwoPoints(a.endSketchPoint, at(3, 1.5)), c = L.addByTwoPoints(at(2.5, 2), at(0, 2))
  const d = L.addByTwoPoints(c.endSketchPoint, a.startSketchPoint), r = s.sketchCurves.sketchArcs.addByCenterStartEnd(at(2.5, 1.5), b.endSketchPoint, c.startSketchPoint)
  a.startSketchPoint.isFixed = true; G.addHorizontal(a); G.addHorizontal(c); G.addVertical(b); G.addVertical(d); G.addTangent(b, r); G.addTangent(r, c)
  D.addRadialDimension(r, at(3, 3)); D.addDistanceDimension(d.startSketchPoint, d.endSketchPoint, O.VerticalDimensionOrientation, at(-1, 1))
  by(D.addDistanceDimension(a.startSketchPoint, a.endSketchPoint, O.HorizontalDimensionOrientation, at(1, -1)))
  extrude(prof(s), "10 mm")
}
const seen = []
for (const now of ["-40 mm", "25 mm", "-20 mm"]) { w.expression = now; seen.push(...measure().map(({ turns, ...rest }) => rest)) }
return seen // (which way arcs run is left out: Fusion has that from before the change)
