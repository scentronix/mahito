//! Parts made at random from a seed, as scripts: two to four boxes, rods, balls, rings and cones, each
//! joined to the ones before it, cut out of them or intersected with them. Most are hard on purpose.
//! Shared by the tests of the modeller and the `parity` example, which has Fusion make them too.

/// What a script needs besides the API. In a block, so that a part can follow `lib.js` as a parity
/// case: put `return measure()` after it.
const BUILDERS: &str = r#"{
  const { NewBodyFeatureOperation: NEW, JoinFeatureOperation: JOIN, CutFeatureOperation: CUT, IntersectFeatureOperation: INTERSECT } = adsk.fusion.FeatureOperations
  const XY = root.xYConstructionPlane, XZ = root.xZConstructionPlane, YZ = root.yZConstructionPlane, cm = (n) => value(`${n} cm`), at = (x, y) => point(x, y, 0)
  const on = (plane, d) => { const i = root.constructionPlanes.createInput(); i.setByOffset(plane, cm(d)); return root.sketches.add(root.constructionPlanes.add(i)) }
  const lines = (s, p) => p.map((a, i) => s.sketchCurves.sketchLines.addByTwoPoints(at(...a), at(...p[(i + 1) % p.length])))
  const circle = (s, x, y, r) => s.sketchCurves.sketchCircles.addByCenterRadius(at(x, y), r)
  const up = (s, h, op) => root.features.extrudeFeatures.addSimple(s.profiles.item(0), cm(h), op)
  const round = (s, axis, op) => { const i = root.features.revolveFeatures.createInput(s.profiles.item(0), axis, op); i.setAngleExtent(false, value("360 deg")); return root.features.revolveFeatures.add(i) }
  // Half its size each way, turned by some degrees, and its height.
  const box = (s, x, y, a, b, deg, h, op) => {
    const c = Math.cos(deg * Math.PI / 180), n = Math.sin(deg * Math.PI / 180)
    lines(s, [[-a, -b], [a, -b], [a, b], [-a, b]].map(([p, q]) => [x + p * c - q * n, y + p * n + q * c])); return up(s, h, op)
  }
  const rod = (s, x, y, r, h, op) => { circle(s, x, y, r); return up(s, h, op) }
  // These turn about a line up the sketch.
  const ball = (s, x, y, r, op) => { const axis = s.sketchCurves.sketchLines.addByTwoPoints(at(x, y - r), at(x, y + r)); s.sketchCurves.sketchArcs.addByCenterStartSweep(at(x, y), at(x, y - r), Math.PI); return round(s, axis, op) }
  const ring = (s, x, y, far, r, op) => { const axis = s.sketchCurves.sketchLines.addByTwoPoints(at(x, y - 1), at(x, y + 1)); axis.isConstruction = true; circle(s, x + far, y, r); return round(s, axis, op) }
  const cone = (s, x, y, r, top, h, op) => round(s, lines(s, [[x, y], [x, y + h], ...(top > 0 ? [[x + top, y + h]] : []), [x + r, y]])[0], op)
"#;

/// What the modeller says when a cut or an intersection meets no body. For a random part that is no
/// mistake.
pub const NOTHING_THERE: &str = "no body there to cut or intersect";

/// Whether an error says that the modeller cannot make a part, and not that something broke.
pub fn refuses(code: &str, why: &str) -> bool {
    match code {
        // A solid that does not close is a mistake of the modeller, though it says that Fusion is needed.
        "NEEDS_FUSION" => !why.contains("does not close"),
        "MODEL_ERROR" => why.contains("touch itself"),
        _ => false,
    }
}

/// Random numbers from a seed (SplitMix64), the same on every machine.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed)
    }

    pub fn within(&mut self, a: f64, b: f64) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        a + (b - a) * (((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64)
    }

    fn one_of<T: Copy>(&mut self, list: &[T]) -> T {
        list[self.within(0.0, list.len() as f64) as usize]
    }
}

/// As a script has it: what is checked is made from the same digits.
fn rounded(x: f64) -> f64 {
    (x * 1e6).round() / 1e6 + 0.0
}

/// Sizes in centimetres. A box has half its size each way, how far it is turned in degrees, and its height.
#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Box { a: f64, b: f64, turn: f64, h: f64 },
    Rod { r: f64, h: f64 },
    Ball { r: f64 },
    Ring { far: f64, r: f64 },
    Cone { r: f64, top: f64, h: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    New,
    Join,
    Cut,
    Intersect,
}

#[derive(Clone, Copy, Debug)]
pub struct Step {
    /// Which origin plane it is drawn on, and how far off it.
    pub plane: usize,
    pub off: f64,
    pub x: f64,
    pub y: f64,
    pub shape: Shape,
    pub op: Op,
}

