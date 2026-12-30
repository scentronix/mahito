// A feature takes what the curves round its profiles still bound, whole, when they no longer bound the
// same together: a plate round a hole, with a line across it, once the hole is off the plate; two
// circles, nearer and further apart; and where a circle lies on a plate, once all of it does.
const across = F.DimensionOrientations.HorizontalDimensionOrientation, seen = []
const placed = (s, x, y, r) => {
  const c = circle(s, x, y, r)
  return s.sketchDimensions.addDistanceDimension(s.originPoint, c.centerSketchPoint, across, point(x / 2, y + 2, 0)).parameter
}
const plate = sketch(); rect(plate, 0, 0, 4, 3)
const hole = placed(plate, 2, 1.5, 0.5)
extrude(plate.profiles.toArray().sort((p, q) => area(q) - area(p))[0], "10 mm")
line(plate, point(3, -1, 0), point(3, 4, 0))
const pair = sketch(); circle(pair, 1, 10, 1)
const second = placed(pair, 2, 10, 1)
extrude(collection(pair.profiles.toArray()), "10 mm")
const two = sketch(); circle(two, 1, 14, 1)
const other = placed(two, 4, 14, 0.9)
extrude(collection(two.profiles.toArray()), "10 mm")
const edge = sketch(); rect(edge, 0, 20, 4, 23)
const disc = placed(edge, 4.1, 21.5, 0.5)
extrude(smallest(edge), "10 mm")
for (const [a, b, c, d] of [["60 mm", "25 mm", "20 mm", "20 mm"], ["40 mm", "15 mm", "80 mm", "25 mm"], ["20 mm", "20 mm", "41 mm", "40 mm"]]) {
  hole.expression = a; second.expression = b; disc.expression = c; other.expression = d
  seen.push(...measure())
}
return seen
