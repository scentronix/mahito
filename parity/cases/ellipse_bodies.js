// Ellipses and arcs of them, extruded: one by itself, one that is longer across, a circle by another name, what a
// chord cuts off, a ring, two halves as one, and one that is joined, cut and intersected.
const ellipse = (s, x, y, R, r) => s.sketchCurves.sketchEllipses.add(point(x, y, 0), point(x + R, y, 0), point(x, y + r, 0))
const all = (s) => collection(s.profiles.toArray())
const plain = sketch(); ellipse(plain, 0, 0, 3, 1.5); extrude(prof(plain), "20 mm")
const across = sketch(); ellipse(across, 10, 0, 1, 2); extrude(prof(across), "-10 mm")
const round = sketch(); ellipse(round, 20, 0, 1, 1); extrude(prof(round), "10 mm")
const cut = sketch(), arc = cut.sketchCurves.sketchEllipticalArcs.addByAngle(point(30, 0, 0), vector(3, 0, 0), vector(0, 1.5, 0), 0.4, 1.8)
line(cut, arc.startSketchPoint, arc.endSketchPoint); extrude(prof(cut), "15 mm")
const ring = sketch(); ellipse(ring, 40, 0, 3, 2); ellipse(ring, 40, 0, 2, 1); extrude(ring.profiles.toArray().sort((a, b) => area(b) - area(a))[0], "6 mm")
const halves = sketch(); ellipse(halves, 50, 0, 3, 2); line(halves, point(46, -0.4, 0), point(54, 0.8, 0)); extrude(all(halves), "8 mm")
const plate = box(60, 0, 68, 5, "10 mm").bodies.item(0)
for (const [x, y, R, r, h, op] of [[60, 2, 1.5, 1, "20 mm", JOIN], [64, 2.5, 1, 0.6, "20 mm", CUT], [64, 2.5, 4.4, 2.8, "7 mm", INTERSECT]]) {
  const s = sketch(); ellipse(s, x, y, R, r); const input = root.features.extrudeFeatures.createInput(prof(s), op)
  input.setDistanceExtent(false, value(h)); input.participantBodies = [plate]; root.features.extrudeFeatures.add(input)
}
return measure()
