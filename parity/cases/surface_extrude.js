// Surfaces that lines, arcs and profiles sweep: which are one face, and which side of them is out.
const along_x = (y, ...xs) => SF.lines(sketch(), xs.map((x) => [x, y])), told = []
const ell = [[0, 0], [4, 0], [4, 3]], on = (x, y, at) => at.map(([p, q]) => [p + x, q + y])
const E = F.ExtentDirections, D = (d) => F.DistanceExtentDefinition.create(value(d))
SF.extrude(SF.open(along_x(0, 0, 4)[0]), "20 mm")
SF.extrude(SF.open(along_x(2, 4, 0)[0]), "20 mm")
SF.extrude(SF.open(along_x(4, 0, 4)[0]), "-20 mm")
SF.extrude(SF.open(along_x(6, 0, 4, 7)[1]), "20 mm")
SF.extrude(SF.open(SF.lines(sketch(), on(10, 0, ell))[1]), "20 mm")
SF.extrude(SF.open(SF.lines(sketch(), on(10, 5, ell).reverse())[0]), "20 mm")
SF.extrude(SF.open(SF.lines(sketch(), on(10, 10, ell))[0]), "-20 mm")
SF.extrude(SF.open(SF.lines(sketch(), on(10, 15, ell))[0], false), "20 mm")
SF.extrude(SF.open(SF.lines(sketch(), on(10, 20, ell))), "20 mm")
SF.extrude(SF.open(SF.lines(sketch(XZ), [[0, 0], [1, 0], [2, 1], [2, 3], [1, 4]])[2]), (i) => i.setTwoSidesExtent(D("2 mm"), D("5 mm")))
for (const [x, from, to] of [[20, -2, 2], [30, 2, -2]]) SF.extrude(SF.open(SF.arc(sketch(), [x + from, 0], [x, 2], [x + to, 0])), "10 mm")
{ const s = sketch(); circle(s, 20, 8, 1.5); SF.extrude(prof(s), "20 mm") }
SF.extrude(SF.open(circle(sketch(), 25, 8, 1.5)), "-20 mm")
{ const s = sketch(); rect(s, 20, 12, 23, 14); SF.extrude(prof(s), (i) => i.setSymmetricExtent(value("10 mm"), false)) }
{ const s = sketch(); rect(s, 25, 12, 28, 14); SF.extrude(prof(s), (i) => i.setOneSideExtent(D("10 mm"), E.NegativeExtentDirection)) }
for (const [x, d] of [[20, "20 mm"], [26, "-20 mm"]]) {
  const s = sketch(); rect(s, x, 20, x + 4, 24); circle(s, x + 2, 22, 1)
  SF.extrude(s.profiles.toArray().find((p) => p.profileLoops.count === 2), d)
}
SF.extrude(SF.open(SF.lines(sketch(), [[30, 20], [33, 20], [33, 22]], true)[0]), "10 mm")
// Of an outline to both sides one of the edges goes the other way, and there is no rule for which.
return SF.all().map((b, i) => i === 14 ? { ...b, runs: null } : b)
