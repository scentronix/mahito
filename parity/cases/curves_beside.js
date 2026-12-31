// A sketch with ellipses and splines still gives bodies of its other profiles.
const s = sketch(), c = s.sketchCurves, lies = (p, x, y) => { const { minPoint: a, maxPoint: b } = p.boundingBox; return Math.abs(a.x - x) < 1e-3 && Math.abs(b.x - y) < 1e-3 }
circle(s, 0, 0, 1); circle(s, 0, 0, 2); rect(s, 5, 0, 8, 2)
c.sketchEllipses.add(point(0, 8, 0), point(3, 8, 0), point(0, 9, 0))
c.sketchFittedSplines.add(collection([point(10, 0, 0), point(12, 2, 0), point(14, 0, 0)]))
c.sketchControlPointSplines.add([point(10, 5, 0), point(11, 8, 0), point(13, 5, 0), point(14, 8, 0)], F.SplineDegrees.SplineDegreeThree)
for (const [x, y] of [[-2, 2], [5, 8]]) extrude(s.profiles.toArray().find((p) => lies(p, x, y)), "10 mm")
return [measure(), s.profiles.count]
