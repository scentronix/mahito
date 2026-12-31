// Contour flanges: every side and direction, bends both ways, one line, and a radius of its own.
const L = (x, y = 0) => [[x, y], [x + 4, y], [x + 4, y + 3]]
const side = (name) => (i) => { i.orientation = F.FlangeOrientations[`${name}FlangeOrientation`] }
SM.contour(SM.path(L(0)), "20 mm")
SM.contour(SM.path(L(10)), "-20 mm", side("SideTwo"))
SM.contour(SM.path(L(20)), "20 mm", (i) => { side("Centered")(i); i.setSymmetricDirection(value("10 mm")) })
SM.contour(SM.path([[30, 0], [33, 0], [35, 3], [38, 3], [38, 1]]), "20 mm", (i) => i.setTwoSidesDirection(value("15 mm"), value("5 mm")))
SM.contour(SM.path([[40, 0], [44, 0]]), "20 mm")
SM.contour(SM.path(L(50)), "20 mm", (i) => i.bendRadiusOverride.setOverride(value("5 mm")))
return measure()
