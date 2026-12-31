// What hangs on the lines of an outline that is projected above its face, or of a sketch on it, when that turns over.
const r = (v) => Math.round(v * 1e4) / 1e4 + 0, at = (p) => [p.worldGeometry.x, p.worldGeometry.y, p.worldGeometry.z].map(r), mass = (b) => { const { x, y, z } = b.physicalProperties.centerOfMass; return [x, y, z].map(r) }
const blocks = [], told = {}, above = root.constructionPlanes.createInput(); above.setByOffset(XY, value("30 mm")); const high = root.constructionPlanes.add(above)
const outline = (on) => { const f = box(0, 0, 4, 3, "5 mm"); blocks.push(f); const top = flat(f.bodies.item(0), "z", true), s = sketch(on ? top : high); if (!on) s.project(top); return s }
const spot = (s, x, y) => { const p = s.modelToSketchSpace(point(x, y, 0)); return point(p.x, p.y, 0) }
// The line of the outline that lies at x = 0, and that at y = 0.
const side = (s, axis) => s.sketchCurves.sketchLines.toArray().find((l) => [l.startSketchPoint, l.endSketchPoint].every((p) => Math.abs(p.worldGeometry[axis]) < 1e-6))
const bodies = (f) => f.bodies.toArray().map((b) => [r(b.volume), mass(b)])
const scenes = {
  offset: (s) => { const c = s.sketchCurves.sketchCircles.addByCenterRadius(spot(s, 1, 1), 0.2); s.sketchDimensions.addOffsetDimension(side(s, "x"), c.centerSketchPoint, spot(s, 0.5, 2)); return () => at(c.centerSketchPoint) },
  parallel: (s) => { const l = line(s, spot(s, 1, 0.5), spot(s, 1, 2)); s.geometricConstraints.addParallel(l, side(s, "x")); s.sketchDimensions.addOffsetDimension(side(s, "x"), l, spot(s, 0.5, 2)); return () => [at(l.startSketchPoint), at(l.endSketchPoint)] },
  angle: (s) => { const l = line(s, spot(s, 1, 1), spot(s, 2, 1.5)); l.startSketchPoint.isFixed = true; s.sketchDimensions.addAngularDimension(side(s, "y"), l, spot(s, 2, 1.2)); return () => [at(l.startSketchPoint), at(l.endSketchPoint)] },
  ring: (s) => { s.sketchCurves.sketchCircles.addByCenterRadius(spot(s, 2, 1.5), 5); const f = extrude(s.profiles.toArray().sort((a, b) => area(b) - area(a))[0], "2 mm"); return () => f.bodies.toArray().map((b) => r(b.volume)) },
  half: (s) => {
    s.sketchCurves.sketchCircles.addByCenterRadius(spot(s, 4, 1.5), 1); const x = (p) => s.sketchToModelSpace(p.areaProperties().centroid).x
    const f = extrude(s.profiles.toArray().filter((p) => area(p) < 1.7).sort((a, b) => x(a) - x(b))[0], "2 mm"); return () => f.bodies.toArray().map((b) => [r(b.volume), mass(b)[0]])
  },
  triangle: (s) => { const to = s.sketchPoints.add(spot(s, 1, 1.2)), all = s.sketchCurves.sketchLines.toArray(); to.isFixed = true; for (const l of all) line(s, l.startSketchPoint, to); const f = extrude(smallest(s), "2 mm"); return () => bodies(f) },
}
for (const [name, make] of Object.entries(scenes)) for (const on of [false, true]) told[name + (on ? " on it" : "")] = make(outline(on))
const seen = [], look = () => seen.push(Object.fromEntries(Object.entries(told).map(([name, tell]) => [name, tell()])))
look(); for (const h of ["-5 mm", "5 mm"]) { for (const f of blocks) f.extentOne.distance.expression = h; look() }
return [seen[1], JSON.stringify(seen[2]) === JSON.stringify(seen[0]), ma.issues()]
