// A sweep follows its path and its profile when a parameter changes, and can be mirrored and repeated.
const across = F.DimensionOrientations.HorizontalDimensionOrientation, long = design.userParameters.add("long", value("30 mm"), "mm", "")
const first = elbow(0, 1), s = first.parentSketch, p = sketch(YZ)
s.geometricConstraints.addHorizontal(first)
const turn = s.sketchCurves.sketchArcs.item(0), last = s.sketchCurves.sketchLines.item(1)
s.geometricConstraints.addTangent(first, turn); s.geometricConstraints.addTangent(turn, last); s.geometricConstraints.addVertical(last)
s.geometricConstraints.addVerticalPoints(s.originPoint, first.startSketchPoint)
s.sketchDimensions.addDistanceDimension(s.originPoint, first.startSketchPoint, F.DimensionOrientations.VerticalDimensionOrientation, point(-1, 0.5, 0))
s.sketchDimensions.addDistanceDimension(last.startSketchPoint, last.endSketchPoint, F.DimensionOrientations.VerticalDimensionOrientation, point(6, 4, 0))
s.sketchDimensions.addRadialDimension(turn, point(4, 2, 0))
s.sketchDimensions.addDistanceDimension(first.startSketchPoint, first.endSketchPoint, across, point(2, 0, 0)).parameter.expression = "long"
const middle = p.modelToSketchSpace(point(0, 1, 0)), round = circle(p, middle.x, middle.y, 0.5)
const wide = p.sketchDimensions.addDiameterDimension(round, point(2, 2, 0)).parameter
const pipe = sweep(prof(p), first)
const mirrors = root.features.mirrorFeatures; mirrors.add(mirrors.createInput(collection([pipe]), XZ))
const rows = root.features.rectangularPatternFeatures
const row = rows.createInput(collection([pipe]), root.zConstructionAxis, value("2"), value("20 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
row.setDirectionTwo(root.yConstructionAxis, value("2"), value("100 mm")); rows.add(row)
long.expression = "45 mm"; wide.expression = "8 mm"
// All are as large, so they are told apart by where they are.
const place = (b) => b.centre[1] + 10 * b.centre[2]
return measure().sort((a, b) => place(a) - place(b))
