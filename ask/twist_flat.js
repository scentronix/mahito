// Run with parity/lib.js in front. A flat cut along a twisted bar: the section, integrated along the bar, gives
// 11.2875556055 for the first and Fusion 11.2870894. At each accuracy, how far the edges of the cut are off the
// exact ones, and what two halves of the bar measure.
const A = F.CalculationAccuracy, all = ["Low", "Medium", "High", "VeryHigh"].map((a) => A[`${a}CalculationAccuracy`])
const turn = Math.PI / 3 / 3, told = []
const look = (b, x) => {
  const sizes = all.map((a) => { const p = b.getPhysicalProperties(a), c = p.centerOfMass; return [p.volume, p.area, c.x, c.y, c.z] })
  const faces = b.faces.toArray().map((f) => [SURFACE[f.geometry.surfaceType], f.area, f.edges.count])
  const edges = b.edges.toArray().filter((e) => e.faces.toArray().some((f) => isPlane(f) && Math.abs(f.geometry.normal.x) > 0.9)).map((e) => {
    const v = e.evaluator, [, from, to] = v.getParameterExtents()
    const off = Array.from({ length: 21 }, (_, i) => {
      const p = v.getPointAtParameter(from + (to - from) * i / 20)[1], a = turn * p.z
      const u = p.x * Math.cos(a) + p.y * Math.sin(a), w = p.y * Math.cos(a) - p.x * Math.sin(a)
      return [p.x, p.y, p.z, p.x - x, Math.min(Math.abs(Math.abs(u) - 1), Math.abs(Math.abs(w) - 1))]
    })
    return { length: e.length, tolerance: e.tolerance ?? null, off }
  })
  told.push({ x, sizes, faces, edges })
}
for (const [i, x] of [0.9, 0.7, 0.3].entries()) {
  const bar = twist(rectAt(0, 1, 1), spindle(0, 0, 3), 60).bodies.item(0)
  const s = sketch(); rect(s, x, -3, 3, 3); extrude(prof(s), "30 mm", CUT)
  look(bar, x)
  if (i === 0) {
    const half = sketch(); rect(half, -3, -3, 3, 3); extrude(prof(half), "15 mm", CUT)
    look(bar, x)
  }
  root.features.removeFeatures.add(bar)
}
return told
