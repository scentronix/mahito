// Half of a path with a bend in it.
sweep(prof(facing((s, at) => circle(s, ...at(0, 0), 0.5))), elbow(), NEW, (input) => { input.distanceOne = value("0.5") })
return measure()
