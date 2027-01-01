// Splines and ellipses, turned about the x axis: all the way round, partly, to both sides, on the axis, and out of
// a block.
const turn = (s, angle, op = NEW, both = false) => { const list = root.features.revolveFeatures, i = list.createInput(prof(s), root.xConstructionAxis, op); i.setAngleExtent(both, value(angle)); return list.add(i) }
const ellipse = (s, x, y, R, r) => s.sketchCurves.sketchEllipses.add(point(x, y, 0), point(x + R, y, 0), point(x, y + r, 0))
const spline = (s, list) => s.sketchCurves.sketchFittedSplines.add(collection(list.map(([x, y]) => point(x, y, 0))))
const under = (s, x, low) => { const c = spline(s, [[x, 2], [x + 1, 3], [x + 4, 2], [x + 6, 3.5]]), a = line(s, c.startSketchPoint, point(x, low, 0)), b = line(s, a.endSketchPoint, point(x + 6, low, 0)); line(s, b.endSketchPoint, c.endSketchPoint) }
const wave = sketch(); under(wave, 0, 0); turn(wave, "360 deg")
const part = sketch(); under(part, 10, 1); turn(part, "90 deg")
const ring = sketch(); ellipse(ring, 25, 4, 3, 1.5); turn(ring, "360 deg")
const half = (s, x, y) => { const arc = s.sketchCurves.sketchEllipticalArcs.addByAngle(point(x, y, 0), vector(3, 0, 0), vector(0, 1.5, 0), 0, Math.PI); line(s, arc.startSketchPoint, arc.endSketchPoint) }
const bend = sketch(); half(bend, 35, 4); turn(bend, "75 deg", NEW, true)
const blob = sketch(); spline(blob, [[45, 2], [48, 3], [49, 6], [46, 5]]).isClosed = true; turn(blob, "200 deg")
const loop = sketch(); spline(loop, [[55, 2], [58, 3], [59, 5], [56, 4]]).isClosed = true; turn(loop, "360 deg")
const egg = sketch(); half(egg, 70, 0); turn(egg, "360 deg")
const up = root.constructionPlanes.createInput(); up.setByOffset(XY, value("5 mm")); const block = root.sketches.add(root.constructionPlanes.add(up)); rect(block, 80, 1, 88, 6); extrude(prof(block), "20 mm")
const groove = sketch(); ellipse(groove, 84, 4, 3, 1.5); turn(groove, "360 deg", CUT)
return measure()
