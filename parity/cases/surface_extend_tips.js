// Sharp corners whose two edges both move out, and walls that meet, in either order and on either side.
const sheet = (x, y, at) => SF.sheet(at.map(([p, q]) => [p + x, q + y])), deg = Math.PI / 180
const tip = (x, y, angle, d) => {
  const c = Math.cos(angle * deg), s = Math.sin(angle * deg), b = sheet(x, y, [[0, 0], [5, 0], [5 * c, 5 * s]])
  SF.extend(SF.near(b, [x + 2.5, y, 0], [x + 2.5 * c, y + 2.5 * s, 0]), d)
}
for (const [i, [angle, d]] of [[30, "3 mm"], [40, "7 mm"], [50, "3 mm"], [60, "3 mm"], [20, "5 mm"]].entries()) tip(10 * i, 0, angle, d)
// A notch, where the two come towards each other.
for (const [x, open, d] of [[0, 1, "3 mm"], [10, 2, "3 mm"]]) {
  const b = sheet(x, 10, [[0, -3], [6, -3], [6, -open], [2, 0], [6, open], [6, 3], [0, 3]])
  SF.extend(SF.near(b, [x + 4, 10 - open / 2, 0], [x + 4, 10 + open / 2, 0]), d)
}
const R = [4, 1.5], T = [2, 3]
for (const [i, [edges, d]] of [[[T, R], "10 mm"], [[R, T], "-10 mm"], [[T, R], "-10 mm"]].entries()) {
  const b = sheet(10 * i, 20, [[0, 0], [4, 0], [4, 3], [0, 3]])
  SF.extend(SF.near(b, ...edges.map(([p, q]) => [p + 10 * i, q + 20, 0])), d, 2)
}
return SF.all()
