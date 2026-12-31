// Which way the circle runs where all of an end of one body is joined to all of an end of another, by which was first and which way each went.
const pin = (x, from, to, operation) => {
  const s = layer(from); circle(s, x, 0, 1); const e = root.features.extrudeFeatures, i = e.createInput(prof(s), operation)
  i.setOneSideExtent(F.DistanceExtentDefinition.create(value(`${(to - from) * 10} mm`)), F.ExtentDirections.PositiveExtentDirection, value("0 deg")); return e.add(i)
}
const cone = (from, to, x) => loft([circleAt(from, 1, x), circleAt(to, 0.5, x)], JOIN), nose = (from, to, x) => loft([circleAt(from, 0.5, x), circleAt(to, 1, x)], JOIN)
pin(0, 0, 1, NEW); cone(1, 3, 0); pin(5, 0, 1, NEW); nose(3, 1, 5) // on its end, from there and to there
pin(10, 0, 1, NEW); cone(0, -2, 10); pin(15, 0, 1, NEW); nose(-2, 0, 15) // on its start
pin(20, 1, 0, NEW); cone(1, 3, 20); pin(25, 1, 0, NEW); nose(3, 1, 25); pin(30, 1, 0, NEW); cone(0, -2, 30); pin(35, 1, 0, NEW); nose(-2, 0, 35)
return measure().sort((a, b) => a.centre[0] - b.centre[0])
