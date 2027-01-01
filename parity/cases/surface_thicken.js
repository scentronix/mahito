// Solids of surfaces, to one side and to both, with sharp corners and with round ones.
const ell = (x, y) => SF.extrude(SF.open(SF.lines(sketch(), [[x, y], [x + 4, y], [x + 4, y + 3]])[0]), "20 mm").bodies.item(0)
const tube = (x, y) => SF.extrude(SF.open(circle(sketch(), x, y, 2)), "30 mm").bodies.item(0)
// What a chain in x and z sweeps about the z axis, all the way. Above each other.
let up = 40
const turned = (at) => {
  const s = sketch(XZ), to = ([x, z]) => { const p = s.modelToSketchSpace(point(x, 0, z + up)); return [p.x, p.y] }
  up += 10; return SF.revolve(SF.open(SF.lines(s, at.map(to))[0]), root.zConstructionAxis, "360 deg").bodies.item(0)
}
// A whole ball of radius 1.
const ball = () => {
  const s = sketch(XZ), to = (x, z) => { const p = s.modelToSketchSpace(point(x, 0, z + up)); return [p.x, p.y] }
  up += 10; return SF.revolve(SF.open(SF.arc(s, to(0, 0), to(1, 1), to(0, 2))), root.zConstructionAxis, "360 deg").bodies.item(0)
}
// Which way the edges run is not compared where round corners or a solid that was there come in: no rule is known for it.
const loose = new Set()
for (const [x, t, more] of [[0, "5 mm"], [6, "-5 mm"], [12, "5 mm", { both: true }]]) SF.thicken(SF.sheet([[x, 0], [x + 3, 0], [x + 3, 2], [x, 2]]), t, more)
for (const [i, [t, more]] of [["5 mm"], ["-5 mm"], ["2.5 mm", { both: true }], ["5 mm", { type: 1 }], ["-5 mm", { type: 1 }], ["2.5 mm", { both: true, type: 1 }]].entries()) {
  const made = SF.made(() => SF.thicken(ell(6 * i, 4), t, more))
  if (more?.type) loose.add(made.at(-1).name)
}
SF.thicken(SF.sides(ell(36, 4), [40, 5.5, 1]), "5 mm", { chain: false })
SF.thicken(SF.extrude(SF.open(SF.lines(sketch(), [[42, 7], [42, 5], [44, 5], [44, 4], [47, 4], [47, 7]])[0]), "20 mm").bodies.item(0), "5 mm")
for (const [x, t, more] of [[0, "5 mm"], [6, "-5 mm"], [12, "2 mm", { both: true }]]) SF.thicken(tube(x, 12), t, more)
SF.thicken(turned([[2, 0], [3, 1.5]]), "3 mm"); SF.thicken(turned([[2, 0], [3, 1.5]]), "-3 mm"); SF.thicken(ball(), "2 mm")
for (const more of [{}, { type: 1 }]) SF.thicken(turned([[0, 0], [2, 0], [2, 3]]), "2 mm", more)
SF.thicken(turned([[0, 0], [2, 0], [2, 3]]), "-2 mm")
// Put together with the solids that are there.
for (const [x, operation] of [[0, JOIN], [6, CUT], [12, INTERSECT]]) {
  const b = box(x, 20, x + 3, 22, "10 mm").bodies.item(0), s = layer(operation === JOIN ? 1 : 0.5); rect(s, x + 1, 21, x + 5, 23)
  SF.thicken(SF.patch(prof(s)).bodies.item(0), "4 mm", { operation })
  if (operation === JOIN) loose.add(b.name)
}
return root.bRepBodies.toArray().map((b) => { const { runs, ...all } = SF.of(b); return loose.has(b.name) ? all : { ...all, runs } })
