// A part of a closed path: one way from the profile, both ways, all the way round,
// too far for both ways, and only backwards.
const go = (y, r, along, one, two) => sweep(prof(facing((s, at) => circle(s, ...at(y, 0), r))), along, NEW, (input) => {
  input.distanceOne = value(one); if (two) input.distanceTwo = value(two)
})
const square = (y) => {
  const s = sketch(), a = line(s, point(-5, y, 0), point(5, y, 0)), b = line(s, a.endSketchPoint, point(5, y + 10, 0)), c = line(s, b.endSketchPoint, point(-5, y + 10, 0))
  line(s, c.endSketchPoint, a.startSketchPoint)
  return a
}
go(0, 0.3, square(0), "0.5"); go(20, 0.4, square(20), "0.25", "0.25")
go(40, 0.5, circle(sketch(), 0, 43, 3), "0.4")
go(60, 0.35, square(60), "0.7", "0.3"); go(80, 0.25, square(80), "0.6", "0.6"); go(100, 0.2, square(100), "0", "0.5")
return measure()
