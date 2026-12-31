// From a face as from a profile, and joined to its body. Backwards, for which way the edges run.
const top = (f) => f.endFaces.item(0), under = (f) => f.startFaces.item(0)
loft([top(box(-2, -2, 2, 2, "10 mm")), rectAt(4, 1)], JOIN)
loft([top(rod(10, 0, 2, "10 mm")), circleAt(4, 1, 10)], JOIN)
loft([under(rod(20, 0, 2, "10 mm")), circleAt(-3, 1, 20), circleAt(-6, 1.5, 20)], NEW)
loft([top(box(28, -2, 32, 2, "10 mm")), under((() => { const s = layer(5); rect(s, 29, -1, 31, 1); return extrude(prof(s), "10 mm") })())], JOIN)
return measure()
