// Surfaces put together along their edges: closed, open, in one plane, over a gap, and which of them says what is out.
const walls = (x, y, h) => { const s = sketch(); rect(s, x, y, x + 3, y + 2); return SF.extrude(prof(s), h) }
const plate = (x, y, z, w = 3, d = 2, turned = false) => { const s = layer(z), at = [[x, y], [x + w, y], [x + w, y + d], [x, y + d]]; return SF.patch(SF.lines(s, turned ? at.reverse() : at, true)[0]).bodies.item(0) }
// A box, whatever comes first; without its lid; and a can.
SF.stitch(SF.made(() => { walls(0, 0, "20 mm"); plate(0, 0, 0); plate(0, 0, 2) }))
SF.stitch(SF.made(() => { walls(5, 0, "20 mm"); plate(5, 0, 0, 3, 2, true) }).reverse())
SF.stitch(SF.made(() => { SF.extrude(SF.open(circle(sketch(), 12, 1, 1.5)), "20 mm"); for (const z of [0, 2]) SF.patch(circle(layer(z), 12, 1, 1.5)) }))
// A ball is closed by itself.
{ const s = sketch(), a = SF.arc(s, [20, 0], [21, 1], [20, 2]); SF.stitch([SF.revolve(SF.open(a), line(s, point(20, -1, 0), point(20, 3, 0)), "360 deg").bodies.item(0)]) }
// In one plane they become one face, also where a side is only partly shared. The last one picked says which side is out.
SF.stitch(SF.made(() => { plate(0, 5, 0, 2, 2); plate(2, 5, 0, 3, 2) })); SF.stitch(SF.made(() => { plate(7, 5, 0, 2, 2); plate(9, 5, 0, 3, 1) }))
SF.stitch(SF.made(() => { plate(14, 5, 0, 2, 2); plate(16, 5, 0, 3, 2, true) })); SF.stitch(SF.made(() => { plate(21, 5, 0, 3, 2); plate(24, 5, 0, 2, 2, true) }))
// A wall on a floor: the larger one keeps its side, and of two that are as large the last one.
for (const [x, h, turned] of [[0, 1, false], [6, 1, true], [12, 4, false], [18, 4, true], [24, 3, false], [30, 3, true]]) {
  const made = SF.made(() => { plate(x, 10, 0, 3, 2, turned); SF.extrude(SF.open(line(sketch(), point(x + 3, 10, 0), point(x + 3, 12, 0))), `${h * 10} mm`) })
  SF.stitch(made)
}
// A lid that is a little too high or too low.
for (const [x, z] of [[0, 2.005], [5, 1.995]]) SF.stitch(SF.made(() => { walls(x, 15, "20 mm"); plate(x, 15, 0); plate(x, 15, z) }), "0.05 mm")
SF.stitch(SF.made(() => { plate(10, 15, 0, 2, 2); plate(12.03, 15, 0, 3, 2) }), "0.3 mm")
// Two that touch nothing are one body.
SF.stitch(SF.made(() => { plate(18, 15, 0, 1, 1); plate(20, 15, 0, 2, 1); plate(22, 15, 0, 1, 1) }))
// With a solid.
for (const [x, operation] of [[0, JOIN], [6, CUT], [12, INTERSECT]]) {
  box(x + 1, 21, x + 5, 23, "10 mm")
  SF.stitch(SF.made(() => { walls(x, 20, "20 mm"); plate(x, 20, 0); plate(x, 20, 2) }), "0.01 mm", operation)
}
return SF.all()
