// An arc between the lines of a contour and a teardrop hem, rolled out, bent again, with a rolled hem all bends at once,
// and after a later change.
const { unfoldFeatures: unfolds, refoldFeatures: refolds } = root.features, out = {}
const largest = (b) => b.faces.toArray().filter(isPlane).sort((p, q) => q.area - p.area)[0]
const unfold = (b, all) => {
  const input = unfolds.createInput(largest(b)); if (all) input.isUnfoldAllBends = true; else input.bendFaces = b.getBendFaces()[1]
  return unfolds.add(input)
}
const refold = (u) => refolds.add(refolds.createInput(u))
SM.base([20, 0, 26, 4]); SM.hem("Teardrop", SM.at(26, 2, 0.25), "2 mm", "14 mm", "1 mm")
const s = sketch(), first = line(s, point(0, 0, 0), point(4, 0, 0)), turn = turning(s, point(4, 1, 0), first.endSketchPoint, Math.PI / 3)
const { x, y } = turn.endSketchPoint.geometry
line(s, turn.endSketchPoint, point(x + 2 * Math.cos(Math.PI / 3), y + 2 * Math.sin(Math.PI / 3), 0)); SM.contour(first, "20 mm")
const parts = root.bRepBodies.toArray(), told = () => parts.map((b) => measureBody(b))
out.open = parts.map((b) => { const rolled = unfold(b), told = measureBody(b); refold(rolled); return told }) // one at a time: Fusion refuses a second one
design.computeAll(); out.folded = told() // Fusion leaves a part whose outer faces were listed on its other side until then.
SM.base([40, 0, 46, 4]); SM.hem("Rolled", SM.at(46, 2, 0.25), "2 mm", "270 deg"); parts.push(root.bRepBodies.item(2))
for (const b of parts) refold(unfold(b, true))
design.computeAll(); out.all = told()
SM.rule().kFactor = 0.3; SM.rule().thickness.expression = "2 mm"; out.later = told()
return out
