// A round groove in the top of a plate, with a bend in it.
box(0, -2, 8, 5, "-20 mm")
sweep(prof(facing((s, at) => circle(s, ...at(0, 0), 0.5))), elbow(), CUT)
return measure()
