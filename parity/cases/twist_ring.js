// A groove in the bore of a ring, six times round.
const s = sketch(); circle(s, 0, 0, 1.5); circle(s, 0, 0, 1)
extrude(s.profiles.toArray().find((p) => p.profileLoops.count === 2), "30 mm")
const groove = twist(rectAt(0, 0.2, 0.2, 1), upright(0, 0, 3), 40, CUT)
const list = root.features.circularPatternFeatures, input = list.createInput(collection([groove]), root.zConstructionAxis)
input.quantity = value("6"); input.totalAngle = value("360 deg")
list.add(input)
root.features.mirrorFeatures.add(root.features.mirrorFeatures.createInput(collection([body()]), XY))
return measure()
