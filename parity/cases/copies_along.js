// A new body copied together with its cut or join: each copy is done to the copy of the body. A body that is
// not copied along is cut by every copy, and one that was added later by none.
const rows = root.features.rectangularPatternFeatures, mirrors = root.features.mirrorFeatures
const row = (features, distance) => {
  const input = rows.createInput(collection(features), root.xConstructionAxis, value("2"), value(distance), F.PatternDistanceType.SpacingPatternDistanceType)
  if ("quantityTwo" in input) input.quantityTwo = value("1")
  return rows.add(input)
}
const plate = (y) => box(1, y, 5, y + 4, "10 mm")
// A hole far away and one where the copy is over the first plate, and a boss.
const first = row([plate(0), box(2, 1, 3, 2, "10 mm", CUT)], "60 mm")
row([plate(10), box(2, 11, 3, 12, "10 mm", CUT)], "20 mm")
row([plate(20), box(2, 21, 3, 22, "20 mm", JOIN)], "20 mm")
// A bar beside the plates, and a block that comes after them.
box(1, 34.5, 21, 36, "10 mm")
const cuts = [plate(30), box(2, 31, 3, 35.5, "10 mm", CUT)]
box(7, 30, 11, 34, "10 mm")
row(cuts, "60 mm")
// The row in a mirror.
mirrors.add(mirrors.createInput(collection([first]), YZ))
// Those that are as large as each other in the order of their places, whatever the last digits are.
const order = (b) => [-b.volume, ...b.centre].map((v) => Math.round(v * 1e6))
return measure().sort((a, b) => order(a).map((v, i) => v - order(b)[i]).find((d) => d !== 0) ?? 0)
