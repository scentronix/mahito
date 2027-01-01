// A profile with a side on the axis that its surfaces go round, all the way and a part of it.
const Z = root.zConstructionAxis
for (const [z, angle] of [[0, "360 deg"], [5, "90 deg"], [10, "-90 deg"]]) {
  const s = sketch(XZ), m = (x, h) => { const p = s.modelToSketchSpace(point(x, 0, z + h)); return [p.x, p.y] }
  SF.lines(s, [m(0, 0), m(2, 0), m(2, 3), m(0, 3)], true)
  SF.revolve(prof(s), Z, angle)
}
return SF.all()
