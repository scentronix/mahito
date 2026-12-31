//! Edge flanges: a bend and a wall along edges of a sheet.

use std::f64::consts::PI;

use mahito_kernel::{Curve, Frame, Solid, V2, v2};

use super::bends::{Beside, NEAR, Runs, Side, polygon, sector};
use super::{Arc, ModelError, Result, V3, Way, Work};
use crate::doc::What;
use crate::sheet::Side as Orientation;
use crate::sheet::{
    BendPosition, EdgeFlange, HeightDatum, Length, Placement, ReliefShape, Rule, Sheet, TwoBendShape, Width,
};

/// How wide and deep a slot is that is only a tear.
const TEAR: f64 = 0.001;

/// What all the bends of a flange have in common.
struct Bend {
    thickness: f64,
    radius: f64,
    angle: f64,
    /// How far the edge is cut back to where the bends begin.
    back: f64,
    /// How long the walls are, from the end of their bend.
    length: f64,
    gap: f64,
    /// How long a bend is in the flat.
    flat: f64,
}

/// One of the edges of a flange.
struct Leg {
    side: Side,
    /// How far the flange stays short of each end of the edge, the low one first. Nothing for all of it.
    short: Option<[f64; 2]>,
    /// Which leg shares the corner at each end, and the angle of that corner, seen from inside.
    partner: [Option<(usize, f64)>; 2],
}

impl Leg {
    /// A point of the sheet that is told from one end of the flange on, away from it.
    fn beyond(&self, i: usize, end: &End, p: V2) -> V2 {
        if i == 0 { v2(-end.plate - p.x, p.y) } else { v2(self.side.width + end.plate + p.x, p.y) }
    }
}

/// Where a flange ends to one side, along the edge and outwards from the end of that.
struct End {
    /// Where the edge of the plate ends once it is cut back.
    plate: f64,
    bend: f64,
    /// The end of the wall, from its foot to its tip: how far up, and where.
    wall: Vec<V2>,
    /// The side of the square that is cut out of the corner of the plate.
    notch: f64,
    /// The radius of the second corner of the wall's end.
    round: f64,
}

