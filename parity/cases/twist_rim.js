// A round rim about the path with a square hole, as a ring gear has; and where the lead changes at the profile: round
// the near and the far point of a circle, and not at all where both sides are as long.
const s = sketch(); circle(s, 0, 0, 1); rect(s, -0.5, -0.5, 0.5, 0.5)
twist(s.profiles.toArray().find((p) => p.profileLoops.count === 2), spindle(0, 0, 2), 40)
twist(circleAt(1, 0.5, 11.5), spindle(10, 0, 4), 80)
twist(rectAt(1, 0.5, 0.5, 21.5), spindle(20, 0, 2), 50)
twist(circleAt(1, 0.5, 30), spindle(30, 0, 4), 80)
return measure()
