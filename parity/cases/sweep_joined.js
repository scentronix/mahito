// A joint on one line or one circle is none: a round and a square bar along each.
const round = (y, r) => prof(facing((s, at) => circle(s, ...at(y, 0), r))), bar = (y, h) => prof(facing((s, at) => rect(s, ...at(y - h, -h), ...at(y + h, h))))
const lines = (y) => { const s = sketch(), a = line(s, point(0, y, 0), point(2, y, 0)); line(s, a.endSketchPoint, point(5, y, 0)); return a }
const arcs = (y) => { const s = sketch(), a = turning(s, point(0, y + 2, 0), point(0, y, 0), 0.7); turning(s, point(0, y + 2, 0), a.endSketchPoint, 1.1); return a }
sweep(round(0, 0.3), lines(0)); sweep(bar(10, 0.35), lines(10)); sweep(round(20, 0.4), arcs(20)); sweep(bar(30, 0.45), arcs(30))
// It ends past where the joint was.
sweep(round(40, 0.55), arcs(40), NEW, (input) => { input.distanceOne = value("0.5") })
return measure()
