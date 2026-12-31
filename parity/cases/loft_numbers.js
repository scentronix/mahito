// Which numbers of dimensions a loft uses up: none for a free end or a sharp point, nor when it is closed.
const asked = (f, from) => {
  f.timelineObject.rollTo(true)
  const out = from.map((i) => { try { const e = f.loftSections.item(i).endCondition, t = e.objectType; return [t, /Direction/.test(t) && e.angle.name, /Direction|Tangent/.test(t) && e.weight.name] } catch (e) { return e.message.split(": ").pop() } })
  design.timeline.moveToEnd(); return out
}
const way = (n) => (i, made) => made[n].setDirectionEndCondition(value("10 deg"), value("1"))
const sharp = loft([circleAt(0, 2), pointAt(4)]), start = loft([circleAt(0, 2, 10), circleAt(4, 1, 10)], NEW, way(0)), end = loft([circleAt(0, 2, 20), circleAt(4, 1, 20)], NEW, way(1))
const tip = loft([circleAt(0, 2, 30), circleAt(2, 1.5, 30), pointAt(4, 30)], NEW, (i, made) => made[2].setPointTangentEndCondition(value("1")))
const hoop = loft([0.5, 0.7, 0.5, 0.4].map((a, i) => {
  const s = sketch(i % 2 ? YZ : XZ), t = i * Math.PI / 2, at = (r, h) => s.modelToSketchSpace(point(r * Math.cos(t), r * Math.sin(t), 20 + h)), p = at(3 - a, -a), q = at(3 + a, a)
  rect(s, p.x, p.y, q.x, q.y); return prof(s)
}), NEW, (i) => { i.isClosed = true })
return [asked(sharp, [0, 1]), asked(start, [0, 1]), asked(end, [0, 1]), asked(tip, [0, 1, 2]), asked(hoop, [0, 1, 2, 3]), box(40, 0, 41, 1, "10 mm").extentOne.distance.name]
