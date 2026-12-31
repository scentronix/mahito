// A sketch on a face has its ellipses. When the cut that slants it is made level, they are circles.
const s = sketch(XZ), P = (x, z) => { const p = s.modelToSketchSpace(point(x, 0, z)); return point(p.x, p.y, 0) }
const see = (k) => k.sketchCurves.toArray().map((c) => [c.objectType, c.isReference, c.length]).sort((a, b) => a[2] - b[2])
const slant = (x) => {
  rod(x, 0, 1, "40 mm"); rod(x, 0, 0.4, "40 mm", CUT); box(x + 0.6, -2, x + 2, 2, "40 mm", CUT)
  const a = line(s, P(x - 2, 2), P(x + 2, 3.5)), b = line(s, a.endSketchPoint, P(x + 2, 6)), c = line(s, b.endSketchPoint, P(x - 2, 6))
  line(s, c.endSketchPoint, a.startSketchPoint); s.geometricConstraints.addVertical(b)
  for (const p of [a.startSketchPoint, c.startSketchPoint, c.endSketchPoint]) p.isFixed = true
  return s.sketchDimensions.addDistanceDimension(a.startSketchPoint, a.endSketchPoint, F.DimensionOrientations.VerticalDimensionOrientation, P(x, 1)).parameter
}
const rise = [slant(0), slant(10)][0], input = root.features.extrudeFeatures.createInput(collection([prof(s), prof(s, 1)]), CUT)
input.setSymmetricExtent(value("60 mm"), true); root.features.extrudeFeatures.add(input)
const on = root.bRepBodies.toArray().map((b) => sketch(flat(b, "z", true))), slanted = on.map(see)
rise.value = 0
extrude(smallest(on[0]), "5 mm"); extrude(prof(on[0], on[0].profiles.toArray().findIndex((p) => area(p) > 1)), "3 mm")
return [slanted, on.map(see), measure()]
