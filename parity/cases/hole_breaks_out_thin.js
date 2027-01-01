// A hole that comes out of both sides of a turned block by 5 µm, which leaves two bodies.
const s = sketch(), c = Math.cos(0.02), n = Math.sin(0.02)
const p = [[-1.9995, -3], [1.9995, -3], [1.9995, 3], [-1.9995, 3]].map(([x, y]) => point(x * c - y * n, x * n + y * c, 0))
p.forEach((q, i) => line(s, q, p[(i + 1) % 4])); extrude(prof(s), 1)
rod(0, 0, 2, 1, CUT)
return measure().sort((a, b) => a.centre[1] - b.centre[1])
