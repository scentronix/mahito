// The swingarm: two arms that spread towards the wheel, each with its dropout, and a tube between them.
import * as L from "./lib.js"
const { NEW, JOIN, CUT, AT } = L

const define = (name, expression, unit, note) => design.userParameters.add(name, value(expression), unit, note)
define("armThickness", "20 mm", "mm", "Of an arm, side to side")
define("armChamfer", "10 mm", "mm", "Along the outer edges of an arm")

const [px] = AT.mainPivot, faceAt = L.spread.face
const [c, s] = [Math.cos(deg(L.spread.degrees)), Math.sin(deg(L.spread.degrees))]

// `side` is 1 for the right arm and -1 for the left one. Their components are turned with them, so that an
// arm is a plain extrusion there. What has to be square to the wheel is made to be so all the same.
const arm = (side, label) => {
  const part = L.part(`swingarm ${label}`)
  const seen = ([x, y]) => [(x - px) / c, y] // a place on the outer face, seen from the side
  // A place `z` mm from the middle of the bike, straight out from x, as the component's own x and z.
  const across = (x, z) => {
    const [u, w] = [x - px, side * (z - faceAt)]
    return [u * c + side * w * s, -side * u * s + w * c]
  }
  /** What has to be square to the wheel. */
  const square = (name, at, shape, operation, body) => L.pin(part, name, at, shape, operation, [body], across)

  // ---- The arm.
  const outline = L.sketchOn(part, part.xYConstructionPlane, "arm")
  const flow = (points, options) => L.flow(outline, points.map(seen), options)
  const top = flow([[85.8, -146.6], [154.3, -101.7], [202.7, -94.2], [280.9, -107.9], [541.6, -194.7]], { heading: 42.6, before: 18, after: 7.9 })
  const under = flow([[152, -285], [178.7, -264.6], [203.9, -242.4], [263.5, -231.4], [519.3, -268.3]], { heading: 14, before: 9, after: 8 })
  const opening = flow([[269.5, -152], [447.9, -208.9], [460.9, -212.1], [466.9, -229.1], [450.2, -235.2], [293.8, -206.6], [192.1, -210.2], [134.8, -191.7], [135.4, -181.2]])
  L.straight(outline, [], { from: top.last, to: under.last })
  // Round the bottom bracket, which it moves past.
  const [bx, by] = AT.bottomBracket, clear = 43
  const past = (angle) => seen([bx + clear * Math.cos(deg(angle)), by + clear * Math.sin(deg(angle))])
  const at = ([x, y]) => point(mm(x), mm(y), 0)
  const notch = outline.sketchCurves.sketchArcs.addByThreePoints(at(past(-20)), at(past(30)), at(past(80.6)))
  const [n1, n2] = [notch.startSketchPoint, notch.endSketchPoint].sort((a, b) => a.geometry.y - b.geometry.y)
  L.straight(outline, [], { from: under.first, to: n1 })
  L.straight(outline, [seen([70, -193.5])], { from: n2, to: top.first })
  const input = part.features.extrudeFeatures.createInput(L.largest(outline), NEW)
  input.setDistanceExtent(false, value(`${-side} * armThickness`))
  const plate = part.features.extrudeFeatures.add(input)
  plate.name = "arm"
  const body = plate.bodies.item(0)
  body.name = `arm ${label}`

  // Its outer edges are broken, those of the opening less than the others.
  const outer = (curves) => L.along(body, curves).filter((e) => Math.abs(e.pointOnEdge.z) < 1e-6)
  const { chamferFeatures: chamfers } = part.features
  for (const [name, curves, size] of [["outer edges", [...top.curves, ...under.curves], "armChamfer"], ["edges of the opening", opening.curves, "4 mm"]]) {
    const cut = chamfers.createInput2()
    cut.chamferEdgeSets.addEqualDistanceChamferEdgeSet(collection(outer(curves)), value(size), true)
    chamfers.add(cut).name = name
  }

  // ---- The housings of its bearings, and the socket of the tube to the other arm.
  square("main pivot", AT.mainPivot, L.tube(0, 24, 25.5, 49), JOIN, body)
  square("link pivot", AT.linkTop, L.tube(0, 17.5, 31, 54), JOIN, body)
  square("main pivot bearing", AT.mainPivot, [[0, 20], [12, 20], [12, 37], [17.5, 37], [17.5, 60], [0, 60]], CUT, body)
  square("link pivot bearing", AT.linkTop, [[0, 25], [8, 25], [8, 44], [13, 44], [13, 65], [0, 65]], CUT, body)
  square("cross tube socket", AT.crossTube, L.tube(0, 8.05, 25, 46), CUT, body)

  // ---- The dropout: a plate against the end of the arm, and a thicker foot for the axle.
  const right = side === 1
  const shape = [[549, -197.5],
    ...(right ? [[560, -192], [565, -182], [575, -182], [573, -198], [578.6, -213], [584.6, -228], [591, -230]] : [[553, -190], [560, -192], [572, -206], [581, -222]]),
    [586, -240], [586, -262], [560, -271.5], [541, -271.5], [525, -277.05]]
  const draw = (points) => (sketch) => L.polygon(sketch, points.map(seen))
  const drop = L.between(part, "dropout", draw(shape), side * -6, side * 4, NEW).bodies.item(0)
  drop.name = `dropout ${label}`
  L.between(part, "axle foot", draw([[538.6, -266], [538.6, -243], [545.6, -236], [581.6, -236], [588, -242], [591.6, -254.7], [586, -270], [577, -277.7], [549, -268]]), side * -6, side * 11, JOIN, [drop])
  if (right) {
    // Two eyes for the brake.
    for (const [name, at] of [["upper brake eye", AT.brakeUpper], ["lower brake eye", AT.brakeLower]]) {
      square(name, at, L.tube(0, 6.75, 71, 82), JOIN, drop)
      square(`${name} thread`, at, L.tube(0, 3, 60, 95), CUT, drop)
    }
  }
  // The foot is faced square to the wheel, inside for the hub and outside for the axle.
  const ground = part.xZConstructionPlane, up = Math.sign(ground.geometry.normal.y)
  for (const [name, from, to] of [["hub face", 50, 75], ["axle face", 82, 100]]) {
    L.between(part, name, (sketch) => L.polygon(sketch, [[536.5, from], [610, from], [610, to], [536.5, to]].map(([x, z]) => {
      const [u, w] = across(x, z), p = sketch.modelToSketchSpace(point(mm(u), 0, mm(w)))
      return [p.x * 10, p.y * 10]
    })), up * -290, up * -235, CUT, [drop], ground)
  }
  square("axle", AT.axle, L.tube(0, 6, 60, 100), CUT, drop)
  const [ax, ay] = AT.axle
  L.between(part, "pinch slot", draw([[ax, ay + 1.5], [ax + 45, ay - 12], [ax + 45, ay - 15], [ax, ay - 1.5]]), side * -20, side * 20, CUT, [drop])

  return { [label]: { arm: body.faces.count, dropout: drop.faces.count } }
}
const arms = [arm(1, "right"), arm(-1, "left")]

const brace = L.part("cross tube")
L.pin(brace, "cross tube", AT.crossTube, L.tube(6, 8, -46, 46), NEW).bodies.item(0).name = "cross tube"
return arms
