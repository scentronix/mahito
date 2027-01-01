// Surfaces made larger along their edges, or with another beside them: flat ones first.
let n = 0
const next = (at = [[0, 0], [4, 0], [4, 3], [0, 3]]) => { const x = 10 * (n % 6), y = 10 * Math.floor(n / 6); n += 1; return [SF.sheet(at.map(([p, q]) => [p + x, q + y])), (p, q, z = 0) => [p + x, q + y, z]] }
const go = (shape, edges, distance, type, more) => { const [b, at] = next(shape); SF.extend(SF.near(b, ...edges.map((p) => at(...p))), distance, type, more) }
const R = [4, 1.5], T = [2, 3], L = [0, 1.5], B = [2, 0], slant = [[0, 0], [4, 0], [5, 3], [0, 3]]
for (const [type, d] of [[0, "10 mm"], [1, "10 mm"], [2, "10 mm"], [2, "-10 mm"]]) go(undefined, [R], d, type)
go(undefined, [R, T], "10 mm"); go(undefined, [R, L], "10 mm"); go(undefined, [R, T, L, B], "10 mm"); go(undefined, [R, T], "10 mm", 2)
for (const align of [false, true]) go(slant, [[4.5, 1.5]], "10 mm", 0, { align })
go(slant, [[4.5, 1.5], [2.5, 3]], "10 mm"); go([[0, 0], [4, 0], [0, 3]], [[2, 0], [2, 1.5], [0, 1.5]], "5 mm")
const inner = [[0, 0], [4, 0], [4, 1], [1, 1], [1, 3], [0, 3]]; go(inner, [[2.5, 1], [1, 2]], "5 mm"); go(inner, [[2.5, 1]], "5 mm")
for (const [x, type] of [[0, 0], [5, 2]]) SF.extend(SF.patch(circle(sketch(), x, 40, 1)).bodies.item(0).edges.toArray(), "5 mm", type)
{ const s = sketch(); rect(s, 10, 38, 14, 42); circle(s, 12, 40, 1); const b = SF.patch(s.profiles.toArray().find((p) => p.profileLoops.count === 2)).bodies.item(0); SF.extend(b.edges.toArray().filter((e) => !isLine(e)), "5 mm") }
const bend = (x) => SF.extrude(SF.open(SF.lines(sketch(), [[x, 50], [x + 4, 50], [x + 4, 53]])[0]), "20 mm").bodies.item(0)
SF.extend(SF.near(bend(0), [2, 50, 2]), "10 mm"); SF.extend(SF.near(bend(10), [12, 50, 2], [14, 51.5, 2]), "10 mm")
return SF.all()
