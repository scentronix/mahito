// Arcs about the path: the tips and roots of teeth, the hole of a profile, and a whole round bar.
const sector = (x, r, big, from, to) => {
  const s = sketch(), at = (q, a) => point(x + q * Math.cos(a), q * Math.sin(a), 0), a = turning(s, point(x, 0, 0), at(r, from), to - from), b = turning(s, point(x, 0, 0), at(big, from), to - from)
  line(s, a.startSketchPoint, b.startSketchPoint); line(s, a.endSketchPoint, b.endSketchPoint)
  return prof(s)
}
const holed = (x, draw) => { const s = sketch(); draw(s); circle(s, x, 0, 0.5); return s.profiles.toArray().find((p) => p.profileLoops.count === 2) }
twist(sector(0, 1, 1.5, 0.2, 1.3), upright(0, 0, 2), 50)
twist(holed(10, (s) => rect(s, 9, -1, 11, 1)), upright(10, 0, 3), 60)
twist(holed(20, (s) => circle(s, 20, 0, 0.8)), upright(20, 0, 3), 30)
twist(circleAt(0, 0.7, 30), upright(30, 0, 2), 35)
return measure()
