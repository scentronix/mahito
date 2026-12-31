// The front frame: a plate with two openings, rounded until it is tubes, the bent tube behind them, and what
// it carries.
import * as L from "./lib.js"
const { NEW, JOIN, CUT, AT, lean } = L

const define = (name, expression, note) => design.userParameters.add(name, value(expression), "mm", note)
define("tube", "36 mm", "Thickness of the plate the frame is cut from")
define("tubeRound", "tube / 2", "Radius along the edges of the frame: half of it makes them tubes")
define("shell", "83 mm", "Width of the bottom bracket shell")

// The axes of the head tube and the seat tube: their top end, and the way down.
const slope = (degrees) => [-Math.sin(deg(degrees)), -Math.cos(deg(degrees))]
const head = { top: [-345.8, 263.5], way: slope(lean) }
const seat = { top: [193.3, 222.3], way: slope(16) }

// ---- The bottom bracket shell first, and the lugs under it that carry the rocker.
const shell = L.part("bottom bracket")
{
  const s = L.sketchOn(shell, shell.xYConstructionPlane, "shell")
  L.circle(s, AT.bottomBracket, 21)
  const body = L.both(shell, "shell", s.profiles.item(0), "shell", NEW).bodies.item(0)
  body.name = "bottom bracket shell"
  for (const [name, from, to] of [["lug right", 22, 31], ["lug left", -31, -22]]) {
    L.between(shell, name, (k) => L.link(k, [AT.bottomBracket, 15], [AT.rockerFront, 11]), from, to, JOIN)
  }
  const bore = L.sketchOn(shell, shell.xYConstructionPlane, "bores")
  L.circle(bore, AT.bottomBracket, 18)
  L.circle(bore, AT.rockerFront, 4)
  L.both(shell, "bores", collection(bore.profiles.toArray()), "100 mm", CUT)
}

// ---- The frame.
// Its component leans with the head tube, whose axis is then parallel to Y. `own` turns a place in the
// design into one in it.
const frame = L.part("frame")
const own = ([x, y]) => {
  const [c, s] = [Math.cos(deg(lean)), Math.sin(deg(lean))]
  return [x * c - y * s, x * s + y * c]
}
const flow = (sketch, points, { heading, ...rest } = {}) =>
  L.flow(sketch, points.map(own), { ...rest, ...(heading === undefined ? {} : { heading: heading + lean }) })

// One tube runs from the seat all the way down to the bottom bracket.
const { bottomBracket: [bx, by] } = AT
const seatEnd = [seat.top[0] + 21 * seat.way[0], seat.top[1] + 21 * seat.way[1]]
const course = L.course([seatEnd, [153, 81.6], [76.85, -25.5], [76.85, -185], [bx, by]], [120, 113, 150])
// It is a hair wider than the plate, which ends just past its middle, so that none of the plate shows there.
const tube = { radius: 18.1, inside: L.beside(course, 1), front: L.beside(course, -18) }

const outline = L.sketchOn(frame, frame.xYConstructionPlane, "outline")
const top = flow(outline, [[-318.8, 248.1], [-300, 243.55], [-43.3, 153.8], [65.4, 141.6], [152.6, 185.5], [164, 198]], { heading: -lean, before: 28, after: 60 })
const down = flow(outline, [[-339.2, 143.2], [-240.1, 106.2], [-183.3, 68.2], [-33.5, -91.3], [65.9, -246]], { heading: -lean, before: 32, after: 60 })
L.straight(outline, [[300, 245], [300, -300]].map(own), { from: top.last, to: down.last })
L.straight(outline, [], { from: down.first, to: top.first })
const body = L.both(frame, "plate", L.largest(outline), "tube", NEW).bodies.item(0)
body.name = "frame"
L.round(frame, "tubes outside", L.along(body, [top, down].flatMap((f) => f.curves)), "tubeRound")

