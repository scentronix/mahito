// The parts of the frame and where they are. Run the scripts in this order in an empty document:
// parts.js, frame.js, swingarm.js, linkage.js, shock.js. Then view.js takes a picture.
import * as L from "./lib.js"

const place = () => adsk.core.Matrix3D.create()
const leaning = place()
leaning.setToRotation(deg(-L.lean), vector(0, 0, 1), point(0, 0, 0))
// Each arm's component is turned with it, so that an arm is a plain extrusion in there.
const turnedOut = (side) => {
  const [c, s] = [Math.cos(deg(L.spread.degrees)), Math.sin(deg(L.spread.degrees))], to = place()
  to.setWithCoordinateSystem(point(mm(L.AT.mainPivot[0]), 0, mm(side * L.spread.face)), vector(c, 0, side * s), vector(0, 1, 0), vector(-side * s, 0, c))
  return to
}
const across = ([x, y], z) => {
  const to = place()
  to.translation = vector(mm(x), mm(y), mm(z))
  return to
}
const { mainPivot, linkTop } = L.AT

// Mahito's pictures give the bodies their colours in this order.
const parts = [
  ["bottom bracket"], ["frame", leaning], ["link right"], ["rocker"], ["cross tube"], ["shock"], ["swingarm right", turnedOut(1)],
  ["rocker bolt front"], ["link left"], ["main pivot axle"], ["link axle"], ["shock bolt top"], ["rocker axle"], ["swingarm left", turnedOut(-1)],
  ["shock bolt bottom"], ["bearing 6003", across(mainPivot, 42), across(mainPivot, -42)], ["bearing 6000", across(linkTop, 48), across(linkTop, -48)],
  ["main pivot cap"], ["tube linings"],
]
for (const [name, first = place(), second] of parts) {
  const occurrence = root.occurrences.addNewComponent(first)
  occurrence.component.name = name
  if (second !== undefined) root.occurrences.addExistingComponent(occurrence.component, second)
}
root.occurrences.toArray().find((o) => o.component.name === "frame").isGroundToParent = true
return { parts: root.occurrences.count }
