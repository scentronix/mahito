// Which body each face becomes when a whole body is taken apart: of outlines drawn from other corners and the other way.
const apart = (b) => root.features.unstitchFeatures.add(collection([b]))
const solid = (at) => { const s = sketch(); SF.lines(s, at, true); return extrude(prof(s), "10 mm").bodies.item(0) }
const five = (x) => [[x, 0], [x + 3, 0], [x + 4, 2], [x + 2, 4], [x, 3]]
apart(solid(five(0))); apart(solid(five(6).reverse())); apart(solid([...five(12).slice(2), ...five(12).slice(0, 2)]))
apart(solid([[18, 0], [21, 0], [18, 2]]))
// A rectangle from its upper right corner, and one with a round hole.
{ const s = sketch(); rect(s, 27, 2, 24, 0); apart(extrude(prof(s), "10 mm").bodies.item(0)) }
{ const s = sketch(); rect(s, 30, 0, 33, 3); circle(s, 31.5, 1.5, 0.5); apart(extrude(s.profiles.toArray().find((p) => p.profileLoops.count === 2), "10 mm").bodies.item(0)) }
// A ring of a quarter turn.
{
  const s = sketch(), list = root.features.revolveFeatures
  SF.lines(s, [[14, 6], [16, 6], [16, 8], [14, 8]], true)
  const axis = line(s, point(12, 6, 0), point(12, 8, 0)), input = list.createInput(prof(s), axis, NEW)
  input.setAngleExtent(false, value("90 deg")); apart(list.add(input).bodies.item(0))
}
return SF.all()
