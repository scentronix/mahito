// Tapers whose walls meet before the end: of a square and of a circle in a point, of an oblong and of a trapezium in a
// ridge, of an uneven triangle, on one side of two, and as a cut.
const list = root.features.extrudeFeatures, X = F.ExtentDirections, dist = (d) => F.DistanceExtentDefinition.create(value(d))
const outline = (points) => { const s = sketch(), first = line(s, point(...points[0], 0), point(...points[1], 0)); let last = first; for (const p of points.slice(2)) last = line(s, last.endSketchPoint, point(...p, 0)); line(s, last.endSketchPoint, first.startSketchPoint); return prof(s) }
const oblong = (x, w, y = 0) => outline([[x, y], [x + w, y], [x + w, y + 1], [x, y + 1]])
const make = (profile, set, op = NEW) => { const input = list.createInput(profile, op); set(input); return list.add(input) }
const inwards = (angle, far = "30 mm", way = X.PositiveExtentDirection) => (i) => i.setOneSideExtent(dist(far), way, value(angle))
make(oblong(0, 1), inwards("-20 deg"))
const round = sketch(); circle(round, 4, 0.5, 1); make(prof(round), inwards("-30 deg"))
make(oblong(6, 2), inwards("-45 deg"))
make(outline([[10, 0], [14, 0], [13, 1], [11, 1]]), inwards("-40 deg"))
make(outline([[16, 0], [19, 0], [17, 2]]), inwards("-35 deg", "30 mm", X.NegativeExtentDirection))
make(oblong(21, 1), (i) => i.setTwoSidesExtent(dist("5 mm"), dist("30 mm"), value("4 deg"), value("-25 deg")))
make(oblong(24, 3, -1), (i) => i.setOneSideExtent(dist("20 mm"), X.NegativeExtentDirection))
make(oblong(25, 1, -0.6), inwards("-20 deg", "30 mm", X.NegativeExtentDirection), CUT)
return measure()
