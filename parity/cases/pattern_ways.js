// Which way rows go along lines and edges. With a second direction, also for one row, they go away from where
// the two cross, and alone along an edge the way its first coedge runs.
const rows = root.features.rectangularPatternFeatures, Y = root.yConstructionAxis, s = sketch()
const row = (b, along, two, distance = "0 mm", count = "1") => {
  const input = rows.createInput(collection([b]), along, value("2"), value("30 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
  if (two) input.setDirectionTwo(two, value(count), value(distance))
  else if ("quantityTwo" in input) input.quantityTwo = value("1") // Without it Fusion makes three.
  return rows.add(input)
}
const marker = (x, y, size) => box(x, y, x + size, y + size, "2 mm").bodies.item(0)
const of = (x0, y0, x1, y1) => line(s, point(x0, y0, 0), point(x1, y1, 0))
// Towards the axis that is the second direction, and across it: less than half, just half and more.
row(marker(0, 10, 0.3), of(9, 0, 5, 0), Y)
row(marker(0, 20, 0.4), of(-1, 1, 3, 1), Y)
row(marker(0, 30, 0.5), of(2, 2, -2, 2), Y)
row(marker(0, 40, 0.6), of(-3, 3, 1, 3), Y)
// Two lines that cross beyond both, with two rows.
row(marker(0, 50, 0.7), of(45, 8, 42, 8), of(40, 3, 40, 0), "20 mm", "2")
// The edges of a box that goes up and of one that goes down, with and without a second direction.
const edge = (b, x, y, z) => b.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(x, y, z)) < 1e-6)
const up = box(20, 0, 23, 2, "10 mm").bodies.item(0), down = box(30, 0, 33, 2, "-10 mm").bodies.item(0)
row(marker(0, 60, 0.8), edge(up, 21.5, 2, 0)); row(marker(0, 70, 0.9), edge(up, 21.5, 2, 1))
row(marker(0, 80, 1.1), edge(up, 20, 2, 0.5)); row(marker(0, 90, 1.2), edge(up, 23, 2, 0.5))
row(marker(0, 100, 1.3), edge(up, 21.5, 2, 0), Y)
row(marker(0, 110, 1.4), edge(down, 31.5, 2, 0)); row(marker(0, 120, 1.5), edge(down, 31.5, 2, -1))
row(marker(0, 130, 1.6), edge(down, 30, 0, -0.5)); row(marker(0, 140, 1.7), edge(down, 30, 2, -0.5))
// A construction axis goes its own way, as those of the origin do: here towards the Y axis, which is the second.
const axis = (along) => { const input = root.constructionAxes.createInput(); input.setByEdge(along); return root.constructionAxes.add(input) }
row(marker(0, 150, 1.8), axis(of(9, 4, 5, 4)), Y)
return measure()
