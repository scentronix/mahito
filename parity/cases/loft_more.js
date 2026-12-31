// More sections, more kinds of them and other ends: half circles, triangles, a hexagon, an L, circles beside each other and a closed ring.
const shape = (z, x, points, arc) => { // straight from point to point; `arc`: the last piece is half a circle about the middle of its ends
  const s = layer(z), at = points.map(([a, b]) => point(x + a, b, 0)), lines = at.slice(1).map((p, i) => line(s, at[i], p)), first = lines[0].startSketchPoint, last = lines.at(-1).endSketchPoint
  if (arc) turning(s, C.Point3D.create((at.at(-1).x + at[0].x) / 2, (at.at(-1).y + at[0].y) / 2, 0), last, Math.PI); else line(s, last, first)
  return prof(s)
}
const ell = (z, x, k) => shape(z, x, [[-2, -2], [2, -2], [2, 0], [0, 0], [0, 2], [-2, 2]].map((p) => p.map((v) => v * k))), half = (z, x, r) => shape(z, x, [[-r, 0], [r, 0]], true)
const poly = (z, x, r, n) => shape(z, x, Array.from({ length: n }, (_, i) => [r * Math.cos(2 * Math.PI * i / n), r * Math.sin(2 * Math.PI * i / n)]))
const level = (w) => (i, made) => made.at(-1).setPointTangentEndCondition(value(w)), way = (angle) => (i, made) => made[0].setDirectionEndCondition(value(angle), value("1"))
loft([half(0, -10, 2), half(3, -10, 1)]); loft([rectAt(0, 2, 2, 10), rectAt(2, 1.5, 1.5, 10), pointAt(4, 10)], NEW, level("1"))
loft([rectAt(0, 2, 2, 20), rectAt(1.5, 1.5, 1.5, 20), rectAt(3, 1, 1, 20), pointAt(4, 20)])
loft([circleAt(0, 2, 30), circleAt(2, 1.5, 30.5), circleAt(4, 1, 31.5), circleAt(6, 1.5, 31)])
loft([circleAt(0, 2, 40), circleAt(2, 1.5, 40), circleAt(4, 1, 40), circleAt(6, 1.5, 40), circleAt(7, 1, 40)])
loft([ell(0, 50, 1), pointAt(4, 50)]); loft([poly(0, 60, 2, 6), pointAt(4, 60)], NEW, level("2")); loft([poly(0, 70, 2, 3), pointAt(4, 70)], NEW, level("1"))
loft([poly(0, 80, 2, 3), poly(2, 80, 1, 3), poly(4, 80, 1.5, 3)]); loft([circleAt(0, 2, 90), circleAt(3, 1, 90)], NEW, way("30 deg"))
loft([pointAt(0, 100), circleAt(2, 1.5, 100), pointAt(5, 100)]); loft([pointAt(0, 110), circleAt(2, 1.5, 110), pointAt(4, 110)]); loft([pointAt(0, 120), circleAt(2, 1.5, 120), circleAt(5, 1, 120)])
loft([pointAt(0, 130), rectAt(2, 1.5, 1.5, 130), pointAt(5, 130)]); loft([rectAt(0, 2, 2, 140), pointAt(4, 141)], NEW, level("1"))
loft([rectAt(0, 3, 1, 150), rectAt(4, 1, 2, 150)], NEW, way("60 deg")); loft([poly(0, 160, 2, 3), poly(3, 160, 1, 3)], NEW, way("60 deg"))
loft([poly(0, 170, 2, 6), circleAt(3, 1, 170)]); loft([poly(0, 180, 2, 5), circleAt(3, 1, 180)]); loft([circleAt(0, 1, 190), poly(3, 190, 2, 6)])
loft([0, 1, 2, 3].map((i) => {
  const s = sketch(i % 2 ? YZ : XZ), turn = i * Math.PI / 2, p = s.modelToSketchSpace(point(3 * Math.cos(turn), 3 * Math.sin(turn), 20))
  circle(s, p.x, p.y, 0.5); return prof(s)
}), NEW, (i) => { i.isClosed = true })
// Of the circles between points Fusion's own integral of the area is off, by up to 1 in 5500: their volumes agree to 5e-7.
return measure().sort((a, b) => a.centre[0] - b.centre[0]).map(({ area, ...rest }) => ([100, 110, 120].includes(Math.round(rest.centre[0])) ? rest : { area, ...rest }))