impl Work<'_> {
    pub(super) fn edge_flange(&mut self, f: &mut EdgeFlange) -> Result<()> {
        let rule = self.rule()?;
        let (bend, turned) = self.bend(&rule, f)?;
        let mut legs = Vec::new();
        for picked in &mut f.edges {
            let (body, e) = self.edge(&mut picked.edge)?;
            let side = Side::of(&body, e, bend.thickness, turned)?;
            let short = self.short(&side, &picked.width)?;
            legs.push(Leg { side, short, partner: [None, None] });
        }
        let first = legs.first().ok_or_else(|| ModelError::model("There is no edge to put a flange on."))?;
        let body = first.side.body.clone();
        if legs.iter().any(|leg| leg.side.body.id != body.id) {
            return Err(ModelError::needs_fusion("One flange on edges of several bodies"));
        }
        meet(&mut legs, bend.thickness, bend.radius + bend.thickness)?;

        let (mut cuts, mut bends, mut walls) = (Vec::new(), Vec::new(), Vec::new());
        for (k, leg) in legs.iter().enumerate() {
            let ends = [self.end(&rule, f, &bend, leg, 0)?, self.end(&rule, f, &bend, leg, 1)?];
            self.cut_plate(&rule, &bend, &legs, k, &ends, &mut cuts)?;
            let (low, high) = (-ends[0].bend, leg.side.width + ends[1].bend);
            if high - low < NEAR {
                return Err(ModelError::model("The flange would have no width left."));
            }
            let Bend { thickness: t, radius: r, angle, length, .. } = bend;
            let c = v2(-bend.back, r + t);
            let section = sector(c, [r, r + t], -0.5 * PI, angle);
            // By the ends of the edge, which stay what they are when the flange turns to the other side.
            let [low_name, high_name] = leg.side.low_first(["one", "two"]);
            let name = |i: usize| format!("bend.{k}:{}", ["out", "head", "in", "foot", low_name, high_name][i]);
            let back = [0, 1].map(|i| match leg.partner[i] {
                // Beside a square only that of the later edge.
                Some((other, _)) => rule.two.shape != TwoBendShape::Square || other < k,
                None => leg.short.is_some_and(|short| short[i] < 0.0),
            });
            let base = leg.side.rank(bend.back);
            let sketch = leg.side.usual_y();
            let runs = Runs::Edge { turned, back, base, y: sketch };
            bends.push(self.strip(&leg.side.frame, section, [low, high], &name, runs)?);

            // The wall seen from its inner side, standing on the end of the bend.
            let Frame { x, y, z, .. } = leg.side.frame;
            let (up, out) = (x * angle.cos() + y * angle.sin(), x * angle.sin() - y * angle.cos());
            let o = leg.side.frame.at(c) + out * r;
            let mut outline: Vec<V2> = ends[0].wall.iter().map(|p| v2(p.x, -p.y)).collect();
            let foot = outline.len();
            outline.reverse();
            outline.extend(ends[1].wall.iter().map(|p| v2(p.x, leg.side.width + p.y)));
            check_wall(&ends, leg.side.width, length)?;
            let n = outline.len();
            let part = |i: usize| match i {
                _ if i + 1 == foot => "foot".into(),
                _ if i + 1 == n => "tip".into(),
                _ if i + 1 < foot => format!("{low_name}.{}", foot - 2 - i),
                _ => format!("{high_name}.{}", i - foot),
            };
            let mut section: Vec<(Curve, String)> =
                polygon(&outline).into_iter().enumerate().map(|(i, c)| (c, part(i))).collect();
            for (end, name, along) in
                [(&ends[0], low_name, -ends[0].wall[1].y), (&ends[1], high_name, leg.side.width + ends[1].wall[1].y)]
            {
                if end.round > 0.0 {
                    round_off(&mut section, v2(end.wall[1].x, along), end.round, format!("{name}.round"));
                }
            }
            let (section, mut parts): (Vec<Curve>, Vec<String>) = section.into_iter().unzip();
            let way = if turned { 1.0 } else { -1.0 };
            parts.extend(["in".into(), "out".into()]);
            let across = up * sketch.x - out * sketch.y + z * sketch.z;
            let laid = parts.iter().map(|part| {
                let turns_back = |i: usize| if back[i] { -1.0 } else { 1.0 };
                let (rank, run) = match part.as_str() {
                    "tip" => (1, (z - out) * way),
                    // What is left of it is beside the bend.
                    "foot" => (1, z * (f64::from(u8::from(back[1])) - f64::from(u8::from(back[0]))) - out * way),
                    "in" | "out" if (part == "out") == turned => (1, (up + z) * way),
                    "in" | "out" => (2, V3::ZERO),
                    _ if part.starts_with(low_name) => (1, (up * turns_back(0) - out) * way),
                    _ => (1, (up * turns_back(1) - out) * way),
                };
                let y = if ["in", "out"].contains(&part.as_str()) { across } else { out };
                (format!("wall.{k}:{part}"), (base + rank, run, y))
            });
            let laid = laid.collect();
            let name = |i: usize| format!("wall.{k}:{}", parts[i]);
            let wall = self.slab(&Frame { o, x: up, y: z, z: out }, section, [0.0, t], &name)?;
            walls.push(self.lay(wall, laid));
        }
        let plate = self.trim(body.solid.clone(), &cuts, "Setting back a bend or cutting its relief")?;
        // Unmitred walls may run into each other, and are one then. Nothing else may.
        let plate = self.put_on(plate, &bends, false)?;
        let whole = self.put_on(plate, &walls, !f.mitred && legs.len() > 1)?;
        let lumps = super::lumps(&whole);
        self.replace(&body.id, lumps);
        Ok(())
    }

    /// The measures of the bends and walls, and whether they turn to the side away from the picked edges.
    fn bend(&self, rule: &Rule, f: &EdgeFlange) -> Result<(Bend, bool)> {
        let t = self.measure(rule, Length::Thickness);
        let r = self.bend_radius(rule, f.radius.as_ref())?;
        let (height, given) = (self.value(&f.distance), self.value(&f.angle));
        let angle = given.abs();
        if angle < 1e-6 {
            return Err(ModelError::needs_fusion("A flange of 0 degrees, which only makes the sheet longer,"));
        }
        if angle > PI + 1e-9 {
            return Err(ModelError::model("The angle of a flange has to be at most 180 degrees."));
        }
        let half = (0.5 * angle).tan();
        let folded = angle > PI - 1e-6;
        let least = [BendPosition::Start, BendPosition::Tangent].contains(&f.position);
        if folded && !(f.datum == HeightDatum::Tangent && least) {
            return Err(ModelError::model(
                "A flange of 180 degrees has its height from the tangent of the bend, and the bend at the start of the \
                 edge or tangent to the side.",
            )
            .way(Way::TangentHeight));
        }
        let back = match f.position {
            BendPosition::Start => 0.0,
            BendPosition::Inside => (r + t) * half,
            BendPosition::Outside => r * half,
            BendPosition::Tangent => r + t,
        };
        let length = height
            - match f.datum {
                HeightDatum::Outer => (r + t) * half,
                HeightDatum::Inner => r * half,
                HeightDatum::Tangent => r + t,
            };
        if length < NEAR {
            return Err(ModelError::model(
                "The flange is not high enough: its bend takes up all of the height, and leaves no wall.",
            ));
        }
        let flat = angle * (r + rule.k * t);
        let gap = self.measure(rule, Length::Gap);
        Ok((Bend { thickness: t, radius: r, angle, back, length, gap, flat }, f.flipped != (given < 0.0)))
    }

    /// How far a flange stays short of the ends of its edge.
    fn short(&self, side: &Side, width: &Width) -> Result<Option<[f64; 2]>> {
        let half = 0.5 * side.width;
        let short = match width {
            Width::Full => return Ok(None),
            Width::Symmetric(w) => [half - self.value(w); 2],
            Width::Sides(both) => both.each_ref().map(|w| half - self.value(w)),
            Width::Offsets(both) => both.each_ref().map(|w| -self.value(w)),
        };
        if !matches!(width, Width::Offsets(_)) && short.iter().any(|s| *s < -NEAR) {
            return Err(ModelError::needs_fusion("A flange that is wider than its edge, by a width from the middle,"));
        }
        if side.width - short[0] - short[1] < NEAR {
            return Err(ModelError::model("The flange would have no width left."));
        }
        let mut low_first = short;
        if (short[0] - short[1]).abs() >= NEAR {
            let known = self.first_is_low(side).ok_or_else(|| {
                ModelError::needs_fusion(
                    "A flange with another width to each side, on an edge that is not one of a base flange to side one,",
                )
            })?;
            if !known {
                low_first.reverse();
            }
        }
        Ok(Some(low_first.map(|s| if s.abs() < NEAR { 0.0 } else { s })))
    }

    /// Whether what Fusion counts as the first end of an edge is the low one. Known only of the edges that a base
    /// flange to side one made. It goes round the picked face with the sheet on its left, but for the lower face
    /// of a sheet without holes in its profile: there it goes as on the upper one.
    fn first_is_low(&self, side: &Side) -> Option<bool> {
        let brep = side.body.brep();
        let [face, edge] = [side.face, side.side].map(|f| brep.label(f));
        let plate = self.model.doc.timeline.iter().find_map(|f| match &f.what {
            What::Sheet(Sheet::Base(base)) if edge.starts_with(&format!("{}:side:", f.id)) => Some((&f.id, base)),
            _ => None,
        });
        let (id, base) = plate.filter(|(_, base)| base.side == Orientation::One)?;
        let lower = **face == format!("{id}:start");
        if !lower && **face != format!("{id}:end") {
            return None;
        }
        let whole = base.profiles.iter().map(|p| p.loops.len()).sum::<usize>() == 1;
        let round = brep.normal(side.face, side.corners[0].at).cross(side.frame.x).dot(side.frame.z) > 0.0;
        Some(round != (lower && whole))
    }

    /// Where a flange ends to one side.
    fn end(&self, rule: &Rule, f: &EdgeFlange, bend: &Bend, leg: &Leg, i: usize) -> Result<End> {
        let &Bend { thickness: t, radius: r, angle, length, gap, back, flat, .. } = bend;
        let square = |plate: f64| End {
            plate,
            bend: plate,
            wall: vec![v2(0.0, plate), v2(length, plate)],
            notch: 0.0,
            round: 0.0,
        };
        if let Some(short) = leg.short {
            if short[i] < 0.0 {
                return self.past(rule, -short[i], length);
            }
            return Ok(square(-short[i]));
        }
        let corner = &leg.side.corners[i];
        let Some((_, theta)) = leg.partner[i] else {
            match corner.kind {
                Beside::Flat(theta) if theta > PI => {
                    return Err(ModelError::needs_fusion("A flange up to the inside of a corner"));
                }
                _ => return Ok(square(0.0)),
            }
        };
        let half = (0.5 * theta).tan();
        let plate = -back / half;
        if !f.mitred {
            if theta > PI {
                return Err(ModelError::needs_fusion("One flange without mitres on the inside of a corner"));
            }
            return Ok(square(plate));
        }
        let side = match rule.two.shape {
            TwoBendShape::Trim => 0.0,
            TwoBendShape::Square if rule.two.placement == Placement::Intersection => {
                if (theta - 0.5 * PI).abs() > 1e-7 {
                    return Err(ModelError::needs_fusion("A square relief in a corner that is not square"));
                }
                (0.5 * (self.measure(rule, Length::TwoSize) - flat)).max(0.0)
            }
            _ => {
                return Err(ModelError::needs_fusion(
                    "A relief where two bends meet, unless the rule trims them or has it square at their intersection,",
                )
                .way(Way::TrimBends));
            }
        };
        let d = gap / (2.0 * (0.5 * theta).sin());
        let (sin, cos) = angle.sin_cos();
        // The two walls reach for each other with their inner faces, or inside a corner with their outer ones.
        let reach = if theta < PI { r } else { r + t };
        if theta > PI && angle > 0.5 * PI + 1e-9 {
            return Err(ModelError::needs_fusion("A flange of more than 90 degrees on the inside of a corner"));
        }
        let at = |s: f64| plate + (reach * sin + s * cos) / half - d;
        let ledge = at(0.0) - plate;
        if side < NEAR {
            let wall = vec![v2(0.0, at(0.0)), v2(length, at(length))];
            return Ok(End { plate, bend: plate + ledge.min(0.0), wall, notch: 0.0, round: 0.0 });
        }
        let past = at(side) - plate;
        if ledge <= NEAR || past <= -side + NEAR || past.max(ledge) >= flat + side - NEAR || length <= side + NEAR {
            return Err(ModelError::needs_fusion("A square relief of this size in a corner with such walls"));
        }
        let wall = vec![v2(0.0, plate - side), v2(side, plate - side), v2(side, at(side)), v2(length, at(length))];
        Ok(End { plate, bend: plate - side, wall, notch: side, round: 0.0 })
    }

    /// The end of a flange that goes on past its edge. The bend stops there, and the relief is cut out of the wall.
    fn past(&self, rule: &Rule, by: f64, length: f64) -> Result<End> {
        let (wide, deep) = self.slot(rule);
        // As wide as what stays beside a slot in a sheet.
        let far = by - wide > self.measure(rule, Length::Remnant) - 1e-9;
        if far && rule.relief.shape != ReliefShape::Straight {
            return Err(ModelError::needs_fusion("A flange this far past the end of its edge"));
        }
        if length - deep < NEAR {
            return Err(ModelError::needs_fusion(
                "A flange past the end of its edge that is no higher than its relief",
            ));
        }
        let mut wall = vec![v2(0.0, 0.0), v2(deep, 0.0)];
        let mut round = 0.0;
        match rule.relief.shape {
            // The wall comes down again beside it.
            ReliefShape::Straight if far => wall.extend([v2(deep, wide), v2(0.0, wide), v2(0.0, by)]),
            ReliefShape::Tear if by > wide + NEAR => wall.extend([v2(deep, wide), v2(0.0, wide), v2(0.0, by)]),
            ReliefShape::Straight => wall.push(v2(deep, by)),
            ReliefShape::Round if by > 0.5 * wide + NEAR => {
                round = round_end(wide, deep)?;
                wall.push(v2(deep, by));
            }
            _ => return Err(ModelError::needs_fusion("A flange this little past the end of its edge")),
        }
        wall.push(v2(length, by));
        Ok(End { plate: 0.0, bend: 0.0, wall, notch: 0.0, round })
    }

    /// How wide and deep the relief beside a bend is.
    fn slot(&self, rule: &Rule) -> (f64, f64) {
        match rule.relief.shape {
            ReliefShape::Tear => (TEAR, TEAR),
            _ => (self.measure(rule, Length::ReliefWidth), self.measure(rule, Length::ReliefDepth)),
        }
    }

    /// What a flange cuts out of the sheet it is on.
    fn cut_plate(
        &mut self,
        rule: &Rule,
        bend: &Bend,
        legs: &[Leg],
        k: usize,
        ends: &[End; 2],
        cuts: &mut Vec<Arc<Solid>>,
    ) -> Result<()> {
        let leg = &legs[k];
        if bend.back > NEAR {
            self.cut_neighbours(bend, leg, cuts)?;
            cuts.push(self.set_back(bend, leg, k, ends)?);
        }
        for (i, end) in ends.iter().enumerate() {
            // The first of the two in a corner cuts for both.
            if end.notch > 0.0 && leg.partner[i].is_some_and(|(other, _)| other > k) {
                let (e, back) = (end.notch, bend.back);
                let outline = [v2(-e, -back), v2(0.0, -back), v2(0.0, -back - e), v2(-e, -back - e)];
                let outline = polygon(&outline.map(|p| leg.beyond(i, end, p)));
                cuts.push(self.cut(bend, leg, &format!("notch.{i}.{k}"), outline)?);
            }
            if let Some(rest) = leg.short.map(|short| short[i]).filter(|rest| *rest > 0.0) {
                let outline = self.relief(rule, bend, leg, i, rest)?;
                let outline = outline.iter().map(|c| place_curve(c, |p| leg.beyond(i, end, p), i == 0)).collect();
                cuts.push(self.cut(bend, leg, &format!("relief.{i}.{k}"), outline)?);
            }
        }
        Ok(())
    }

    /// A piece right through the sheet.
    fn cut(&mut self, bend: &Bend, leg: &Leg, name: &str, outline: Vec<Curve>) -> Result<Arc<Solid>> {
        let (plan, n) = (leg.side.plan(), outline.len());
        let solid = self.slab(&plan, outline, [0.0, bend.thickness], &|i| format!("{name}:{i}"))?;
        // Its sides run from the side the flange goes to down.
        Ok(self.lay(solid, (0..n).map(|i| (format!("{name}:{i}"), (0, -plan.z, plan.z))).collect()))
    }

    /// The ends of older bends that are in the way of one set back.
    fn cut_neighbours(&mut self, bend: &Bend, leg: &Leg, cuts: &mut Vec<Arc<Solid>>) -> Result<()> {
        for (i, corner) in leg.side.corners.iter().enumerate() {
            let reaches = leg.short.is_none_or(|short| short[i] < NEAR);
            if !reaches || leg.partner[i].is_some() || corner.is_square() {
                continue;
            }
            match corner.kind {
                Beside::Bend { centre, radii, to, turn } if !self.is_wall(&leg.side) => {
                    let older = (centre, radii, to, turn);
                    cuts.push(self.cut_bend(&leg.side, corner.at, bend.back, older, cuts.len())?);
                }
                _ => {
                    return Err(ModelError::needs_fusion(
                        "A bend set back from its edge, where the next side is not square to that,",
                    ));
                }
            }
        }
        Ok(())
    }

    /// The strip of the sheet up to where the bend begins.
    fn set_back(&mut self, bend: &Bend, leg: &Leg, k: usize, ends: &[End; 2]) -> Result<Arc<Solid>> {
        let (back, width) = (bend.back, leg.side.width);
        let short = [(-ends[0].plate).max(0.0), width + ends[1].plate.min(0.0)];
        // Inside a corner it is longer where it begins than along the edge.
        let (outer, inner) = match leg.short {
            Some(_) => (short, short),
            None => ([0.0, width], [-ends[0].plate, width + ends[1].plate]),
        };
        if inner[1] - inner[0] < NEAR {
            return Err(ModelError::model("The bends are set back so far that nothing is left of the sheet there."));
        }
        let outline = [v2(outer[0], 0.0), v2(outer[1], 0.0), v2(inner[1], -back), v2(inner[0], -back)];
        self.cut(bend, leg, &format!("back.{k}"), polygon(&outline))
    }

    /// The outline of the slot beside a flange, from its end on, where the edge goes on for `rest`.
    fn relief(&self, rule: &Rule, bend: &Bend, leg: &Leg, i: usize, rest: f64) -> Result<Vec<Curve>> {
        let (wide, deep) = self.slot(rule);
        let bottom = -bend.back - deep;
        let gone = rest - wide <= self.measure(rule, Length::Remnant) + 1e-9;
        if gone && !(leg.side.corners[i].is_square() && leg.partner[i].is_none()) {
            return Err(ModelError::needs_fusion(
                "A bend relief that takes the rest of its edge, up to a corner that is not square or has another bend,",
            ));
        }
        if rule.relief.shape != ReliefShape::Round {
            let far = if gone { rest } else { wide };
            return Ok(polygon(&[v2(0.0, 0.0), v2(0.0, bottom), v2(far, bottom), v2(far, 0.0)]));
        }
        let r = round_end(wide, deep)?;
        if gone && rest < r + NEAR {
            return Err(ModelError::needs_fusion("A round bend relief this near to the end of its edge"));
        }
        let c = v2(r, bottom + r);
        let arc = |sweep: f64| Curve::Arc { c, r, start: PI, sweep };
        let line = |a: V2, b: V2| Curve::Line { a, b };
        let mut curves = vec![line(v2(0.0, 0.0), v2(0.0, c.y))];
        if gone {
            curves.extend([arc(0.5 * PI), line(v2(r, bottom), v2(rest, bottom))]);
            curves.extend([line(v2(rest, bottom), v2(rest, 0.0)), line(v2(rest, 0.0), v2(0.0, 0.0))]);
        } else {
            curves.extend([arc(PI), line(v2(wide, c.y), v2(wide, 0.0)), line(v2(wide, 0.0), v2(0.0, 0.0))]);
        }
        curves.retain(|c| !c.is_empty());
        Ok(curves)
    }

    /// Whether a side is of a wall, and not of what that stands on.
    fn is_wall(&self, side: &Side) -> bool {
        side.body.brep().label(side.face).split(':').nth(1).is_some_and(|part| part.starts_with("wall"))
    }

    /// The end of an older bend that a sheet goes on with beside this edge, as far as the edge is set back.
    fn cut_bend(
        &mut self,
        side: &Side,
        at: V3,
        back: f64,
        (centre, radii, to, turn): (V3, [f64; 2], V3, f64),
        n: usize,
    ) -> Result<Arc<Solid>> {
        let x = (at - centre).unit();
        let frame = Frame::new(centre, side.frame.x, x);
        let across = (centre - at).dot(side.frame.x).abs();
        let turn = turn.abs() * frame.local(to).y.signum();
        let [one, two] = radii;
        if across > NEAR || (one - two).abs() < NEAR || turn.abs() > PI - 1e-6 {
            return Err(ModelError::needs_fusion("A bend set back from an edge beside another bend like this one"));
        }
        let ring = sector(v2(0.0, 0.0), [one.min(two), one.max(two)], 0.0, turn);
        self.slab(&frame, ring, [-back, 0.0], &|i| format!("beside.{n}:{i}"))
    }
}

