// Patches in lines that were not all drawn the same way round, by one of them and by profile. Of several it has no
// rule which one says what side is out.
const at = [[0, 0], [3, 0], [3, 2], [0, 2]]
const mixed = (x, y, turned) => {
  const s = sketch(), corners = at.map(([p, q]) => point(p + x, q + y, 0))
  return at.map((_, i) => {
    const next = (i + 1) % 4, [a, b] = turned.includes(i) ? [next, i] : [i, next], l = line(s, corners[a], corners[b])
    corners[a] = l.startSketchPoint; corners[b] = l.endSketchPoint
    return l
  })
}
for (const [i, turned] of [[1], [0], [0, 2], [1, 2, 3]].entries()) {
  SF.patch(mixed(4 * i, 0, turned)[0]); SF.patch(prof(mixed(4 * i, 3, turned)[0].parentSketch))
}
return SF.all()
