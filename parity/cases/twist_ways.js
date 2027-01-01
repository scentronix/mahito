// The whole angle over what is swept, and over each side of a profile in the middle; over two lines together; from
// the profile where the path begins past it; and to a tenth of a degree.
const part = (one, two) => (input) => { input.distanceOne = value(`${one}`); if (two) input.distanceTwo = value(`${two}`) }
twist(rectAt(0, 0.5, 0.5, 1), upright(0, 0, 3), 90, NEW, part(0.5))
twist(rectAt(1, 0.5, 0.4, 11), upright(10, 0, 4), 80)
twist(rectAt(1, 0.5, 0.45, 21), upright(20, 0, 4), 80, NEW, part(0.5, 0.25))
twist(rectAt(0, 0.5, 0.35, 31), upright(30, 0, 1, 3), 60)
twist(rectAt(0, 0.5, 0.3, 41), upright(40, 1, 4), 70)
twist(rectAt(0, 0.5, 0.25, 51), upright(50, 0, 3), 12.35)
twist(rectAt(0, 0.5, 0.2, 61), upright(60, 0, 3), 0.04)
twist(rectAt(0, 0.5, 0.15, 71), upright(70, 0, 3), 50, NEW, (input) => { input.orientation = F.SweepOrientationTypes.ParallelOrientationType })
return measure()
