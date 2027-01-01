// Faces cut in two on a body that stays one: by a plane that moves, a line, a circle, all of them at once, and
// round ones across and along. The parts stay apart under what comes later.
const splits = root.features.splitFaceFeatures, at = design.userParameters.add("at", value("30 mm"), "mm", "")
const split = (faces, tool) => splits.add(splits.createInput(collection([faces].flat()), tool, true))
const plane = (base, x) => { const i = root.constructionPlanes.createInput(); i.setByOffset(base, value(x)); return root.constructionPlanes.add(i) }
const slab = (y) => box(0, y, 5, y + 2, "10 mm").bodies.item(0), top = (b) => flat(b, "z", true), cut = plane(YZ, "at")
const a = slab(0), b = slab(3), c = slab(6), d = slab(9), e = slab(12)
split(top(a), cut); split(top(b), line(sketch(), point(1, 3, 0), point(4, 5, 0))); split(top(c), circle(sketch(), 2, 7, 0.5)); split(d.faces.toArray(), cut)
split([top(e), flat(e, "y", false)], cut)
const f = rod(10, 0, 1, "30 mm").bodies.item(0), g = rod(10, 4, 1, "30 mm").bodies.item(0), wall = (b) => barrel(b, 1)
split(wall(f), plane(XY, "10 mm")); split(wall(g), plane(XZ, "35 mm")); const h = rod(10, 8, 1, "10 mm").bodies.item(0); split(top(h), plane(YZ, "95 mm"))
const areas = () => root.bRepBodies.toArray().map((x) => [x.name, measureBody(x), x.faces.toArray().map((w) => w.area).sort((p, q) => p - q)]), seen = [areas()]
const through = (x, y, r) => { const s = sketch(); circle(s, x, y, r); const i = root.features.extrudeFeatures.createInput(prof(s), CUT); i.setAllExtent(F.ExtentDirections.PositiveExtentDirection); return root.features.extrudeFeatures.add(i) }
through(3, 1, 0.2); through(2.5, 7, 0.3); box(2, 9.5, 4, 10.5, "-10 mm", JOIN)
seen.push(areas())
for (const now of ["22 mm", "30 mm"]) { at.expression = now; seen.push(areas()) }
return seen
