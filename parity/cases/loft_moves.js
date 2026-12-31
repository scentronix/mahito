// Later changes: to a section, to where one is and to an end condition, with a pattern and a mirror of
// the loft following along.
const s = sketch(); circle(s, 0, 0, 1); s.sketchDimensions.addRadialDimension(s.sketchCurves.sketchCircles.item(0), point(2, 2, 0)).parameter.expression = "10 mm"
const planes = root.constructionPlanes, input = planes.createInput(); input.setByOffset(XY, value("30 mm")); const high = planes.add(input), t = sketch(high); circle(t, 0, 0, 0.5)
const f = loft([prof(s), prof(t)], NEW, (i, made) => made[0].setDirectionEndCondition(value("0 deg"), value("1")))
const patterns = root.features.rectangularPatternFeatures, row = patterns.createInput(collection([f]), root.xConstructionAxis, value("2"), value("50 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
if ("quantityTwo" in row) row.quantityTwo = value("1") // or Fusion makes three rows
patterns.add(row)
const mirrors = root.features.mirrorFeatures; mirrors.add(mirrors.createInput(collection([f]), high))
// All are as large, so they are told by where they are.
const all = () => measure().sort((a, b) => a.centre[0] - b.centre[0] + (a.centre[2] - b.centre[2]) / 100)
const out = [all()], radius = s.sketchDimensions.item(0).parameter
radius.expression = "15 mm"; out.push(all())
high.definition.offset.expression = "20 mm"; out.push(all())
f.timelineObject.rollTo(true); const { angle, weight } = f.loftSections.item(0).endCondition; design.timeline.moveToEnd()
angle.expression = "45 deg"; weight.expression = "0.5"; out.push(all())
return out
