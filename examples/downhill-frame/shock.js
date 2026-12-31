// The shock. Its spring is drawn as rings on a sleeve: Mahito's modeller has no helix.
import * as L from "./lib.js"
const { NEW, JOIN, CUT, AT } = L
const shock = L.part("shock")
const [x, y] = AT.shockTop, [u, v] = AT.shockBottom
const way = [u - x, v - y], length = Math.hypot(...way) // from eye to eye

const sketch = (name) => L.sketchOn(shock, shock.xYConstructionPlane, name)
const damper = L.turned(shock, "damper", sketch("damper"),
  [[0, 3], [9.5, 3], [9.5, 20], [17, 20], [17, 34], [27, 34], [27, 40], [17, 40], [17, 110], [6.5, 110],
    [6.5, length - 42], [27, length - 42], [27, length - 36], [10.5, length - 36], [10.5, length - 3], [0, length - 3]],
  AT.shockTop, way, NEW).bodies.item(0)
damper.name = "damper"
const eyes = sketch("eyes")
L.circle(eyes, AT.shockTop, 11)
L.circle(eyes, AT.shockBottom, 11)
L.both(shock, "eyes", collection(eyes.profiles.toArray()), "19 mm", JOIN, [damper])
const bores = sketch("bores")
L.circle(bores, AT.shockTop, 4.05)
L.circle(bores, AT.shockBottom, 5.05)
L.both(shock, "bores", collection(bores.profiles.toArray()), "40 mm", CUT, [damper])

const [from, to] = [40, length - 42], [mean, wire, turns] = [22.6, 4.4, 9]
const spring = L.turned(shock, "spring sleeve", sketch("spring sleeve"), L.tube(17.2, 18.8, from, to), AT.shockTop, way, NEW).bodies.item(0)
spring.name = "spring"
const coils = sketch("coils")
const at = (r, t) => [x + (t * way[0] - r * way[1]) / length, y + (t * way[1] + r * way[0]) / length]
const [axis] = L.straight(coils, [at(0, from), at(0, to)])
axis.isConstruction = true
for (let i = 0; i < turns; i++) L.circle(coils, at(mean, from + wire + (i * (to - from - 2 * wire)) / (turns - 1)), wire)
const { revolveFeatures } = shock.features
const input = revolveFeatures.createInput(collection(coils.profiles.toArray()), axis, JOIN)
input.setAngleExtent(false, value("360 deg"))
input.participantBodies = [spring]
revolveFeatures.add(input).name = "coils"
return { eye_to_eye_mm: length, faces: [damper.faces.count, spring.faces.count] }
