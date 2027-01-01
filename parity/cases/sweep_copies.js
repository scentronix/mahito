// Which way the round edges go at the ends of a sweep and of its copies: the feature in a row, round an axis and in a mirror, and then its body.
const single = (input) => { if ("quantityTwo" in input) input.quantityTwo = value("1"); return input } // Fusion would make three rows.
const P = F.PatternDistanceType.SpacingPatternDistanceType
const copies = (made, far) => {
  const rounds = root.features.circularPatternFeatures, rows = root.features.rectangularPatternFeatures, mirrors = root.features.mirrorFeatures
  const round = rounds.createInput(collection([made]), root.zConstructionAxis)
  round.quantity = value("3"); round.totalAngle = value("360 deg"); rounds.add(round)
  rows.add(single(rows.createInput(collection([made]), root.zConstructionAxis, value("2"), value(far), P)))
  mirrors.add(mirrors.createInput(collection([made]), XZ))
}
const bent = (y) => {
  const s = sketch(), a = turning(s, point(1, y, 0), point(2.4, y - 0.3, 0), 0.5), b = turning(s, point(1, y, 0), point(1.8, y - 0.2, 0), 0.6)
  line(s, a.startSketchPoint, b.startSketchPoint); line(s, a.endSketchPoint, b.endSketchPoint)
  return sweep(prof(s), line(sketch(XZ), point(1, 0, 0), point(1, -2, 0)))
}
copies(bent(3), "50 mm")
copies(bent(6).bodies.item(0), "60 mm")
return measure()