impl Step {
    fn script(&self) -> String {
        let on = format!("on({}, {}), {}, {}", ["XY", "XZ", "YZ"][self.plane], self.off, self.x, self.y);
        let op = format!("{:?}", self.op).to_uppercase();
        match self.shape {
            Shape::Box { a, b, turn, h } => format!("box({on}, {a}, {b}, {turn}, {h}, {op})"),
            Shape::Rod { r, h } => format!("rod({on}, {r}, {h}, {op})"),
            Shape::Ball { r } => format!("ball({on}, {r}, {op})"),
            Shape::Ring { far, r } => format!("ring({on}, {far}, {r}, {op})"),
            Shape::Cone { r, top, h } => format!("cone({on}, {r}, {top}, {h}, {op})"),
        }
    }
}

pub struct Part {
    pub seed: u64,
    pub steps: Vec<Step>,
}

impl Part {
    pub fn of(seed: u64) -> Part {
        let mut dice = Dice::new(seed);
        // Numbers from a coarse grid make faces that lie in one plane or only touch, tools as wide as
        // the part, and edges that meet in one point. A little off the grid the same makes walls and
        // gaps of 2 to 50 µm, and turned a little, planes that meet at small angles.
        let kind = seed % 6;
        let (grid, thin, slanted) = (kind >= 2, kind == 3, kind == 4);
        let far = kind == 5;
        let mut shift = [0.0; 3];
        if far {
            shift = shift.map(|_| (dice.within(-20.0, 20.0)).round() * 100.0);
        }
        let size = |dice: &mut Dice, a: f64, b: f64| {
            let n = dice.within(a, b);
            let n = if grid { (n * 4.0).round().max((a * 4.0).ceil()) / 4.0 } else { (n * 1e3).round() / 1e3 };
            let nudge = if thin && dice.within(0.0, 1.0) < 0.3 {
                dice.one_of(&[-1.0, 1.0]) * dice.within(2e-4, 5e-3)
            } else {
                0.0
            };
            rounded(n + nudge)
        };
        let count = 2 + dice.within(0.0, 3.0) as usize;
        let steps = (0..count)
            .map(|i| {
                let op = match i {
                    0 => Op::New,
                    1 => dice.one_of(&[Op::Join, Op::Cut, Op::Cut, Op::Intersect]),
                    // Of several bodies, Fusion intersects only those that the tool meets.
                    _ => dice.one_of(&[Op::Join, Op::Cut]),
                };
                let kind = if i == 0 { dice.one_of(&[0, 0, 1, 1, 2, 3, 4]) } else { dice.one_of(&[0, 1, 2, 3, 4]) };
                let shape = match kind {
                    0 => {
                        let turn = if slanted { dice.one_of(&[0.01, 0.1, 0.5, 1.0, -0.05, 0.0]) } else { 0.0 };
                        Shape::Box {
                            a: size(&mut dice, 0.4, 1.6),
                            b: size(&mut dice, 0.4, 1.6),
                            turn,
                            h: size(&mut dice, 0.5, 2.5),
                        }
                    }
                    1 => Shape::Rod { r: size(&mut dice, 0.2, 1.4), h: size(&mut dice, 0.5, 3.0) },
                    2 => Shape::Ball { r: size(&mut dice, 0.4, 1.5) },
                    3 => {
                        let r = size(&mut dice, 0.15, 0.6);
                        Shape::Ring { far: rounded(r + size(&mut dice, 0.1, 1.2)), r }
                    }
                    _ => {
                        let r = size(&mut dice, 0.5, 1.5);
                        let top =
                            if slanted { r - dice.one_of(&[0.001, 0.01, -0.02]) } else { size(&mut dice, 0.1, 0.45) };
                        // On the grid some end in a point.
                        let top = if grid && !slanted && dice.within(0.0, 1.0) < 0.3 { 0.0 } else { rounded(top) };
                        Shape::Cone { r, top, h: size(&mut dice, 0.5, 2.0) }
                    }
                };
                let plane = dice.one_of(&[0, 1, 2]);
                let by = match plane {
                    0 => shift,
                    1 => [shift[0], -shift[2], shift[1]],
                    _ => [-shift[2], shift[1], shift[0]],
                };
                let [x, y, off] = [0.7, 0.7, 0.3].map(|most| size(&mut dice, -0.7, most));
                Step { plane, off: rounded(off + by[2]), x: rounded(x + by[0]), y: rounded(y + by[1]), shape, op }
            })
            .collect();
        Part { seed, steps }
    }

    /// The script that makes it.
    pub fn script(&self) -> String {
        let steps: Vec<String> = self.steps.iter().map(|s| format!("  {}\n", s.script())).collect();
        format!("// Random part {}.\n{BUILDERS}{}}}\n", self.seed, steps.concat())
    }
}