// The openings are rounded in a plate of their own, which ends in the tube. Where the frame is narrower than
// two rounds, what the two plates have in common has a ridge along it, as the frame in the picture has.
const openings = L.sketchOn(frame, frame.xYConstructionPlane, "openings")
const front = flow(openings, [[-116, 149.7], [-76.6, 123.4], [-77.1, 97.4], [-123.3, 86.6], [-277.4, 170.5], [-274.9, 189.3], [-247.7, 194.1]])
// The one behind follows the front of the tube, from halfway round its upper bend.
const [upper1, upper2] = tube.front.slice(1, 3), [h1, h2] = course.slice(1, 3).map(([, , h]) => h)
const leaves = -119, inner = Math.hypot(upper2[0] - upper1[0], upper2[1] - upper1[1]) / 2 / Math.sin(deg(h1 - h2) / 2)
const right = (h) => [Math.sin(deg(h)), -Math.cos(deg(h))] // of a heading
const from = upper1.map((v, i) => v + inner * (right(h1)[i] - right(leaves)[i]))
const rear = flow(openings, [from, ...tube.front.slice(2, 5), [58.85, -115.15], [26.81, -126.16], [-48.34, -6.38], [-21.36, 80.63], [107, 117.2]], { heading: leaves, close: true })
const back = flow(openings, [[188.1, 200.4], ...tube.inside.slice(1, -1), [87.5, -243.1]], { heading: course[0][2] })
L.straight(openings, [[70, -258], [-450, -350], [-450, 350], [150, 350], [168.35, 206.07]].map(own), { from: back.last, to: back.first })
const around = L.both(frame, "openings", L.largest(openings), "tube", NEW).bodies.item(0)
L.round(frame, "tubes inside", L.along(around, [front, rear].flatMap((f) => f.curves)), "tubeRound")
const { combineFeatures } = frame.features
const common = combineFeatures.createInput(body, collection([around]))
common.operation = adsk.fusion.FeatureOperations.IntersectFeatureOperation
combineFeatures.add(common).name = "tubes"

// The tubes at its ends.
const axis = (part, name, shape, { top, way }, operation, bodies) => {
  const [at, along] = part.name === "frame" ? [own(top), own(way)] : [top, way]
  return L.turned(part, name, L.sketchOn(part, part.xYConstructionPlane, name), shape, at, along, operation, bodies)
}
const headAxis = (part, name, shape, operation, bodies) =>
  axis(part, name, shape, head, operation, bodies)
const seatAxis = (part, name, shape, operation, bodies) =>
  axis(part, name, shape, seat, operation, bodies)

// Beside the head tube the plate widens in a straight line until it is just inside the tube, whose radius is 24.5.
const [axisX, topY] = own(head.top), wall = design.userParameters.itemByName("tube").value * 5, start = 24, radius = 24.4
const touch = Math.atan2(wall, start) + Math.acos(radius / Math.hypot(wall, start))
const cheek = [[start, wall], [radius * Math.cos(touch), radius * Math.sin(touch)]]
const ground = frame.xZConstructionPlane, up = Math.sign(ground.geometry.normal.y)
const level = (y) => up * y
const [upper, lower] = [own([-318.8, 248.1])[1], own([-339.2, 143.2])[1]]
const flare = L.between(frame, "flare", (s) => L.polygon(s, [...cheek, ...cheek.map(([x, z]) => [x, -z]).reverse()].map(([x, z]) => [axisX + x, z])),
  level(lower), level(upper), NEW, undefined, ground).bodies.item(0)
const ends = flare.edges.toArray().filter((e) => {
  const [a, b] = [e.startVertex.geometry, e.endVertex.geometry]
  return Math.abs(a.y - b.y) < 1e-6 && Math.abs(a.x - b.x) > 1e-3
})
L.round(frame, "flare ends", ends, "tubeRound")
combineFeatures.add(combineFeatures.createInput(body, collection([flare]))).name = "flare to frame"

headAxis(frame, "head tube", L.tube(0, 24.5, 14, 120), JOIN, [body])
const pipe = L.bent(frame, "seat tube", course.map(([x, y, h]) => [...own([x, y]), h + lean]), tube.radius)
pipe.name = "seat tube"
combineFeatures.add(combineFeatures.createInput(body, collection([pipe]))).name = "seat tube to frame"

// What the main pivot and the bottom bracket shell sit in.
for (const [name, at, radius, width] of [["main pivot", AT.mainPivot, 21, "50 mm"], ["bottom bracket sleeve", AT.bottomBracket, 24, "40 mm"]]) {
  const s = L.sketchOn(frame, frame.xYConstructionPlane, name)
  L.circle(s, own(at), radius)
  L.both(frame, name, s.profiles.item(0), width, JOIN, [body])
}

// The inner rings of the main pivot's bearings rest on a collar at each side.
{
  const s = L.sketchOn(frame, frame.xYConstructionPlane, "bearing collars")
  L.circle(s, own(AT.mainPivot), 11.5)
  L.both(frame, "bearing collars", s.profiles.item(0), "74 mm", JOIN, [body])
}

