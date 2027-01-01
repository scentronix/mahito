// What other features do to surfaces: holes cut through them, edges between two faces made round or flat.
const ell = (x, y) => SF.extrude(SF.open(SF.lines(sketch(), [[x, y], [x + 4, y], [x + 4, y + 3]])[0]), "20 mm").bodies.item(0)
const plate = (x, y) => SF.sheet([[x, y], [x + 4, y], [x + 4, y + 3], [x, y + 3]])
const through = (x, y, draw, z, depth) => { const s = layer(z); draw(s); extrude(prof(s), depth, CUT) }
plate(0, 0); through(0, 0, (s) => circle(s, 2, 1.5, 0.5), 1, "-20 mm")
plate(6, 0); through(0, 0, (s) => rect(s, 9, 1, 12, 2), 1, "-20 mm")
ell(12, 0); through(0, 0, (s) => rect(s, 14, -1, 17, 1), 1, "10 mm")
SF.extrude(SF.open(circle(sketch(), 22, 1, 2)), "30 mm"); through(0, 0, (s) => rect(s, 22, -2, 25, 4), 1, "10 mm")
// Cut in two.
plate(28, 0); through(0, 0, (s) => rect(s, 29, -1, 30, 4), 1, "-20 mm")
for (const [x, make] of [[0, (e) => fillet([e], "5 mm")], [6, (e) => chamfer([e], "5 mm")]]) make(SF.near(ell(x, 6), [x + 4, 6, 1])[0])
return SF.all()
