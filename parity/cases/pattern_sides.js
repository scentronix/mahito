// Rows to both sides, numbers that are rounded, and copies that are left out of rows and circles.
const rows = root.features.rectangularPatternFeatures, X = root.xConstructionAxis, Y = root.yConstructionAxis
const { SpacingPatternDistanceType: STEP, ExtentPatternDistanceType: WHOLE } = F.PatternDistanceType
const cube = (y) => box(0, y, 1, y + 1, "10 mm").bodies.item(0)
const spread = (what, count, distance, { type = STEP, two = ["1", "0 mm"], one = false, other = false } = {}) => {
  const input = rows.createInput(collection([what]), X, value(count), value(distance), type)
  input.setDirectionTwo(Y, ...two.map((v) => value(v)))
  input.isSymmetricInDirectionOne = one; input.isSymmetricInDirectionTwo = other; return rows.add(input)
}
// Fusion says that it is not implemented, and does it.
const without = (made, ids) => { made.timelineObject.rollTo(true); try { made.suppressedElementsIds = ids } catch {} design.timeline.moveToEnd() }
spread(cube(0), "4", "20 mm", { one: true })
spread(cube(10), "4", "60 mm", { type: WHOLE, one: true })
spread(cube(20), "5", "60 mm", { type: WHOLE, one: true })
spread(cube(40), "2", "20 mm", { two: ["3", "30 mm"], one: true, other: true })
spread(cube(60), "2.4", "20 mm"); spread(cube(65), "2.5", "20 mm"); spread(cube(70), "0", "20 mm")
const plate = box(0, 80, 14, 88, "10 mm"), i = root.constructionPlanes.createInput(); i.setByOffset(XY, value("10 mm"))
const s = sketch(root.constructionPlanes.add(i)); rect(s, 1, 81, 2, 82)
const grid = spread(extrude(prof(s), "10 mm", JOIN), "4", "25 mm", { two: ["2", "40 mm"] })
without(grid, [1, 6])
// To both sides they are counted from the far side, and round a circle from the original.
const wide = spread(cube(100), "4", "20 mm", { two: ["3", "30 mm"], one: true, other: true }); without(wide, [0, 6, 11])
const ring = (x, count, set = () => {}) => {
  const rings = root.features.circularPatternFeatures, input = rings.createInput(collection([box(x, 0, x + 1, 1, "10 mm").bodies.item(0)]), root.zConstructionAxis)
  input.quantity = value(count); input.totalAngle = value("180 deg"); set(input); return rings.add(input)
}
const turn = ring(30, "5"), both = ring(40, "6", (i) => { i.isSymmetric = true }); without(turn, [1, 3]); without(both, [0, 4])
spread(cube(120), "0", "20 mm", { two: ["3", "20 mm"] }); spread(cube(130), "3", "20 mm", { two: ["0", "20 mm"] })
// Copies are as large as what they are copies of, but for the last digits, so those don't count for the order.
const key = (b) => [-b.volume, ...b.centre].map((v) => Math.round(v * 1e6))
const all = () => measure().map((b) => [key(b), b]).sort(([p], [q]) => p.map((v, i) => v - q[i]).find((d) => d !== 0) ?? 0).map(([, b]) => b)
const was = all()
grid.quantityOne.expression = "5"
for (const { quantity } of [turn, both]) quantity.expression = "7"
return [was, all(), [grid, wide, turn, both].map((f) => [...f.suppressedElementsIds].sort((a, b) => a - b))]
