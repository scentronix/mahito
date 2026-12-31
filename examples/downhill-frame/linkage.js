// The linkage between the swingarm and the shock, and the bearings, axles and bolts it all turns on.
import * as L from "./lib.js"
const { NEW, JOIN, CUT, AT } = L
const { rockerFront, rockerMiddle, linkTop, shockTop, shockBottom, mainPivot } = AT

// ---- The rocker: a plate on each side of the shock's eye, joined by two tubes.
const rocker = L.part("rocker")
{
  const start = L.sketchOn(rocker, rocker.xYConstructionPlane, "tubes")
  L.circle(start, rockerFront, 10)
  const body = L.both(rocker, "front tube", start.profiles.item(0), "42 mm", NEW).bodies.item(0)
  body.name = "rocker"
  for (const [name, from, to] of [["right", 11, 21], ["left", -21, -11]]) {
    L.between(rocker, `front half ${name}`, (s) => L.link(s, [rockerFront, 12], [rockerMiddle, 20]), from, to, JOIN, [body])
    L.between(rocker, `rear half ${name}`, (s) => L.link(s, [rockerMiddle, 20], [shockBottom, 13]), from, to, JOIN, [body])
  }
  L.pin(rocker, "middle tube", rockerMiddle, L.tube(0, 13, -12, 12), JOIN, [body])
  L.pin(rocker, "right boss", shockBottom, L.tube(0, 11, 20, 31), JOIN, [body])
  L.pin(rocker, "left boss", shockBottom, L.tube(0, 11, -31, -20), JOIN, [body])
  const bores = L.sketchOn(rocker, rocker.xYConstructionPlane, "bores")
  L.circle(bores, rockerFront, 4)
  L.circle(bores, rockerMiddle, 8)
  L.circle(bores, shockBottom, 5)
  L.both(rocker, "bores", collection(bores.profiles.toArray()), "100 mm", CUT, [body])
}

// ---- The links that hang it on the swingarm. The bearings up there rest on their collars.
for (const [name, side] of [["link right", 1], ["link left", -1]]) {
  const part = L.part(name)
  const body = L.between(part, "link", (s) => L.link(s, [linkTop, 15], [rockerMiddle, 18]), side * 22, side * 30, NEW).bodies.item(0)
  body.name = name
  L.pin(part, "collar", linkTop, L.tube(0, 7.5, side * 29, side * 44), JOIN, [body])
  const bores = L.sketchOn(part, part.xYConstructionPlane, "bores")
  L.circle(bores, linkTop, 5)
  L.circle(bores, rockerMiddle, 8)
  L.both(part, "bores", collection(bores.profiles.toArray()), "120 mm", CUT, [body])
}

// ---- Bearings, by their catalogue sizes: bore, outside, width.
for (const [name, bore, outside, width] of [["bearing 6003", 17, 35, 10], ["bearing 6000", 10, 26, 8]]) {
  L.pin(L.part(name), name, [0, 0], L.tube(bore / 2, outside / 2, -width / 2, width / 2), NEW).bodies.item(0).name = name
}

// ---- Axles and bolts, each with a head at both ends and a socket for the key.
const bolt = (name, at, radius, half, head, height, socket) => {
  const [end, deep] = [half + height, height - 1]
  const outline = [[0, -end + deep], [socket, -end + deep], [socket, -end], [head, -end], [head, -half], [radius, -half],
    [radius, half], [head, half], [head, end], [socket, end], [socket, end - deep], [0, end - deep]]
  L.pin(L.part(name), name, at, outline, NEW).bodies.item(0).name = name
}
bolt("shock bolt top", shockTop, 4, 21.5, 9, 4, 3.5)
bolt("shock bolt bottom", shockBottom, 5, 31, 8, 5, 3)
bolt("rocker bolt front", rockerFront, 4, 31, 7.5, 5, 3)
bolt("rocker axle", rockerMiddle, 8, 30.5, 15, 6.5, 4)
bolt("link axle", linkTop, 5, 52, 8, 4, 3)
// The axle of the main pivot goes in from the right, and a cap closes it on the left.
L.pin(L.part("main pivot axle"), "axle", mainPivot, [[0, -47], [8.5, -47], [8.5, 47], [13, 47], [13, 51], [4, 51], [4, 48], [0, 48]], NEW).bodies.item(0).name = "main pivot axle"
L.pin(L.part("main pivot cap"), "cap", mainPivot, [[0, -48], [4, -48], [4, -51], [13, -51], [13, -47], [0, -47]], NEW).bodies.item(0).name = "main pivot cap"
return { bodies: ma.inspect({ what: ["bodies"] }).bodies.count }
