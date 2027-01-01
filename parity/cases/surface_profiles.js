// Surfaces from several profiles at once, and to both sides of a sketch and of a profile with a hole.
const Z = root.zConstructionAxis, several = (d, draw) => { const s = sketch(); draw(s); SF.extrude(collection(s.profiles.toArray()), d) }
several("10 mm", (s) => { rect(s, 0, 0, 1, 1); rect(s, 3, 0, 4, 1) })
several("-10 mm", (s) => { rect(s, 10, 0, 12, 1); line(s, point(11, 0, 0), point(11, 1, 0)) })
several("10 mm", (s) => { circle(s, 20, 0, 1); circle(s, 20, 0, 2) })
const ell = [[30, 0], [32, 0], [32, 1]], both = (d, full) => (i) => i.setSymmetricExtent(value(d), full)
SF.extrude(SF.open(SF.lines(sketch(), ell)[0]), both("-10 mm", false))
SF.extrude(SF.open(SF.lines(sketch(), ell.map(([x, y]) => [x, y + 3]).reverse())[0]), both("10 mm", true))
SF.extrude(SF.open(SF.lines(sketch(), [[40, 0], [42, 0]])[0]), both("10 mm", false))
SF.extrude(SF.open(SF.arc(sketch(), [44, 0], [43, 1], [42, 0])), both("10 mm", false))
let up = 0
const spun = (draw, angle, sides = false) => {
  const s = sketch(XZ), m = ([x, z]) => { const p = s.modelToSketchSpace(point(x, 0, z + up)); return [p.x, p.y] }
  up += 5; return SF.revolve(draw(s, m), Z, angle, sides)
}
const bent = (at) => (s, m) => SF.open(SF.lines(s, at.map(m))[0]), cup = [[1, 0], [2, 0], [2, 3]]
for (const at of [cup, [...cup].reverse()]) { spun(bent(at), "40 deg", true); spun(bent(at), "90 deg"); spun(bent(at), "-90 deg") }
for (const angle of ["90 deg", "-90 deg"]) {
  spun((s, m) => {
    SF.lines(s, [[1, 0], [4, 0], [4, 3], [1, 3]].map(m), true); circle(s, ...m([2.5, 1.5]), 0.5)
    return s.profiles.toArray().find((p) => p.profileLoops.count === 2)
  }, angle)
}
// To both sides, Fusion also turns edges inside a chain that was drawn with its outside on the left.
return SF.all().map((b, i) => i === 5 || i === 8 ? { ...b, runs: null, turns: null } : b)
