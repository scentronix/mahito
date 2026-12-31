// What the numbers of a loft are called, and which it uses up. Every end condition there is.
const told = (f) => {
  f.timelineObject.rollTo(true)
  const out = f.loftSections.toArray().map((s, n, all) => { const e = n && n < all.length - 1 ? null : s.endCondition; const has = !e ? [] : /Direction/.test(e.objectType) ? ["angle", "weight"] : /Tangent/.test(e.objectType) ? ["weight"] : []
    return e && [e.objectType, ...has.map((k) => [e[k].name, e[k].role, e[k].expression])] })
  design.timeline.moveToEnd(); return out
}
const both = (i, made) => { made[0].setDirectionEndCondition(value("10 deg"), value("1.5")); made[1].setDirectionEndCondition(value("20 deg"), value("0.5")) }
const a = loft([circleAt(0, 2), circleAt(4, 1)]), b = loft([circleAt(0, 2, 10), circleAt(4, 1, 10)], NEW, both)
const c = loft([circleAt(0, 2, 20), pointAt(4, 20)], NEW, (i, made) => made[1].setPointTangentEndCondition(value("1")))
const d = loft([circleAt(0, 2, 30), circleAt(2, 1, 30), circleAt(6, 1, 30)]), after = box(40, 0, 41, 1, "10 mm")
return [[a, b, c, d].map(told), after.extentOne.distance.name, a.sideFaces.count, a.startFace.centroid.z, a.endFace.centroid.z]
