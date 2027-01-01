// Surfaces put together along their edges: closed, open, in one plane, and which of them says what is out.
const walls = (x, y, h) => { const s = sketch(); rect(s, x, y, x + 3, y + 2); return SF.extrude(prof(s), h) }
const plate = (x, y, z, w = 3, d = 2, turned = false) => { const s = layer(z), at = [[x, y], [x + w, y], [x + w, y + d], [x, y + d]]; return SF.patch(SF.lines(s, turned ? at.reverse() : at, true)[0]).bodies.item(0) }
// A box, whatever comes first; without its lid; and a can.
SF.stitch(SF.made(() => { walls(0, 0, "20 mm"); plate(0, 0, 0); plate(0, 0, 2) }))
SF.stitch(SF.made(() => { walls(5, 0, "20 mm"); plate(5, 0, 0, 3, 2, true) }).reverse())
SF.stitch(SF.made(() => { SF.extrude(SF.open(circle(sketch(), 12, 1, 1.5)), "20 mm"); for (const z of [0, 2]) SF.patch(circle(layer(z), 12, 1, 1.5)) }))
// A ball is closed by itself.
{ const s = sketch(), a = SF.arc(s, [20, 0], [21, 1], [20, 2]); SF.stitch([SF.revolve(SF.open(a), line(s, point(20, -1, 0), point(20, 3, 0)), "360 deg").bodies.item(0)]) }
// In one plane they become one face, also where a side is only partly shared. The last one picked says which side is out.
const over = (b) => { root.features.reverseNormalFeatures.add(collection([b])); return b }
SF.stitch(SF.made(() => { plate(0, 5, 0, 2, 2); plate(2, 5, 0, 3, 2) })); SF.stitch(SF.made(() => { plate(7, 5, 0, 2, 2); plate(9, 5, 0, 3, 1) }))
SF.stitch(SF.made(() => { plate(14, 5, 0, 2, 2); over(plate(16, 5, 0, 3, 2)) })); SF.stitch(SF.made(() => { plate(21, 5, 0, 3, 2); over(plate(24, 5, 0, 2, 2)) }))
// A wall on a floor, and a floor under a wall: the larger one keeps its side, and of two that are as large the last one.
const two = (x, y, h, turned) => SF.made(() => { plate(x, y, 0, 3, 2, turned); SF.extrude(SF.open(line(sketch(), point(x + 3, y, 0), point(x + 3, y + 2, 0))), `${h * 10} mm`) })
for (const [i, [h, turned]] of [[1, false], [1, true], [4, false], [4, true], [3, false], [3, true]].entries()) {
  SF.stitch(two(6 * i, 10, h, turned)); SF.stitch(two(6 * i, 25, h, turned).reverse())
}
// Two that touch nothing are one body.
SF.stitch(SF.made(() => { plate(18, 15, 0, 1, 1); plate(20, 15, 0, 2, 1); plate(22, 15, 0, 1, 1) }))
// With a solid.
for (const [x, operation] of [[0, JOIN], [6, CUT], [12, INTERSECT]]) {
  box(x + 1, 21, x + 5, 23, "10 mm")
  SF.stitch(SF.made(() => { walls(x, 20, "20 mm"); plate(x, 20, 0); plate(x, 20, 2) }), "0.01 mm", operation)
}
return SF.all()
