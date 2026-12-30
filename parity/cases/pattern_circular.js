rod(0, 0, 3, "5 mm")
const cut = rod(2, 0, 0.3, "5 mm", CUT)
const patterns = root.features.circularPatternFeatures
const input = patterns.createInput(collection([cut]), root.zConstructionAxis)
input.quantity = value("6"); input.totalAngle = value("360 deg"); input.isSymmetric = false
patterns.add(input)
return measure()