// The mount of the shock grows out of the tube: a boss that flares into the web between them.
{
  const [face, rim, foot] = [24.5, 12, 15.5], flare = 8, bulge = flare * (1 - Math.SQRT1_2)
  const half = [[rim, face], [rim, foot + flare], [rim + flare, foot, rim + bulge, foot + bulge], [50, foot]]
  const mirrored = [[50, -foot], [rim + flare, -foot], [rim, -foot - flare, rim + bulge, -foot - bulge], [rim, -face]]
  const mount = L.pin(frame, "shock mount", own(AT.shockTop), [[0, face], ...half, ...mirrored, [0, -face]], NEW).bodies.item(0)
  // The web runs from round the boss to the middle of the tube, `high` to each side.
  const web = L.sketchOn(frame, frame.xYConstructionPlane, "shock mount")
  const [x, y] = AT.shockTop, [wide, high, back] = [14, 18.8, course[4][0] - x]
  const angle = Math.atan2(high, back) - Math.acos(wide / Math.hypot(high, back))
  const put = ([u, v]) => { const [a, b] = own([x + u, y + v]); return point(mm(a), mm(b), 0) }
  const round = [wide * Math.cos(angle), wide * Math.sin(angle)]
  const nose = web.sketchCurves.sketchArcs.addByThreePoints(put([round[0], -round[1]]), put([wide, 0]), put(round))
  const [low, top] = [nose.startSketchPoint, nose.endSketchPoint].sort((a, b) => a.geometry.y - b.geometry.y)
  L.straight(web, [[x + back, y + high], [x + back, y - high]].map(own), { from: top, to: low })
  const around = L.both(frame, "shock mount web", L.largest(web), "60 mm", NEW).bodies.item(0)
  const shared = combineFeatures.createInput(mount, collection([around]))
  shared.operation = adsk.fusion.FeatureOperations.IntersectFeatureOperation
  combineFeatures.add(shared).name = "shock mount"
  combineFeatures.add(combineFeatures.createInput(body, collection([mount]))).name = "shock mount to frame"
}

// The gap in it for the eye of the shock, open the way the shock leaves, and a seat for each end of its bolt.
const gap = L.sketchOn(frame, frame.xYConstructionPlane, "shock gap")
const [sx, sy] = AT.shockTop, [ex, ey] = AT.shockBottom, reach = 60 / Math.hypot(ex - sx, ey - sy)
L.link(gap, [own(AT.shockTop), 13.5], [own([sx + (ex - sx) * reach, sy + (ey - sy) * reach]), 13.5])
L.both(frame, "shock gap", gap.profiles.item(0), "20 mm", CUT, [body])
for (const [name, from, to] of [["bolt seat right", 21.5, 40], ["bolt seat left", -40, -21.5]]) {
  L.between(frame, name, (k) => L.circle(k, own(AT.shockTop), 9), from, to, CUT, [body])
}

const bores = L.sketchOn(frame, frame.xYConstructionPlane, "bores")
L.circle(bores, own(AT.mainPivot), 8.5)
L.circle(bores, own(AT.shockTop), 4)
L.circle(bores, own(AT.bottomBracket), 21)
L.both(frame, "bores", collection(bores.profiles.toArray()), "100 mm", CUT, [body])

// ---- The metal the head tube and the seat tube are lined with, and the room for it.
const lining = {
  head: [[21, 0], [25.5, 0], [25.5, 14], [22.5, 14], [22.5, 120], [25.5, 120], [25.5, 129], [21, 129]],
  seat: [[14.5, 0], [18, 0], [18, 21], [15.5, 21], [15.5, 110], [14.5, 110]],
}
const glue = 0.05
const solid = (shape) => [[0, shape[0][1]], ...shape.slice(1, -1).map(([r, t]) => [r + glue, t]), [0, shape.at(-1)[1]]]
headAxis(frame, "head tube bore", solid(lining.head), CUT, [body])
seatAxis(frame, "seat tube bore", solid(lining.seat), CUT, [body])
const linings = L.part("tube linings")
headAxis(linings, "head tube lining", lining.head, NEW).bodies.item(0).name = "head tube lining"
seatAxis(linings, "seat tube lining", lining.seat, NEW).bodies.item(0).name = "seat tube lining"

return { frame: { faces: body.faces.count, volume: body.volume } }
