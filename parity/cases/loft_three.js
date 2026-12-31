// Through three sections and more the sides go as a parabola through each three, by how far apart they are.
loft([rectAt(0, 2), rectAt(3, 1), rectAt(6, 1.5)])
loft([circleAt(0, 2, 10), circleAt(1, 1, 10), circleAt(6, 1.5, 10)])
loft([rectAt(0, 2, 1, 20), rectAt(3, 1, 0.8, 21, 0.5), rectAt(6, 1.5, 0.3, 20.5)])
loft([circleAt(0, 2, 30), circleAt(3, 1, 31), circleAt(6, 1.5, 30, 1)])
loft([rectAt(0, 2, 2, 40), rectAt(2, 1, 1, 40), rectAt(4, 1.5, 1.5, 40), rectAt(7, 1, 1, 40)])
return measure()
