// Copies of surfaces, of the body and of the feature, and what they look like in a mirror.
const made = (x) => SF.extrude(SF.open(SF.lines(sketch(), [[x, 1], [x + 2, 1], [x + 2, 2]])[0]), "10 mm")
const one = made(1), two = made(11), { mirrorFeatures, rectangularPatternFeatures, circularPatternFeatures } = root.features
mirrorFeatures.add(mirrorFeatures.createInput(collection([one.bodies.item(0)]), XZ))
mirrorFeatures.add(mirrorFeatures.createInput(collection([two]), XZ))
for (const [what, along] of [[one, "30 mm"], [one.bodies.item(0), "60 mm"]]) {
  const row = rectangularPatternFeatures.createInput(collection([what]), root.zConstructionAxis, value("2"), value(along), F.PatternDistanceType.SpacingPatternDistanceType)
  if ("quantityTwo" in row) row.quantityTwo = value("1") // Without it Fusion makes three.
  rectangularPatternFeatures.add(row)
}
const ring = circularPatternFeatures.createInput(collection([two.bodies.item(0)]), root.zConstructionAxis)
ring.quantity = value("3"); circularPatternFeatures.add(ring)
return SF.all()
