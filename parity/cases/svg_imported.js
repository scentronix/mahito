// What an SVG file becomes in a sketch: each curve, the areas between them, and bodies from two of those.
const s = sketch(), P = (p) => [p.x, p.y], kind = (c) => CURVE[c.geometry.curveType]
s.importSVG("plate.svg", 1, 2, 1.5)
const curves = s.sketchCurves.toArray().map((c) => [c.length, ...(kind(c) === "NurbsCurve3D" ? [...c.geometry.controlPoints].map(P)
  : kind(c) === "Line3D" ? [P(c.startSketchPoint.geometry), P(c.endSketchPoint.geometry)] : [P(c.centerSketchPoint.geometry), c.geometry.normal.z])])
const exactly = (p) => p.areaProperties(F.CalculationAccuracy.VeryHighCalculationAccuracy).area
const profiles = s.profiles.toArray().sort((a, b) => exactly(b) - exactly(a)), areas = profiles.map(exactly)
extrude(profiles[0], 1); extrude(profiles[2], 2) // the plate, and what is turned and scaled
return [measure(), areas, curves, s.sketchPoints.count]
