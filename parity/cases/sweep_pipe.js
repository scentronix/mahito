// A pipe round a bend: a cylinder, a piece of a torus and a cylinder, with a circle at each joint.
sweep(prof(facing((s, at) => circle(s, ...at(0, 0), 0.5))), elbow())
return measure()
