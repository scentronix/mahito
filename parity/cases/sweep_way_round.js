// A part of a closed path goes the way the path itself does, and not the way the profile looks: of a circle to the
// left round, with the profile at its bottom and at its top, and the same of two arcs that end in each other.
const disc = (x, y, r = 0.3) => { const i = root.constructionPlanes.createInput(); i.setByOffset(YZ, value(x)); const s = root.sketches.add(root.constructionPlanes.add(i)), m = s.modelToSketchSpace(point(x, y, 0)); circle(s, m.x, m.y, r); return prof(s) }
const go = (x, y, curve, one, two) => sweep(disc(x, y), curve, NEW, (input) => { input.distanceOne = value(one); if (two) input.distanceTwo = value(two) })
go(0, -3, circle(sketch(), 0, 0, 3), "0.2"); go(0, 13, circle(sketch(), 0, 10, 3), "0.2"); go(0, 17, circle(sketch(), 0, 20, 3), "0.3", "0.1")
const arcs = (y) => {
  const A = sketch().sketchCurves.sketchArcs, c = point(0, y, 0), one = A.addByCenterStartSweep(c, point(3, y, 0), Math.PI)
  return [one, A.addByCenterStartEnd(c, one.endSketchPoint, one.startSketchPoint)]
}
go(0, 27, arcs(30)[0], "0.2"); go(0, 43, arcs(40)[1], "0.2")
return measure()
