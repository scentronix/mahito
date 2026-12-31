// Between two sections: straight sides from each corner to the one that is nearest by angle, also where
// the second is drawn from another corner, and from a square to a quarter of a circle.
const from = (z, points) => { const s = layer(z), l = s.sketchCurves.sketchLines, first = l.addByTwoPoints(point(...points[0], 0), point(...points[1], 0)); let last = first; for (const p of points.slice(2)) last = l.addByTwoPoints(last.endSketchPoint, point(...p, 0)); l.addByTwoPoints(last.endSketchPoint, first.startSketchPoint); return prof(s) }
const turned = (x, a, by) => [0, 1, 2, 3].map((i) => { const t = by + (i + 0.5) * Math.PI / 2; return [x + a * Math.SQRT2 * Math.cos(t), a * Math.SQRT2 * Math.sin(t)] })
loft([rectAt(0, 2), rectAt(3, 1, 0.8, 0.5, 0.3)])
loft([circleAt(0, 2, 10), circleAt(3, 1, 10)]); loft([circleAt(0, 1.5, 20), circleAt(3, 1.5, 20)])
loft([rectAt(0, 2, 2, 30), from(3, turned(30, 2, Math.PI / 6))])
loft([rectAt(0, 2, 2, 40), circleAt(3, 1, 40)])
const start = turned(50, 1, 0); loft([rectAt(0, 2, 2, 50), from(3, [start[2], start[3], start[0], start[1]])])
return measure()
