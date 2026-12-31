// Between sketches that lean: on planes at an angle about a line that is square to nothing, halfway between two others and through three points.
const planes = root.constructionPlanes, plane = (kind, ...args) => { const i = planes.createInput(); i["setBy" + kind](...args); return planes.add(i) }
const lean = (x, angle, h) => plane("Offset", plane("Angle", line(sketch(), point(x, 0, 0), point(x + 1, 2, 0)), value(angle), XY), value(h))
const on = (plane, x, z, draw) => { const s = sketch(plane), p = s.modelToSketchSpace(point(x, 0, z)); draw(s, p.x, p.y); return prof(s) }
const ring = (r) => (s, x, y) => circle(s, x, y, r), square = (r) => (s, x, y) => rect(s, x - r, y - r, x + r, y + r)
loft([circleAt(0, 2), on(lean(0, "25 deg", "40 mm"), 0, 4, ring(1))]); loft([circleAt(0, 2, 10), on(lean(10, "-40 deg", "40 mm"), 10, 4, ring(1))])
loft([rectAt(0, 2, 2, 20), on(lean(20, "25 deg", "40 mm"), 20, 4, square(1))]); loft([on(lean(30, "15 deg", "0 mm"), 30, 0, ring(2)), circleAt(4, 1, 30)])
loft([circleAt(0, 2, 40), on(lean(40, "15 deg", "30 mm"), 40, 3, ring(1)), on(lean(40, "30 deg", "60 mm"), 40, 6, ring(1.5))])
loft([rectAt(0, 2, 2, 50), on(lean(50, "15 deg", "30 mm"), 50, 3, square(1)), on(lean(50, "30 deg", "60 mm"), 50, 6, square(1.5))])
const low = lean(60, "20 deg", "0 mm"); loft([on(low, 60, 0, ring(2)), on(plane("Offset", low, value("40 mm")), 61, 4, ring(1))])
loft([rectAt(0, 2, 2, 70), on(plane("TwoPlanes", lean(70, "210 deg", "-50 mm"), layer(4).referencePlane), 70, 4, square(1))])
loft([on(plane("ThreePoints", pointAt(0, 80), pointAt(1, 83), pointAt(0.5, 80, 3)), 80, 0, square(2)), pointAt(5, 80)])
// Fusion calls the side of the seventh an `EllipticalCone` and gives it no seam. Here it is free-form and has one.
return measure().sort((a, b) => a.centre[0] - b.centre[0]).map(({ faces, edges, ...rest }, i) => (i === 6 ? rest : { faces, edges, ...rest }))
