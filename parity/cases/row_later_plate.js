// A row of a cut takes no plate that was added after the cut: the copy on the first plate cuts it, the one
// on the later plate does nothing.
const level = root.constructionPlanes.createInput(); level.setByOffset(XY, value("10 mm"))
const low = root.constructionPlanes.add(level)
const plate = (x, w) => { const s = sketch(low); rect(s, x, 0, x + w, 4); return extrude(prof(s), "10 mm") }
plate(0, 6)
const top = root.constructionPlanes.createInput(); top.setByOffset(XY, value("20 mm"))
const on = sketch(root.constructionPlanes.add(top)); circle(on, 1, 2, 0.5)
const cut = extrude(prof(on), "-10 mm", CUT)
plate(7, 4)
const rows = root.features.rectangularPatternFeatures
rows.add(rows.createInput(collection([cut]), root.xConstructionAxis, value("3"), value("40 mm"), F.PatternDistanceType.SpacingPatternDistanceType))
return measure()
