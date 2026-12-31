// Thin walls of lines that lean, and leave more or less open inside on the way up: an arm of the room that opens, the
// same downwards, two that open one after the other, two rooms that become one, and one in a wall that is joined.
const list = root.features.extrudeFeatures, X = F.ExtentDirections, W = F.ThinExtrudeWallLocation, dist = (d) => F.DistanceExtentDefinition.create(value(d))
const outline = (x, points) => { const s = sketch(), at = points.map(([a, b]) => point(x + a, b, 0)), first = line(s, at[0], at[1]); let last = first; for (const p of at.slice(2)) last = line(s, last.endSketchPoint, p); line(s, last.endSketchPoint, first.startSketchPoint); return prof(s) }
const walls = (profile, far, angle, thickness, place = W.Side1, op = NEW, way = X.PositiveExtentDirection) => { const i = list.createInput(profile, op); i.setOneSideExtent(dist(far), way, value(angle)); i.setThinExtrude(place, value(thickness)); return list.add(i) }
const arm = [[0, 0], [6, 0], [6, 1], [3, 1], [3, 3], [0, 3]]
walls(outline(0, arm), "20 mm", "20 deg", "6 mm")
walls(outline(10, arm), "15 mm", "20 deg", "6 mm", W.Side1, NEW, X.NegativeExtentDirection)
walls(outline(20, [[0, 0], [9, 0], [9, 1], [6, 1], [6, 1.4], [3, 1.4], [3, 4], [0, 4]]), "20 mm", "25 deg", "8 mm")
walls(outline(32, [[0, 0], [3, 0], [3, 1.2], [5, 1.2], [5, 0], [8, 0], [8, 3], [5, 3], [5, 2], [3, 2], [3, 3], [0, 3]]), "20 mm", "15 deg", "5 mm")
const base = sketch(); rect(base, 43, -2, 52, 5); const plate = list.createInput(prof(base), NEW); plate.setOneSideExtent(dist("10 mm"), X.NegativeExtentDirection); list.add(plate)
walls(outline(44, arm), "20 mm", "20 deg", "6 mm", W.Side1, JOIN)
return measure()
