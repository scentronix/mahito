// Round surfaces made larger along their edges, or with another beside them.
const tube = (x) => SF.extrude(SF.open(circle(sketch(), x, 0, 2)), "30 mm").bodies.item(0), rim = (b, x, z) => SF.near(b, [x + 2, 0, z])
for (const [x, z, type, d] of [[0, 3, 0, "10 mm"], [10, 0, 0, "10 mm"], [20, 3, 1, "10 mm"], [30, 3, 2, "10 mm"], [40, 3, 2, "-5 mm"]]) SF.extend(rim(tube(x), x, z), d, type)
const half = (x, r = 2) => SF.extrude(SF.open(SF.arc(sketch(), [x + r, 10], [x, 10 + r], [x - r, 10])), "10 mm").bodies.item(0)
SF.extend(SF.near(half(0), [2, 10, 0.5]), "10 mm"); SF.extend(SF.near(half(10), [8, 10, 0.5]), "10 mm"); SF.extend(SF.near(half(20), [22, 10, 0.5]), "10 mm", 1)
SF.extend(SF.near(half(30), [32, 10, 0.5]), "10 mm", 2); SF.extend(SF.near(half(40), [40, 12, 1]), "7 mm")
// Cones about z, above each other.
let up = 20
const cone = () => {
  const s = sketch(XZ), at = (x, z) => { const p = s.modelToSketchSpace(point(x, 0, z + up)); return [p.x, p.y] }
  const b = SF.revolve(SF.open(SF.lines(s, [at(2, 0), at(3, 1.5)])[0]), root.zConstructionAxis, "360 deg").bodies.item(0); up += 10; return b
}
for (const [r, h, type] of [[2, 0, 0], [3, 1.5, 0], [2, 0, 1], [2, 0, 2], [3, 1.5, 2]]) { const b = cone(); SF.extend(SF.near(b, [r, 0, up - 10 + h]), "7 mm", type) }
return SF.all()
