// Where the profile is: in the middle of the path, past its end and before its start. The last
// path is drawn towards the profile.
const go = (y, r, x0, x1) => sweep(prof(facing((s, at) => circle(s, ...at(y, 0), r))), line(sketch(), point(x0, y, 0), point(x1, y, 0)))
go(0, 0.5, -1, 2); go(5, 0.6, 1, 4); go(10, 0.7, -4, -1); go(15, 0.8, 3, 0)
return measure()
