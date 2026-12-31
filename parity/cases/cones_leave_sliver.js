// What two cones side by side have in common. They cross at so small an angle that the facets leave a
// sliver below the lower end, which the box is not to hold.
const cone = (z, x, y, r, top, h, op) => {
  const i = root.constructionPlanes.createInput(); i.setByOffset(XY, value(z)); const s = sketch(root.constructionPlanes.add(i))
  const p = [[x, y], [x, y + h], [x + top, y + h], [x + r, y]].map(([x, y]) => point(x, y, 0)), axis = p.map((q, i) => line(s, q, p[(i + 1) % 4]))[0]
  const input = root.features.revolveFeatures.createInput(prof(s), axis, op); input.setAngleExtent(false, value("360 deg")); root.features.revolveFeatures.add(input)
}
cone(0, 0, -5, 3.5, 1.1, 6, NEW)
cone(0.3, 0.6, -4, 2.5, 1.5, 4, INTERSECT)
return measure()
