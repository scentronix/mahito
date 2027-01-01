// A square that turns about the axis of a hole in it, close to once round and more.
const bored = (x, angle) => {
  const s = sketch(); rect(s, x - 2, -2, x + 2, 2); circle(s, x, 0, 0.4)
  return twist(s.profiles.toArray().find((p) => p.profileLoops.count === 2), spindle(x, 0, 2), angle)
}
bored(0, 345); bored(6, 360); bored(12, 500); bored(18, -720)
return measure()
