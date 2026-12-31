// Three blocks side by side, of one feature.
const rows = root.features.rectangularPatternFeatures
const input = rows.createInput(collection([box(1, 10, 3, 12, "10 mm")]), root.xConstructionAxis, value("3"), value("20 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
if ("quantityTwo" in input) input.quantityTwo = value("1")
rows.add(input)
return measure()
