// Arcs about the path that lie on a round face about it: a tooth on the rim of a wheel, one with its tip on that of a
// larger one, and a pin that fills the hole of a twisted bar.
const tooth = (x, low, high, a) => {
  const s = sketch(), o = point(x, 0, 0), at = (r, b) => point(x + r * Math.cos(b), r * Math.sin(b), 0)
  const tip = turning(s, o, at(high, -a), 2 * a), foot = turning(s, o, at(low, -1.5 * a), 3 * a)
  line(s, tip.startSketchPoint, foot.startSketchPoint); line(s, tip.endSketchPoint, foot.endSketchPoint)
  return prof(s)
}
rod(0, 0, 1, "20 mm"); twist(tooth(0, 1, 1.4, 0.15), spindle(0, 0, 2), 30, JOIN)
twist(tooth(10, 0.8, 1.4, 0.2), spindle(10, 0, 2), 30); rod(10, 0, 1.4, "20 mm", INTERSECT)
const s = sketch(); rect(s, 19, -1, 21, 1); circle(s, 20, 0, 0.5)
twist(s.profiles.toArray().find((p) => p.profileLoops.count === 2), spindle(20, 0, 2), 40); rod(20, 0, 0.5, "20 mm", JOIN)
return measure()
