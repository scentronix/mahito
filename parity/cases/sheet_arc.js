// Contour flanges with an arc between two lines, that are found from the first of them. On the inside of the arc the
// radius is less than the arc's by the thickness.
const path = (x) => {
  const s = root.sketches.add(root.xYConstructionPlane), one = line(s, point(x, 0, 0), point(x + 3, 0, 0))
  const arc = s.sketchCurves.sketchArcs.addByCenterStartSweep(point(x + 3, 1, 0), one.endSketchPoint, Math.PI / 2)
  line(s, arc.endSketchPoint, point(x + 4, 4, 0))
  return one
}
SM.contour(path(0), "20 mm")
SM.contour(path(10), "20 mm", (i) => { i.orientation = F.FlangeOrientations.SideTwoFlangeOrientation })
return measure()
