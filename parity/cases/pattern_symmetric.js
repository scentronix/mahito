// An even number spreads one further to one side than to the other.
rod(0, 0, 3, "5 mm")
const spread = (x, count, angle) => {
  const input = root.features.circularPatternFeatures.createInput(collection([rod(x, 0, 0.1, "5 mm", CUT)]), root.zConstructionAxis)
  input.quantity = value(count); input.totalAngle = value(angle); input.isSymmetric = true
  root.features.circularPatternFeatures.add(input)
}
spread(2.5, "4", "90 deg"); spread(2, "2", "50 deg"); spread(1.5, "3", "80 deg")
return measure()
