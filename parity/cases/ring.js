const s = sketch(); circle(s, 0, 0, 2); circle(s, 0, 0, 1)
extrude(s.profiles.toArray().find(p => p.profileLoops.count === 2), "5 mm")
return measure()
