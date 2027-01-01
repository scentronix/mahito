// Surfaces round the z axis, each in a place of its own along it.
const Z = root.zConstructionAxis, V = [[2, 0], [2, 3]], can = [[0, 0], [2, 0], [2, 3], [0, 3]]; let up = 0
const turned = (at, angle, { both = false, closed = false } = {}) => {
  const s = sketch(XZ), m = (x, z) => { const p = s.modelToSketchSpace(point(x, 0, z + up)); return [p.x, p.y] }
  const lines = SF.lines(s, at.map((p) => m(...p)), closed); up += 5
  return SF.revolve(closed ? prof(s) : SF.open(lines[0]), Z, angle, both)
}
for (const angle of ["90 deg", "-90 deg", "360 deg"]) { turned(V, angle); turned([...V].reverse(), angle) }
turned(V, "90 deg", { both: true })
turned([[0, 0], [2, 0]], "360 deg"); turned([[1, 0], [2, 0]], "360 deg"); turned([[1, 0], [2, 0]], "90 deg")
turned([[0, 2], [1, 0]], "360 deg")
turned(can.slice(0, 3), "360 deg"); turned(can, "360 deg"); turned(can, "90 deg"); turned(can, "-90 deg")
for (const angle of ["90 deg", "-90 deg", "360 deg"]) turned([[1, 0], [2, 0], [2, 3], [1, 3]], angle, { closed: true })
for (const [from, mid, to, angle] of [[[0, 0], [1, 1], [0, 2], "360 deg"], [[3, 0], [4, 1], [3, 2], "180 deg"], [[3, 2], [4, 1], [3, 0], "-45 deg"]]) {
  const s = sketch(XZ), m = ([x, z]) => { const p = s.modelToSketchSpace(point(x, 0, z + up)); return [p.x, p.y] }
  const bow = SF.arc(s, m(from), m(mid), m(to)); up += 5; SF.revolve(SF.open(bow), Z, angle)
}
// The tip of a cone is an edge without length in Fusion.
return SF.all().map((b, i) => i === 10 ? { ...b, edges: null, vertices: null, free: null } : b)
