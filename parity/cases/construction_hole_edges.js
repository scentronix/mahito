// A plane at 30 degrees, an axis and a point at a quarter of each level edge of plates with holes: which way each leans,
// points and begins. The lines of the holes are drawn both ways round, and to and fro.
const on = (kind, set) => { const all = root[`construction${kind}`], i = all.createInput(); set(i); return all.add(i).geometry }
const ring = (s, x, y, drawn) => drawn.forEach(([a, b, c, d]) => line(s, point(x + a, y + b, 0), point(x + c, y + d, 0)))
const numbers = ({ x, y, z }) => [x, y, z], where = (e) => { const [a, b] = ends(e); return (a.x + b.x) * 1e4 + (a.y + b.y) * 100 + a.z }
return [[0, "10 mm"], [10, "-10 mm"]].map(([y, height]) => {
  const s = sketch(); rect(s, 0, y, 12, y + 4)
  ring(s, 1, y + 1, [[0, 0, 2, 0], [2, 0, 2, 2], [2, 2, 0, 2], [0, 2, 0, 0]])
  ring(s, 5, y + 1, [[0, 0, 0, 2], [0, 2, 2, 2], [2, 2, 2, 0], [2, 0, 0, 0]])
  ring(s, 9, y + 1, [[0, 0, 2, 0], [2, 2, 2, 0], [2, 2, 0, 2], [0, 0, 0, 2]])
  const plate = extrude(s.profiles.toArray().sort((a, b) => area(b) - area(a))[0], height).bodies.item(0)
  const level = plate.edges.toArray().filter((e) => isLine(e) && Math.abs(ends(e)[0].z - ends(e)[1].z) < 1e-6)
  return level.sort((a, b) => where(a) - where(b)).map((e) => [
    numbers(on("Planes", (i) => i.setByAngle(e, value("30 deg"), XY)).normal),
    numbers(on("Axes", (i) => i.setByEdge(e)).direction),
    numbers(on("Points", (i) => i.setByDistanceOnPath(e, value(0.25)))),
  ])
})
