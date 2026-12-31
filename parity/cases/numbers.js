// Which numbers of dimensions mirrors, planes and patterns use up, and what those they show are called.
let x = 40
const last = () => Number(box(x += 2, 0, x + 1, 1, "10 mm").extentOne.distance.name.slice(1)), one = rod(5, 5, 1, "10 mm")
const mirrors = root.features.mirrorFeatures, rings = root.features.circularPatternFeatures, rows = root.features.rectangularPatternFeatures, planes = root.constructionPlanes
// The `hidden` ones are only in Fusion's list.
const took = (make, hidden = []) => {
  const from = last(), made = make(), own = design.allParameters.toArray().filter((p) => p.createdBy && p.createdBy.name === made.name)
  return [last() - from - 2, own.filter((p) => !hidden.includes(p.role)).map((p) => [Number(p.name.slice(1)) - from - 1, p.role])]
}
const row = (count) => () => {
  const i = rows.createInput(collection([one]), root.xConstructionAxis, value("2"), value(`${count * 50} mm`), F.PatternDistanceType.SpacingPatternDistanceType)
  if (count > 1) i.setDirectionTwo(root.yConstructionAxis, value(count), value(`${count * 50} mm`)); else if ("quantityTwo" in i) i.quantityTwo = value(count)
  return rows.add(i)
}
return [
  took(() => mirrors.add(mirrors.createInput(collection([one]), XZ))), took(() => mirrors.add(mirrors.createInput(collection([one.bodies.item(0)]), YZ))),
  took(() => { const i = planes.createInput(); i.setByOffset(XY, value("5 mm")); return planes.add(i) }, ["ExtraOffset"]),
  took(() => { const i = rings.createInput(collection([one]), root.zConstructionAxis); i.quantity = value("3"); return rings.add(i) }), took(row("2")), took(row("1"), ["CountV", "vSpaceDistance"]),
]
