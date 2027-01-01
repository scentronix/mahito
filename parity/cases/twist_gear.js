// A tooth with a round tip joined to a wheel, eight times round it, and a bore. Left over are its two sides, its tip and
// the wheel between the teeth.
rod(0, 0, 1, "20 mm")
const s = sketch(), at = (r, a) => point(r * Math.cos(a), r * Math.sin(a), 0), tip = turning(s, point(0, 0, 0), at(1.4, -0.12), 0.24), foot = turning(s, point(0, 0, 0), at(0.8, -0.2), 0.4)
line(s, tip.startSketchPoint, foot.startSketchPoint); line(s, tip.endSketchPoint, foot.endSketchPoint)
const tooth = twist(prof(s), spindle(0, 0, 2), 30, JOIN)
const list = root.features.circularPatternFeatures, input = list.createInput(collection([tooth]), root.zConstructionAxis)
input.quantity = value("8"); input.totalAngle = value("360 deg")
list.add(input)
const bore = sketch(); circle(bore, 0, 0, 0.4); extrude(prof(bore), "20 mm", CUT)
return measure()
