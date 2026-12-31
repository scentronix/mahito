// A bar with a hole and a flat, made longer from the outline of its top, of its foot, and of both. The round
// edges at the new ends run as they did on what was joined there.
const outline = (b, up) => { const s = sketch(flat(b, "z", up)); return s.profiles.toArray().sort((p, q) => area(q) - area(p))[0] }
const bar = (x, high) => {
  rod(x, 0, 1, high); rod(x, 0, 0.4, high, CUT); box(x + 0.6, -2, x + 2, 2, high, CUT)
  return root.bRepBodies.item(root.bRepBodies.count - 1)
}
const top = bar(0, "20 mm"); extrude(outline(top, true), "3 mm", JOIN)
const foot = bar(10, "25 mm"); extrude(outline(foot, false), "3 mm", JOIN)
const both = bar(20, "30 mm"); extrude(outline(both, true), "3 mm", JOIN); extrude(outline(both, false), "4 mm", JOIN)
return measure()