/// A curve of a slot where it belongs. To one side it is turned over.
fn place_curve(curve: &Curve, place: impl Fn(V2) -> V2, over: bool) -> Curve {
    match *curve {
        Curve::Line { a, b } => Curve::Line { a: place(a), b: place(b) },
        Curve::Arc { c, r, start, sweep } => {
            let (start, sweep) = if over { (PI - start, -sweep) } else { (start, sweep) };
            Curve::Arc { c: place(c), r, start, sweep }
        }
    }
}

/// The radius of a round relief.
fn round_end(wide: f64, deep: f64) -> Result<f64> {
    if deep < 0.5 * wide - 1e-9 {
        return Err(ModelError::model(
            "A round bend relief has to be at least half as deep as it is wide: see the sheet metal rule.",
        ));
    }
    Ok(0.5 * wide)
}

/// Rounds a square corner of an outline.
fn round_off(outline: &mut Vec<(Curve, String)>, corner: V2, r: f64, name: String) {
    let ends = |c: &Curve| c.at(1.0).dist(corner) < NEAR;
    let Some(i) = outline.iter().position(|(c, _)| ends(c)) else { return };
    let next = (i + 1) % outline.len();
    let (a, b) = (outline[i].0.at(0.0), outline[next].0.at(1.0));
    let (from, to) = (corner + (a - corner).unit() * r, corner + (b - corner).unit() * r);
    let c = from + (b - corner).unit() * r;
    let sweep = 0.5 * PI * (corner - a).cross(b - corner).signum();
    outline[i].0 = Curve::Line { a, b: from };
    outline[next].0 = Curve::Line { a: to, b };
    outline.insert(i + 1, (Curve::Arc { c, r, start: (from - c).angle(), sweep }, name));
    outline.retain(|(c, _)| c.at(0.0).dist(c.at(1.0)) > NEAR);
}

