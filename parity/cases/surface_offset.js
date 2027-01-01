// Copies of faces beside them, with sharp corners and with round ones.
const ell = (x, y) => SF.extrude(SF.open(SF.lines(sketch(), [[x, y], [x + 4, y], [x + 4, y + 3]])[0]), "20 mm").bodies.item(0)
const tube = (x, y) => SF.extrude(SF.open(circle(sketch(), x, y, 2)), "30 mm").bodies.item(0)
// What a chain in x and z sweeps about the z axis, all the way. Above each other.
let up = 40
const turned = (at) => {
  const s = sketch(XZ), to = ([x, z]) => { const p = s.modelToSketchSpace(point(x, 0, z + up)); return [p.x, p.y] }
  up += 10; return SF.revolve(SF.open(SF.lines(s, at.map(to))[0]), root.zConstructionAxis, "360 deg").bodies.item(0)
}
// A whole ball of radius 1.
const ball = () => {
  const s = sketch(XZ), to = (x, z) => { const p = s.modelToSketchSpace(point(x, 0, z + up)); return [p.x, p.y] }
  up += 10; return SF.revolve(SF.open(SF.arc(s, to(0, 0), to(1, 1), to(0, 2))), root.zConstructionAxis, "360 deg").bodies.item(0)
}
const all = (b) => b.faces.toArray()
for (const [x, d] of [[0, "5 mm"], [6, "-5 mm"]]) SF.offset(SF.sheet([[x, 0], [x + 3, 0], [x + 3, 2], [x, 2]]), d)
for (const [x, d, type] of [[0, "5 mm", 0], [6, "-5 mm", 0], [12, "5 mm", 1], [18, "-5 mm", 1]]) SF.offset(all(ell(x, 4)), d, type)
SF.offset(SF.sides(ell(24, 4), [28, 5.5, 1]), "5 mm", 0, false)
// Five sides in a row, of which one corner turns the other way.
SF.offset(SF.extrude(SF.open(SF.lines(sketch(), [[30, 7], [30, 5], [32, 5], [32, 4], [35, 4], [35, 7]])[0]), "20 mm").bodies.item(0), "5 mm")
SF.offset(SF.extrude(SF.open(SF.lines(sketch(), [[40, 4], [44, 4], [41, 6]])[0]), "20 mm").bodies.item(0), "3 mm")
for (const [x, d] of [[0, "5 mm"], [6, "-5 mm"]]) SF.offset(all(tube(x, 12)), d)
SF.offset(turned([[2, 0], [3, 1.5]]), "3 mm"); SF.offset(ball(), "3 mm")
for (const [d, type] of [["2 mm", 0], ["-2 mm", 0], ["2 mm", 1]]) SF.offset(turned([[0, 0], [2, 0], [2, 3]]), d, type)
// Faces of a solid: the top, two sides, a corner.
for (const [x, sides, d, type] of [[0, [2], "5 mm", 0], [6, [0, 1], "5 mm", 0], [12, [0, 1, 2], "5 mm", 0], [18, [0, 1, 2], "-5 mm", 0], [24, [0, 1, 2], "5 mm", 1]]) {
  const b = box(x, 18, x + 3, 20, "10 mm").bodies.item(0), at = [[x + 3, 19, 0.5], [x + 1.5, 20, 0.5], [x + 1.5, 19, 1]]
  SF.offset(SF.sides(b, ...sides.map((i) => at[i])), d, type, false)
}
return SF.all()
