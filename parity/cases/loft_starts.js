// Circles that begin on different sides, as their sketches lie: rings by which sketch comes last, closed and open, and circles beside each other of which one is drawn from below.
const ring = (z, sizes, first) => [0, 1, 2, 3].map((k) => {
  const i = (k + first) % 4, s = sketch(i % 2 ? YZ : XZ), angle = i * Math.PI / 2, p = s.modelToSketchSpace(point(3 * Math.cos(angle), 3 * Math.sin(angle), z))
  circle(s, p.x, p.y, sizes[i]); return prof(s)
})
for (const first of [0, 1, 2, 3]) for (const closed of [true, false]) loft(ring(5 * first + (closed ? 20 : 40), [0.5, 0.7, 0.5, 0.4], first), NEW, (i) => { i.isClosed = closed })
const below = (z, r, x, y, n) => { // on the lower side of a slab, where a sketch has its x axis the other way
  const s = layer(z); rect(s, 100 + 2 * n, 0, 101 + 2 * n, 1)
  const on = sketch(flat(extrude(prof(s), "5 mm").bodies.item(0), "z")), p = on.modelToSketchSpace(point(x, y, z)); circle(on, p.x, p.y, r)
  return on.profiles.toArray().sort((a, b) => area(b) - area(a))[0]
}
loft([circleAt(0, 2, 10), circleAt(3, 1, 11, 1), below(6, 1.5, 10, 0, 0)]); loft([circleAt(0, 2, 20), below(3, 1, 21, 1, 1), circleAt(6, 1.5, 20)])
loft([below(0, 2, 30, 0, 2), circleAt(2, 1, 31, 1), circleAt(4, 1.2, 30, 0.5), circleAt(6, 1.5, 30)]); loft([circleAt(0, 2, 40), circleAt(2, 1, 41, 1), circleAt(4, 1.2, 40, 0.5), below(6, 1.5, 40, 0, 3)])
loft([circleAt(0, 2, 50), below(4, 1, 50, 0, 4)], NEW, (i, made) => made.at(-1).setDirectionEndCondition(value("60 deg"), value("1")))
return measure().filter((b) => b.faces.Nurbs).sort((a, b) => a.centre[2] - b.centre[2] || a.centre[0] - b.centre[0])
