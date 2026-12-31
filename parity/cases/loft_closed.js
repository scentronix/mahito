// Round and back to its first section: as smooth there as anywhere, and a flat side stays flat.
const ring = (z, sizes) => loft(sizes.map((a, i) => {
  const s = sketch(i % 2 ? YZ : XZ), angle = i * Math.PI / 2
  const at = (r, h) => s.modelToSketchSpace(point(r * Math.cos(angle), r * Math.sin(angle), z + h)), p = at(3 - a, -a), q = at(3 + a, a)
  rect(s, p.x, p.y, q.x, q.y); return prof(s)
}), NEW, (i) => { i.isClosed = true })
ring(0, [0.5, 0.5, 0.5, 0.5]); ring(10, [0.5, 0.7, 0.5, 0.4])
return measure()
