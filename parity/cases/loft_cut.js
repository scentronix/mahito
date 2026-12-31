// Cut out, added and kept: a loft with other bodies, all of them or only one.
const block = (x) => box(x - 3, -3, x + 3, 3, "40 mm"), sections = (x) => [circleAt(-1, 2.5, x), circleAt(2, 1, x), circleAt(5, 2, x)]
block(0); loft(sections(0), CUT)
block(10); loft(sections(10), JOIN)
block(20); loft(sections(20), INTERSECT, (i) => { i.participantBodies = root.bRepBodies.toArray().filter((b) => b.boundingBox.minPoint.x > 15) })
block(30); rod(30, 0, 0.5, "80 mm"); const post = root.bRepBodies.toArray().find((b) => b.boundingBox.maxPoint.z > 7)
loft([rectAt(-1, 2, 2, 30), rectAt(5, 1, 1, 30)], CUT, (i) => { i.participantBodies = root.bRepBodies.toArray().filter((b) => b.boundingBox.minPoint.x > 26 && !b.equals(post)) })
return measure()
