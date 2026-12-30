box(0, 0, 6, 4, "5 mm")
const cut = rod(1, 1, 0.3, "5 mm", CUT)
const patterns = root.features.rectangularPatternFeatures
const input = patterns.createInput(collection([cut]), root.xConstructionAxis, value("4"), value("13 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
input.setDirectionTwo(root.yConstructionAxis, value("2"), value("20 mm"))
patterns.add(input)
return measure()
