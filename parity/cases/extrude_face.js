// Flat faces as profiles, without a sketch: one alone, two that touch and are not as high, a round one into its
// body, and one that is revolved.
const list = root.features.extrudeFeatures, up = (b) => flat(b, "z", true)
const one = box(0, 0, 2, 1, "10 mm"); list.addSimple(up(one.bodies.item(0)), value("5 mm"), NEW)
const [low, high] = [box(4, 0, 5, 1, "10 mm"), box(5, 0, 6, 1, "12 mm")].map((f) => up(f.bodies.item(0))); list.addSimple(collection([low, high]), value("5 mm"), NEW)
const post = rod(9, 1, 1, "20 mm"); list.addSimple(up(post.bodies.item(0)), value("-5 mm"), CUT)
const arm = box(12, 0, 13, 1, "10 mm").bodies.item(0), s = sketch(up(arm)), axis = line(s, ...[0, 1].map((y) => s.modelToSketchSpace(point(14, y, 1))))
const input = root.features.revolveFeatures.createInput(up(arm), axis, NEW); input.setAngleExtent(false, value("60 deg")); root.features.revolveFeatures.add(input)
one.extentOne.distance.expression = "12 mm"; post.extentOne.distance.expression = "25 mm"
return measure().sort((a, b) => Math.round((a.centre[0] - b.centre[0]) * 1e3) || Math.round((a.centre[1] - b.centre[1]) * 1e3) || a.centre[2] - b.centre[2])
