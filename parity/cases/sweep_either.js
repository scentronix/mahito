// Round a closed path one of the distances can be 0: all the way round by either, and a part each way.
const go = (y, r, one, two) => {
  const s = sketch(), a = line(s, point(-5, y, 0), point(5, y, 0)), b = line(s, a.endSketchPoint, point(5, y + 10, 0)), c = line(s, b.endSketchPoint, point(-5, y + 10, 0))
  line(s, c.endSketchPoint, a.startSketchPoint)
  sweep(prof(facing((s, at) => circle(s, ...at(y, 0), r))), a, NEW, (input) => { input.distanceOne = value(one); input.distanceTwo = value(two) })
}
go(0, 0.3, "0", "1"); go(20, 0.4, "1", "0"); go(40, 0.5, "0", "0.3"); go(60, 0.6, "0.3", "0")
return measure()
