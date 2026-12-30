// One row of new bodies. Left to itself, Fusion makes three rows of it, on top of each other.
const pin = rod(1, 1, 0.3, "5 mm")
const patterns = root.features.rectangularPatternFeatures
const input = patterns.createInput(collection([pin]), root.xConstructionAxis, value("4"), value("13 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
if ("quantityTwo" in input) input.quantityTwo = value("1")
patterns.add(input)
return measure().sort((a, b) => a.centre[0] - b.centre[0])
