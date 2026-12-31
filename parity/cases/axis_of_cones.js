// Which way a quarter turn goes about cones: extruded up and down, narrower and wider, as walls and as holes, and from a sketch that lies on its side. Two go back, one of them all the way round.
const taper = (s, x, profile, h, angle, op = NEW) => { const l = root.features.extrudeFeatures, i = l.createInput(profile, op); i.setOneSideExtent(F.DistanceExtentDefinition.create(value(h)), F.ExtentDirections.PositiveExtentDirection, value(angle)); return l.add(i) }
const wall = (feature) => feature.sideFaces.toArray().find((f) => f.geometry.surfaceType === C.SurfaceTypes.ConeSurfaceType)
const turn = (what, axis, angle = "90 deg", count = "2") => { const l = root.features.circularPatternFeatures, i = l.createInput(collection([what]), axis); i.quantity = value(count); i.totalAngle = value(angle); return l.add(i) }
const cone = (x, h, angle) => { const s = sketch(); circle(s, x, 0, 1); return wall(taper(s, x, prof(s), h, angle)) }
const small = (x) => box(x + 4, 0, x + 5, 1, "3 mm").bodies.item(0), ways = []
;[["20 mm", "-10 deg"], ["20 mm", "10 deg"], ["-20 mm", "-10 deg"], ["-20 mm", "10 deg"]].forEach(([h, angle], n) => { const face = cone(20 * n, h, angle); ways.push(face.geometry.axis.asArray()); turn(small(20 * n), face) })
const block = box(78, -2, 82, 2, "20 mm").bodies.item(0), on = sketch(flat(block, "z", true)), at = on.modelToSketchSpace(point(80, 0, 2)); circle(on, at.x, at.y, 1)
const bore = wall(taper(on, 80, smallest(on), "-10 mm", "-10 deg", CUT)); ways.push(bore.geometry.axis.asArray()); turn(small(80), bore)
const side = sketch(XZ), middle = side.modelToSketchSpace(point(100, 0, 0)); circle(side, middle.x, middle.y, 1)
const lying = wall(taper(side, 100, prof(side), "20 mm", "-10 deg")); ways.push(lying.geometry.axis.asArray()); turn(small(100), lying)
turn(small(120), cone(120, "20 mm", "-10 deg"), "-90 deg"); turn(small(140), cone(140, "20 mm", "-10 deg"), "-360 deg", "3")
// Many are of one size, and which of those has the most volume is but noise. How rims run is for `taper_down_rims`.
const key = (b) => [-b.volume, ...b.centre].map((v) => Math.round(v * 1e5)), order = (a, b) => { const p = key(a), q = key(b), i = p.findIndex((v, n) => v !== q[n]); return i < 0 ? 0 : p[i] - q[i] }
return [ways.map((way) => way.map((v) => Math.round(v * 1e6) / 1e6 + 0)), measure().sort(order).map(({ turns, ...rest }) => rest)]
