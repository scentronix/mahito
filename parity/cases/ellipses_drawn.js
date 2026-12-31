// Ellipses and arcs of them: where their axes and ends are, and what their dimensions change.
const s = sketch(), c = s.sketchCurves, k = s.geometricConstraints, d = s.sketchDimensions, P = (p) => [p.x, p.y], at = (p) => P(p.geometry)
const seen = [], tips = (l) => [at(l.startSketchPoint), at(l.endSketchPoint)]
const see = (e) => seen.push([at(e.centerSketchPoint), P(e.majorAxis), e.majorAxisRadius, e.minorAxisRadius, e.length, e.geometry.normal.z])
const e = c.sketchEllipses.add(point(2, 3, 0), point(5, 4, 0), point(1.8, 4.5, 0))
see(e); seen.push(tips(e.majorAxisLine), tips(e.minorAxisLine), s.isFullyConstrained)
const long = d.addEllipseMajorRadiusDimension(e, point(3, 6, 0)), short = d.addEllipseMinorRadiusDimension(e, point(3, 7, 0))
long.parameter.value = 4; short.parameter.value = 1.2; see(e); seen.push(tips(e.majorAxisLine), tips(e.minorAxisLine))
e.centerSketchPoint.isFixed = true; k.addHorizontal(e.majorAxisLine); see(e); seen.push(s.isFullyConstrained)
const tall = c.sketchEllipses.add(point(20, 0, 0), point(21, 0, 0), point(20, 3, 0)); see(tall)
const arcs = c.sketchEllipticalArcs, across = vector(0, 1, 0)
for (const a of [
  arcs.addByAngle(point(30, 0, 0), vector(3, 0, 0), across, 0.5, 1.2), arcs.addByAngle(point(40, 0, 0), vector(3, 0, 0), across, 0.5, -1.2),
  arcs.addByAngle(point(50, 0, 0), vector(3, 0, 0), vector(0, -1, 0), 0.5, 4), arcs.addByEndPoints(point(60, 0, 0), vector(3, 0, 0), across, point(60, 1, 0), point(63, 0, 0)),
]) { see(a); seen.push(tips(a)) }
return seen
