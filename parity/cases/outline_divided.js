// A groove divides a face whose outline is extruded, whole and in four parts that hang on its corners, goes and comes again.
const bodies = (f) => f.bodies.toArray().map((b) => { const c = b.physicalProperties.centerOfMass; return [b.volume, c.x, c.y, c.z] })
const groove = (x) => {
  const s = sketch(); rect(s, x + 1.5, -1, x + 2, 5)
  const list = root.features.extrudeFeatures, i = list.createInput(prof(s), CUT); i.setSymmetricExtent(value("40 mm"), true)
  const cut = list.add(i).timelineObject; cut.isSuppressed = true; return cut
}
const steps = (cut, made) => [true, false, true, false].map((gone) => { if (cut.isSuppressed !== gone) cut.isSuppressed = gone; return made.map(bodies) })
const top = (x) => flat(box(x, 0, x + 4, 3, "5 mm").bodies.item(0), "z", true)
const whole = top(0), first = groove(0), outline = sketch(whole)
const one = steps(first, [extrude(prof(outline), "2 mm")])
const other = top(20), second = groove(20), s = sketch(other), sides = s.sketchCurves.sketchLines.toArray()
const at = s.modelToSketchSpace(point(21, 1.2, 0.5)), to = s.sketchPoints.add(point(at.x, at.y, 0)); to.isFixed = true
sides.forEach((l) => line(s, l.startSketchPoint, to))
return [one, steps(second, s.profiles.toArray().sort((p, q) => area(p) - area(q)).map((p) => extrude(p, "2 mm"))), measure()]
