// Which numbers of dimensions the planes and points of construction use up, and what those they show are called.
let x = 40
const last = () => Number(box(x += 2, 0, x + 1, 1, "10 mm").extentOne.distance.name.slice(1)), one = rod(5, 5, 1, "10 mm").bodies.item(0)
const side = one.faces.toArray().find((f) => !isPlane(f)), path = line(sketch(), point(0, 0, 0), point(3, 4, 0)), planes = root.constructionPlanes, points = root.constructionPoints
const took = (list, set) => {
  const from = last(), i = list.createInput(); set(i); const made = list.add(i)
  const own = design.allParameters.toArray().filter((p) => p.createdBy && p.createdBy.name === made.name)
  return [last() - from - 2, own.filter((p) => p.role !== "ExtraOffset").map((p) => [Number(p.name.slice(1)) - from - 1, p.role])]
}
return [
  took(planes, (i) => i.setByOffset(XY, value("5 mm"))), took(planes, (i) => i.setByAngle(root.xConstructionAxis, value("30 deg"), XY)), took(planes, (i) => i.setByTangent(side, value("30 deg"), XZ)),
  took(planes, (i) => i.setByDistanceOnPath(path, value(0.5))), took(planes, (i) => i.setByTwoPlanes(XY, XZ)), took(points, (i) => i.setByDistanceOnPath(path, value(0.25))),
]
