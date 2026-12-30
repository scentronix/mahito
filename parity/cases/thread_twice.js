// The last of two threads on a face decides, and one feature can thread the shafts of several bodies.
const [a, b] = [0, 3].map((x) => rod(x, 0, 0.5, "30 mm").bodies.item(0)), face = barrel(a, 0.5)
thread([face, barrel(b, 0.5)], screw("M10x1.5", "6g", false))
thread(a.faces.toArray().find((f) => !isPlane(f)), screw("M10x1", "6g", false), "10 mm", "0 mm", false, false)
return measure()