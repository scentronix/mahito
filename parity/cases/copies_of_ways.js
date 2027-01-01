// Copies of thin, offset and two-sided extrusions: in a row to both sides with one left out, in a mirror that joins,
// with a rounded corner, and along a path that turns, which goes by the middle of what is repeated.
const fs = root.features, all = fs.extrudeFeatures, X = F.ExtentDirections, IN = F.ThinExtrudeWallLocation.Side1
const dist = (x) => F.DistanceExtentDefinition.create(value(x))
const high = (z, on = XY) => { const i = root.constructionPlanes.createInput(); i.setByOffset(on, value(z)); return root.constructionPlanes.add(i) }
const square = (x, y, on = XY) => { const s = root.sketches.addWithoutEdges(on); rect(s, x, y, x + 1, y + 1); return prof(s) }
const make = (p, set, op = NEW) => { const i = all.createInput(p, op); set(i); return all.add(i) }
const row = (what, both) => { const r = fs.rectangularPatternFeatures, i = r.createInput(collection(what), root.xConstructionAxis, value("4"), value("50 mm"), F.PatternDistanceType.SpacingPatternDistanceType); if ("quantityTwo" in i) i.quantityTwo = value("1"); if (both) i.isSymmetricInDirectionOne = true; const f = r.add(i); f.timelineObject.rollTo(true); try { f.suppressedElementsIds = [2] } catch {} design.timeline.moveToEnd(); return f }
const kinds = {
  wall: (y, op, on) => make(square(1, y, on), (i) => { i.setOneSideExtent(dist("10 mm"), X.PositiveExtentDirection); i.setThinExtrude(IN, value("1 mm")) }, op),
  offset: (y, op, on) => make(square(1, y, on), (i) => { i.startExtent = F.OffsetStartDefinition.create(value("5 mm")); i.setDistanceExtent(false, value("10 mm")) }, op),
  leaning: (y, op, on) => make(square(1, y, on), (i) => i.setTwoSidesExtent(dist("10 mm"), dist("5 mm"), value("8 deg"), value("-5 deg")), op),
}
let y = 0
for (const kind of Object.values(kinds)) { row([kind(y)], true); y += 3 }
// On a plate, with a corner rounded.
const s = sketch(); rect(s, -10, 20, 20, 24); const plate = extrude(prof(s), "10 mm").bodies.item(0)
const boss = kinds.wall(21, JOIN, high("10 mm")), edge = plate.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(1, 21, 1.5)) < 1e-6)
row([boss, fillet([edge], "2 mm")], true)
// Each becomes one with its image.
for (const kind of Object.values(kinds)) { const f = kind((y += 30)), m = fs.mirrorFeatures, i = m.createInput(collection([f.bodies.item(0)]), high("20 mm", YZ)); i.isCombine = true; m.add(i) }
// An arc in the XZ plane, so that the start of what is repeated counts.
for (const kind of Object.values(kinds)) {
  const arc = sketch(high(`${(y += 30) * 10 + 5} mm`, XZ)), path = fs.createPath(arc.sketchCurves.sketchArcs.addByCenterStartEnd(arc.modelToSketchSpace(point(-5, y + 0.5, 0)), arc.modelToSketchSpace(point(3, y + 0.5, 0)), arc.modelToSketchSpace(point(-5, y + 0.5, 8))), false)
  const all = fs.pathPatternFeatures, i = all.createInput(collection([kind(y)]), path, value("3"), value("30 mm"), F.PatternDistanceType.SpacingPatternDistanceType); i.isOrientationAlongPath = true; all.add(i)
}
return measure()
