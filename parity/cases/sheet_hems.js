// Every hem at the start of its edge, and some set back, or on the edge below.
const plate = (x, shape, ...given) => { SM.base([x, 0, x + 4, 3]); SM.hem(shape, SM.at(x + 4, 1.5, given.shift()), ...given) }
plate(0, "Flat", 0.25, "8 mm")
plate(10, "Open", 0.25, "8 mm", "2 mm")
plate(20, "Rolled", 0.25, "2 mm", "270 deg")
plate(30, "Teardrop", 0.25, "2 mm", "14 mm", "1 mm")
plate(40, "Rope", 0.25, "20 mm", "2 mm", "2 mm")
plate(50, "Double", 0.25, "2 mm", "16 mm", "2 mm")
plate(60, "Flat", 0, "8 mm", "TangentToSide")
plate(70, "Double", 0, "2 mm", "16 mm", "2 mm", "TangentToSide")
return measure()
