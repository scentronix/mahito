// Part of a shaft has a thread, from either end. All of it gets the diameter.
const shafts = ["40 mm", "45 mm", "50 mm"].map((long, i) => rod(3 * i, 0, 0.6, long).bodies.item(0)), m12 = screw("M12x1.75", "6g", false)
const made = [thread(barrel(shafts[0], 0.6), m12, "15 mm"), thread(barrel(shafts[1], 0.6), m12, "15 mm", "5 mm"), thread(barrel(shafts[2], 0.6), m12, "15 mm", "2 mm", true)]
return { told: made.map((t) => [t.threadLength.value, t.threadOffset.value, t.threadLocation, t.isFullLength]), bodies: measure() }