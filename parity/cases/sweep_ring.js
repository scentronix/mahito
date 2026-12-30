// A pipe with a wall.
const s = facing((s, at) => { circle(s, ...at(0, 0), 0.5); circle(s, ...at(0, 0), 0.35) })
sweep(s.profiles.toArray().find((p) => p.profileLoops.count === 2), elbow())
return measure()
