// Through everything: along the sketch's normal, against it, and both ways.
const D = adsk.fusion.ExtentDirections, all = () => adsk.fusion.ThroughAllExtentDefinition.create()
const round = (x) => { const s = sketch(); circle(s, x, 0, 1); return prof(s) }
const cut = (x, extent) => {
  const rod = root.features.extrudeFeatures.addSimple(round(x), value(`${60 + x / 10} mm`), NEW).bodies.item(0)
  const s = sketch(XZ); s.sketchCurves.sketchCircles.addByCenterRadius(s.modelToSketchSpace(point(x, 0, 2)), 0.3)
  const input = root.features.extrudeFeatures.createInput(prof(s), CUT)
  extent(input); input.participantBodies = [rod]
  root.features.extrudeFeatures.add(input)
}
cut(0, (i) => i.setAllExtent(D.PositiveExtentDirection))
cut(10, (i) => i.setAllExtent(D.NegativeExtentDirection))
cut(30, (i) => i.setTwoSidesExtent(all(), all()))
cut(40, (i) => i.setOneSideExtent(all(), D.PositiveExtentDirection))
return measure()
