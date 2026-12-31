// A revolve takes no round edge as its axis, for all of a turn or for a part. The round face beside it will do.
const pin = rod(0, 0, 1, "20 mm"), rim = pin.bodies.item(0).edges.toArray().find((e) => !isLine(e)), list = root.features.revolveFeatures
const about = (axis, angle, x) => {
  const s = sketch(XZ), at = (x, z) => { const p = s.modelToSketchSpace(point(x, 0, z)); return [p.x, p.y] }
  rect(s, ...at(x, 0), ...at(x + 1, 1))
  try { const i = list.createInput(prof(s), axis, NEW); i.setAngleExtent(false, value(angle)); return list.add(i).healthState } catch { return "refused" }
}
return [about(rim, "90 deg", 4), about(rim, "360 deg", 4), about(pin.sideFaces.item(0), "360 deg", 4), about(pin.sideFaces.item(0), "-90 deg", 7), measure()]
