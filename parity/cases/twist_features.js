// Cut square to the axis and by a round face about it, as a groove, a rib and what is common to both.
const up = (x) => spindle(x, 0, 3)
rod(0, 0, 1, "30 mm"); twist(rectAt(0, 0.3, 0.3, 1), up(0), 60, CUT)
rod(10, 0, 1, "30 mm"); twist(rectAt(0, 0.25, 0.25, 11), up(10), 50, JOIN)
twist(rectAt(0, 1, 1, 20), up(20), 60); rod(20, 0, 1.2, "30 mm", INTERSECT)
twist(rectAt(0, 1, 0.9, 30), up(30), 60); const low = layer(1); rect(low, 28, -2, 32, 2); extrude(prof(low), "30 mm", CUT)
twist(rectAt(0, 1, 0.8, 40), up(40), 60); const round = sketch(); circle(round, 40, 0, 1.1); circle(round, 40, 0, 3)
extrude(round.profiles.toArray().find((p) => p.profileLoops.count === 2), "30 mm", CUT)
return measure()
