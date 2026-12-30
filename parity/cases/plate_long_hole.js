// The edges around the hole are longer than those around the plate.
box(0, 0, 4, 4, "5 mm")
const s = sketch(), P = [...Array(24)].map((_, i) => { const t = i * Math.PI / 12, r = i % 2 ? 0.4 : 1.8; return point(2 + r * Math.cos(t), 2 + r * Math.sin(t), 0) })
P.forEach((p, i) => line(s, p, P[(i + 1) % P.length]))
extrude(prof(s), "5 mm", CUT)
const top = flat(body(), "z", true)
return [{ outer: top.loops.toArray().map((l) => [l.isOuter, l.edges.count]).sort() }, ...measure()]
