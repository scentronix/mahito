// Lofts through outlines with a side in two pieces, at one end, at both and in the middle, and through circles in pieces.
const outline = (z, x, a, ...more) => {
  const s = layer(z), at = [[x - a, -a], ...more.map((q) => [x + q, -a]), [x + a, -a], [x + a, a], [x - a, a]].map(([u, v]) => s.sketchPoints.add(point(u, v, 0)))
  at.forEach((p, i) => line(s, p, at[(i + 1) % at.length]))
  return prof(s)
}
const pieces = (z, x, r, ...starts) => {
  const s = layer(z), at = starts.map((a) => s.sketchPoints.add(point(x + r * Math.cos(a), r * Math.sin(a), 0)))
  at.forEach((p, i) => { const a = starts[i], b = starts[i + 1] ?? starts[0] + 2 * Math.PI, half = (a + b) / 2; s.sketchCurves.sketchArcs.addByThreePoints(p, point(x + r * Math.cos(half), r * Math.sin(half), 0), at[(i + 1) % at.length]) })
  return prof(s)
}
loft([outline(0, 0, 2, 1), outline(3, 0, 1, -0.5)]); loft([outline(0, 10, 2, 0), outline(3, 10, 1)]); loft([outline(0, 20, 2, 0), outline(3, 20, 1), outline(5, 20, 1.5, 0)])
loft([pieces(0, 30, 1, 0, Math.PI), pieces(3, 30, 2, 0.7, 0.7 + Math.PI)]); loft([pieces(0, 40, 1, 0, 2, 4), outline(3, 40, 2, 0)])
return measure()
