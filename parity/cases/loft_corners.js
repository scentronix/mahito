// Directions where some corners of a loft have further to go than others, or are not all alike: an L, squares beside each other, trapeziums and four corners anywhere.
const poly = (z, x, points) => { const s = layer(z), at = points.map(([a, b]) => point(x + a, b, 0)), lines = at.slice(1).map((p, i) => line(s, at[i], p)); line(s, lines.at(-1).endSketchPoint, lines[0].startSketchPoint); return prof(s) }
const sized = (points) => (z, x, k) => poly(z, x, points.map((p) => p.map((v) => v * k)))
const ell = sized([[-2, -2], [2, -2], [2, 0], [0, 0], [0, 2], [-2, 2]]), trapezium = sized([[-2, -1], [2, -1], [1, 1], [-1, 1]])
const way = (i, angle, weight = "1") => (input, made) => made.at(i).setDirectionEndCondition(value(angle), value(weight))
const both = (one, two) => (input, made) => { way(0, one)(input, made); way(-1, two)(input, made) }
const pair = (x) => [ell(0, x, 1), ell(3, x, 0.5)], aside = (x) => [rectAt(0, 2, 2, x), rectAt(4, 1, 1, x + 1.5)]
loft(pair(0), NEW, way(0, "30 deg")); loft(pair(10), NEW, way(-1, "30 deg", "2")); loft(pair(20), NEW, both("30 deg", "30 deg"))
loft(aside(30), NEW, way(0, "0 deg")); loft(aside(40), NEW, way(0, "90 deg")); loft(aside(50), NEW, both("60 deg", "60 deg"))
loft([rectAt(0, 1, 1, 60), rectAt(2, 1, 1, 60.5), rectAt(5, 1.5, 1.5, 62)], NEW, way(0, "60 deg")); loft([rectAt(0, 2, 1, 70), rectAt(2, 1, 1, 70), rectAt(5, 1, 2, 70)], NEW, way(0, "60 deg"))
loft([trapezium(0, 80, 1), trapezium(3, 80, 0.5)], NEW, way(0, "60 deg")); loft([trapezium(0, 90, 1), trapezium(3, 90, 0.5)], NEW, way(-1, "30 deg"))
loft([poly(0, 100, [[-2, -1], [2, -2], [1, 1.5], [-1, 2]]), poly(4, 100, [[-0.5, -1], [2, -0.5], [1.5, 1], [0, 0.5]])], NEW, way(0, "45 deg"))
return measure().sort((a, b) => a.centre[0] - b.centre[0])