/// Finds which legs share a corner.
fn meet(legs: &mut [Leg], thickness: f64, reach: f64) -> Result<()> {
    for i in 0..legs.len() {
        for j in 0..i {
            for (p, q) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let (a, b) = (&legs[i].side, &legs[j].side);
                let (one, two) = (&a.corners[p], &b.corners[q]);
                let reaches = |leg: &Leg, end: usize| leg.short.is_none_or(|short| short[end] < NEAR);
                if reaches(&legs[i], p) && reaches(&legs[j], q) && a.shares_a_bend_end(p, b, q, reach) {
                    return Err(ModelError::needs_fusion(
                        "One flange on a sheet and on the wall next to it, with three bends in a corner,",
                    )
                    .way(Way::InTurns));
                }
                let apart = one.at.dist(two.at);
                if apart > 1.5 * thickness {
                    continue;
                }
                if apart > NEAR && a.face != b.face {
                    return Err(ModelError::needs_fusion(
                        "One flange on edges that end beside each other but share no corner",
                    ));
                }
                let shared = a.face == b.face && one.face == b.side && two.face == a.side;
                let (true, Beside::Flat(theta)) = (shared, one.kind) else {
                    return Err(ModelError::needs_fusion("One flange with bends that meet in more than one direction"));
                };
                let whole = |leg: &Leg, end: usize| leg.short.is_none_or(|short| short[end] > 0.0);
                if !(whole(&legs[i], p) && whole(&legs[j], q)) {
                    return Err(ModelError::needs_fusion(
                        "A flange with offsets that reaches a corner where another edge has one too",
                    ));
                }
                if (theta - PI).abs() < 1e-3 {
                    return Err(ModelError::needs_fusion("One flange on edges that go on almost straight"));
                }
                // One that stays short of the corner leaves it to the other.
                if legs[i].short.is_none() && legs[j].short.is_none() {
                    legs[i].partner[p] = Some((j, theta));
                    legs[j].partner[q] = Some((i, theta));
                }
            }
        }
    }
    Ok(())
}

/// Whether a wall is as wide as it should be from its foot to its tip.
fn check_wall(ends: &[End; 2], width: f64, length: f64) -> Result<()> {
    let at = |end: &End, s: f64| {
        let mut wall = end.wall.windows(2).filter(|w| w[1].x > w[0].x);
        let on = wall.rfind(|w| s >= w[0].x - 1e-9).map(|w| {
            let part = (s - w[0].x) / (w[1].x - w[0].x);
            w[0].y + (w[1].y - w[0].y) * part
        });
        on.unwrap_or_default()
    };
    let heights = ends.iter().flat_map(|end| end.wall.iter().map(|p| p.x)).chain([0.0, length]);
    if heights.clone().any(|s| width + at(&ends[0], s) + at(&ends[1], s) < NEAR) {
        return Err(ModelError::needs_fusion("A wall that mitred corners cut to a point"));
    }
    Ok(())
}
