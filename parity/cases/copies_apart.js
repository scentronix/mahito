// Copies of a plate with a hole that lie over each other stay apart. A groove in one half of a plate that a slot
// cut in two is in that half of every copy, also of a copy's.
const rows = root.features.rectangularPatternFeatures, mirrors = root.features.mirrorFeatures
const row = (features, count, distance) => {
  const input = rows.createInput(collection(features), root.xConstructionAxis, value(count), value(distance), F.PatternDistanceType.SpacingPatternDistanceType)
  if ("quantityTwo" in input) input.quantityTwo = value("1")
  return rows.add(input)
}
row([box(1, 0, 5, 4, "10 mm"), box(2, 1, 3, 2, "10 mm", CUT)], "3", "20 mm")
const plate = box(1, 20, 11, 22, "10 mm"), slot = box(5, 19, 5.5, 23, "10 mm", CUT)
const s = sketch(); rect(s, 1, 21.6, 11, 21.8)
const input = root.features.extrudeFeatures.createInput(prof(s), CUT)
input.setDistanceExtent(false, value("3 mm"))
input.participantBodies = root.bRepBodies.toArray().filter((b) => Math.abs(b.boundingBox.minPoint.x - 5.5) < 1e-6)
const halves = row([plate, slot, root.features.extrudeFeatures.add(input)], "2", "120 mm")
mirrors.add(mirrors.createInput(collection([halves]), YZ))
// Those that are as large as each other in the order of their places, whatever the last digits are.
const order = (b) => [-b.volume, ...b.centre].map((v) => Math.round(v * 1e6))
return measure().sort((a, b) => order(a).map((v, i) => v - order(b)[i]).find((d) => d !== 0) ?? 0)
