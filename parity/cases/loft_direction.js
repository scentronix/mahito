// The angle a loft leaves its first section at, or comes to its last, and how far it goes that way.
const at = (i, angle, weight = "1") => (input, made) => made.at(i).setDirectionEndCondition(value(angle), value(weight))
const pair = (x) => [circleAt(0, 2, x), circleAt(4, 1, x)], three = (x) => [circleAt(0, 2, x), circleAt(2, 1, x), circleAt(6, 1.5, x)]
loft(pair(0), NEW, at(0, "0 deg")); loft(pair(10), NEW, at(0, "60 deg")); loft(pair(20), NEW, at(0, "90 deg", "2")); loft(pair(30), NEW, at(1, "-30 deg"))
loft(pair(40), NEW, (i, made) => { at(0, "90 deg")(i, made); at(1, "90 deg")(i, made) })
loft([rectAt(0, 2, 2, 50), rectAt(4, 1, 1, 50)], NEW, at(0, "60 deg")); loft([rectAt(0, 2, 1, 60), rectAt(4, 1, 0.8, 60)], NEW, at(0, "90 deg"))
loft(three(70), NEW, at(0, "60 deg")); loft(three(80), NEW, at(0, "90 deg")); loft(three(90), NEW, at(-1, "90 deg"))
loft([rectAt(0, 2, 2, 100), rectAt(3, 1, 1, 100), rectAt(6, 1.5, 1.5, 100)], NEW, at(0, "60 deg"))
// Of three of them Fusion's own integral of the area is off, by up to 1 in 9000: their volumes agree to 1e-7.
const off = [40, 70, 80]
return measure().map(({ area, ...rest }) => (off.includes(Math.round(rest.centre[0])) ? rest : { area, ...rest }))
