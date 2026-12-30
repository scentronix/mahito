// A feature follows each of its profiles for itself, by the curves round it: three of four cells, eight
// of nine, and a plate without the lens of two circles. Lines go past others and off the square, and
// the circles over each other, apart and over the edge.
const O = F.DimensionOrientations, seen = []
const from = (s, p, how) => s.sketchDimensions.addDistanceDimension(s.originPoint, p, how, point(-1, -1, 0)).parameter
const upright = (s, x, y, h) => { const l = line(s, point(x, y, 0), point(x, y + h, 0)); s.geometricConstraints.addVertical(l); return from(s, l.startSketchPoint, O.HorizontalDimensionOrientation) }
const level = (s, y, w) => { const l = line(s, point(0, y, 0), point(w, y, 0)); s.geometricConstraints.addHorizontal(l); return from(s, l.startSketchPoint, O.VerticalDimensionOrientation) }
const without = (s, x, y) => {
  const far = (p) => { const c = p.areaProperties().centroid; return Math.hypot(c.x - x, c.y - y) }
  extrude(collection(s.profiles.toArray().sort((p, q) => far(p) - far(q)).slice(1)), "10 mm")
}
const ell = sketch(); rect(ell, 0, 0, 4, 4)
const v = upright(ell, 2, 0, 4), h = level(ell, 2, 4)
without(ell, 1, 1)
const ring = sketch(); rect(ring, 0, 10, 3, 13); line(ring, point(2, 10, 0), point(2, 13, 0)); line(ring, point(0, 12, 0), point(3, 12, 0))
const a = upright(ring, 1, 10, 3), b = level(ring, 11, 3)
without(ring, 1.5, 11.5)
const lens = sketch(); rect(lens, 0, 20, 6, 24); circle(lens, 3.5, 22, 1)
const c = from(lens, circle(lens, 2.5, 22, 1).centerSketchPoint, O.HorizontalDimensionOrientation)
extrude(collection(lens.profiles.toArray().filter((p) => Math.abs(p.areaProperties().centroid.x - 3) > 0.05 || area(p) > 2)), "10 mm")
const moves = [[16, 20, 5, 110, 31], [30, 20, 22, 110, 12], [16, 30, 5, 122, 5], [45, 20, 35, 110, 35], [20, 20, 10, 110, 25]]
for (const to of moves) { [v, h, a, b, c].forEach((p, i) => { p.expression = `${to[i]} mm` }); seen.push(...measure()) }
return seen
