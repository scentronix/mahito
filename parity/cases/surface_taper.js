// Surfaces that lean: towards the side that they look to, with free ends square to their own curve.
const E = F.ExtentDirections, tilt = (angle, back = false) => (input) =>
  input.setOneSideExtent(F.DistanceExtentDefinition.create(value("10 mm")), E[back ? "NegativeExtentDirection" : "PositiveExtentDirection"], value(angle))
for (const [i, [angle, back]] of [["10 deg", false], ["-10 deg", false], ["10 deg", true]].entries()) {
  const y = 10 * i, s = sketch(), t = sketch(), u = sketch()
  SF.extrude(SF.open(line(sketch(), point(0, y, 0), point(4, y, 0))), tilt(angle, back))
  SF.extrude(SF.open(SF.lines(sketch(), [[10, y], [14, y], [14, y + 3]])[0]), tilt(angle, back))
  SF.extrude(SF.open(SF.arc(sketch(), [22, y], [20, y + 2], [18, y])), tilt(angle, back))
  rect(s, 30, y, 33, y + 2); SF.extrude(prof(s), tilt(angle, back))
  circle(t, 40, y, 1); SF.extrude(prof(t), tilt(angle, back))
  rect(u, 50, y, 54, y + 4); circle(u, 52, y + 2, 1)
  SF.extrude(u.profiles.toArray().find((p) => p.profileLoops.count === 2), tilt(angle, back))
}
return SF.all()
