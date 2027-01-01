// What a plane, a line, a circle, a face and another surface cut surfaces to. All of them that are there take part.
const at = (plane, d) => { const input = root.constructionPlanes.createInput(); input.setByOffset(plane, value(d)); return root.constructionPlanes.add(input) }
const plate = (x, y, z = 0) => { const s = layer(z); rect(s, x, y, x + 4, y + 3); return SF.patch(prof(s)).bodies.item(0) }
plate(0, 0); SF.trim(circle(sketch(), 2, 1.5, 0.5), (c) => c.area < 1)
plate(5, 0); SF.trim(circle(sketch(), 7, 1.5, 0.5), (c) => c.area > 1 && c.area < 11.9 && c.x > 5)
plate(0, 5); plate(5, 5); SF.trim(line(sketch(), point(1, 6, 0), point(1, 7, 0)), (c) => c.x < 1 && c.y > 5)
plate(0, 10); SF.trim(SF.lines(sketch(), [[1, 9], [1, 11], [5, 11]])[0], (c) => c.x > 1 && c.y > 10 && c.area < 7)
SF.extrude(SF.open(circle(sketch(), 20, 0, 2)), "30 mm"); SF.trim(at(XY, "12 mm"), (c) => c.z > 1.2)
SF.extrude(SF.open(circle(sketch(), 30, 0, 2)), "30 mm"); SF.trim(at(YZ, "310 mm"), (c) => c.x > 31)
SF.extrude(SF.open(SF.lines(sketch(), [[40, 0], [44, 0], [44, 3]])[0]), "20 mm"); SF.trim(at(XY, "15 mm"), (c) => c.x > 39 && c.z > 1.5)
// By a surface that is too short, and the other way round.
const sheet = plate(50, 0), wall = SF.extrude(SF.open(line(layer(-1), point(51, 1, 0), point(51, 2, 0))), "20 mm").bodies.item(0)
SF.trim(wall, (c) => c.x > 50 && c.x < 51); SF.trim(sheet, (c) => c.x > 50.9 && c.x < 51.1 && c.z < 0)
// By a side of a solid, and in two pieces.
const block = (() => { const s = layer(-1); rect(s, 61, -1, 62, 4); return extrude(prof(s), "20 mm").bodies.item(0) })()
plate(60, 0); SF.trim(SF.near(block, [61, -1, 0])[0].faces.toArray().find((f) => Math.abs(f.centroid.x - 61) < 1e-6), (c) => c.x > 60 && c.x < 61)
plate(70, 0); SF.trim(SF.extrude(SF.open(SF.lines(layer(-1), [[71, -1], [71, 4], [72, 4], [72, -1]])[0]), "20 mm").bodies.item(0), (c) => c.x > 71 && c.x < 72 && Math.abs(c.z) < 1e-6)
return SF.all()
