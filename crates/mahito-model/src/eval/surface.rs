//! Surfaces that curves sweep. What Fusion makes of them was measured; see `docs/design.md`.

use mahito_kernel::curves::meets;

use super::*;

/// How near two points of a sketch are for a curve to go on from one to the other.
pub(super) const NEAR: f64 = 1e-5;

impl Work<'_> {
    pub(super) fn extrude_surfaces(&mut self, e: &mut Extrude) -> Result<()> {
        if e.operation != Operation::New {
            return Err(only_new());
        }
        let (plane, chains, holes) = self.chains(&mut e.profiles, &mut e.chain)?;
        let (from, to, taper) = match &e.extent {
            Extent::Distance { distance, taper } => (0.0, self.value(distance), self.value(taper)),
            Extent::Symmetric { distance, taper, full } => {
                let d = self.value(distance).abs() * if *full { 0.5 } else { 1.0 };
                (-d, d, self.value(taper))
            }
            Extent::Sides { one, two } => {
                let taper = if self.value(&one.taper) != 0.0 { &one.taper } else { &two.taper };
                (-self.value(&two.distance), self.value(&one.distance), self.value(taper))
            }
            Extent::All { .. } => return Err(ModelError::needs_fusion("A surface extruded through everything")),
        };
        let one_way = matches!(e.extent, Extent::Distance { .. });
        if !one_way && taper != 0.0 {
            return Err(ModelError::needs_fusion("A surface extruded to both sides with a taper"));
        }
        if !one_way && (from >= 0.0 || to <= 0.0) {
            return Err(ModelError::needs_fusion(
                "A surface extruded to both sides that does not come past its sketch",
            ));
        }
        let back = to < from;
        let chains = looking_out(chains, back);
        let ways = if one_way { Ways::Settled(self.ways(&plane, &chains, &holes)) } else { Ways::RANKS };
        let ranks = match (taper != 0.0, back || !one_way && !chains.iter().all(is_line)) {
            (true, _) => [-1, -1],
            (_, true) => [1, 1],
            _ => [-1, 1],
        };
        let ends = self.ends(ranks, ways, plane.y);
        let behind = Frame { y: -plane.y, z: -plane.z, ..plane };
        let seen = |c: Chain| if back { c.mapped(|p| v2(p.x, -p.y), true).reversed() } else { c };
        let chains = chains.into_iter().map(|c| self.called(seen(turned(c, !one_way)))).collect();
        let (plane, to) = if back { (behind, -to) } else { (plane, to) };
        self.apply(vec![surfaces(Recipe::Strip { plane, chains, from, to, taper, ends })])
    }

    pub(super) fn revolve_surfaces(&mut self, r: &mut Revolve) -> Result<()> {
        if r.operation != Operation::New {
            return Err(only_new());
        }
        let (plane, chains, holes) = self.chains(&mut r.profiles, &mut r.chain)?;
        let (o, d) = self.axis(&mut r.axis)?;
        let (d, x) = spindle(&plane, chains.iter().flat_map(|c| &c.curves), o, d)?;
        let axis = Frame::new(o, d, x);
        let angle = self.value(&r.angle);
        let full = angle.abs() > std::f64::consts::TAU - 1e-9;
        let symmetric = r.symmetric && !full;
        // To both sides it looks as if it only went forwards.
        let (start, sweep) = if symmetric { (-angle.abs(), 2.0 * angle.abs()) } else { (0.0, angle) };
        let back = sweep < 0.0;
        let chains = looking_out(chains, back);
        let first = if back || symmetric && !chains.iter().all(is_line) { 1 } else { -1 };
        let ways = if full || symmetric { Ways::RANKS } else { Ways::Settled(self.ways(&plane, &chains, &holes)) };
        let map = |p: V2| {
            let q = plane.at(p) - o;
            v2(q.dot(x), q.dot(d))
        };
        let seen = |c: Chain| {
            let c = c.mapped(map, true);
            if back { c.reversed() } else { c }
        };
        let chains = chains.into_iter().map(|c| self.called(seen(turned(c, symmetric)))).collect();
        let ends = self.ends([first, 1], ways, plane.y);
        self.apply(vec![surfaces(Recipe::Spun { axis, chains, start, sweep, ends })])
    }

    /// What is to be swept: the chain, or what goes round a profile with the outside first. Each runs so that what
    /// it sweeps along the normal of its plane looks out. They have the names of their curves. Also which of those are
    /// round a hole.
    fn chains(
        &self,
        profiles: &mut Vec<ProfileRef>,
        chain: &mut [PathRef],
    ) -> Result<(Frame, Vec<Chain>, Vec<mahito_kernel::Label>)> {
        if !chain.is_empty() {
            let (plane, chain) = self.chain(chain)?;
            return Ok((plane, vec![chain], Vec::new()));
        }
        if sketches(profiles).len() > 1 {
            return Err(ModelError::needs_fusion("A surface from profiles of several sketches"));
        }
        let (plane, found) = self.profiles(profiles)?;
        let (mut chains, mut holes) = (Vec::new(), Vec::new());
        for (i, curves) in found.into_iter().flat_map(|p| p.loops.into_iter().enumerate()) {
            let chain = Chain { curves, ends: None, turned: [false; 2] }.joined();
            if i > 0 {
                holes.extend(chain.curves.iter().map(|(_, label)| label.clone()));
            }
            chains.push(if chain.area() < 0.0 { chain.reversed() } else { chain });
        }
        Ok((plane, chains, holes))
    }

    /// The curves of a chain in the plane of their sketch.
    pub(super) fn chain(&self, refs: &mut [PathRef]) -> Result<(Frame, Chain)> {
        let mut rest = Vec::new();
        let mut of: Option<&str> = None;
        for r in &*refs {
            let PathRef::Curve([sketch, id]) = r else {
                return Err(ModelError::needs_fusion("A surface that the edge of a body sweeps"));
            };
            if *of.get_or_insert(sketch) != sketch {
                return Err(ModelError::needs_fusion("A surface from curves of several sketches"));
            }
            let drawn = self.drawn_curve(sketch, id)?;
            let lost = || ModelError::new("LOST_REFERENCE", format!("The curve '{id}' is not in its sketch."));
            let plain = drawn.ok_or_else(lost)?.plain();
            let curve =
                plain.ok_or_else(|| ModelError::needs_fusion("A surface that an ellipse or a spline sweeps"))?;
            rest.push((curve, mahito_kernel::Label::from(format!("{sketch}.{id}"))));
        }
        let plane = self.feature_frame(of.unwrap_or_default())?;
        let drawn: Vec<V2> = rest.iter().map(|(c, _)| c.at(1.0) - c.at(0.0)).collect();
        let chain = linked(rest).ok_or_else(|| {
            ModelError::model("The curves of an open profile have to go on in one another, without a branch.")
        })?;
        let chain = outward(chain.joined())?;
        if !is_line(&chain) {
            return Ok((plane, chain));
        }
        // Lines in line run the way the first of them was drawn.
        if drawn.len() > 2 && drawn.iter().any(|d| d.dot(drawn[0]) < 0.0) {
            return Err(ModelError::needs_fusion("A surface from several lines in line that were drawn both ways"));
        }
        let [from, to] = chain.tips();
        Ok((plane, if (to - from).dot(drawn[0]) < 0.0 { chain.reversed() } else { chain }))
    }

    /// How the edges run that the surfaces have with the plane of their sketch: as the curves were drawn, and clockwise
    /// round a hole. The surfaces look to the side of the chains that [`looking_out`] says.
    fn ways(
        &self,
        plane: &Frame,
        chains: &[Chain],
        holes: &[mahito_kernel::Label],
    ) -> Vec<(mahito_kernel::Label, bool)> {
        let along = |name: &str, curve: &Curve| {
            let (id, of) = name.split_once('.')?;
            let sketch = self.model.doc.sketch(id)?;
            let of = sketch.curve(of)?;
            match (*curve, sketch.geometry(of).plain()?) {
                // An arc goes round to the left, unless it was told to look down.
                (Curve::Arc { sweep, .. }, _) => Some((sweep > 0.0) != of.turned),
                (Curve::Line { a, b }, Curve::Line { a: p, b: q }) => {
                    let frame = self.feature_frame(id).ok()?;
                    Some((frame.at(q) - frame.at(p)).dot(plane.at(b) - plane.at(a)) > 0.0)
                }
                _ => None,
            }
        };
        let mut out = Vec::new();
        for (chain, (curve, label)) in chains.iter().flat_map(|c| c.curves.iter().map(move |curve| (c, curve))) {
            if holes.contains(label) {
                out.push((self.label(&format!("side:{label}")), chain.area() > 0.0));
                continue;
            }
            let mut all = label.split('+').map(|name| along(name, curve));
            let first = all.next().flatten();
            if let Some(way) = first.filter(|_| all.all(|way| way == first)) {
                out.push((self.label(&format!("side:{label}")), !way));
            }
        }
        out
    }

    /// With the names that its faces get, and what they end at.
    fn called(&self, chain: Chain) -> Chain {
        let curves = chain.curves.into_iter().map(|(c, label)| (c, self.label(&format!("side:{label}")))).collect();
        Chain { curves, ends: chain.ends.map(|ends| ends.map(|end| self.label(&end))), ..chain }
    }
}

/// The feature that Fusion says this of.
fn only_new() -> ModelError {
    ModelError::model("A surface can only be a new body. It cannot be joined, cut or intersected with others.")
}

fn surfaces(shape: Recipe) -> Tool {
    Tool { shape, operation: Operation::New, bodies: None, first: false, own: Vec::new(), copy: None }
}

/// Curves that each go on from the one before. Those that were drawn the other way are turned round. None if they do
/// not.
fn linked(mut curves: Loop) -> Option<Chain> {
    let at = |c: &Curve, p: V2| [c.at(0.0), c.at(1.0)].into_iter().any(|end| end.dist(p) < NEAR);
    if let [(first, _), (next, _), ..] = &mut curves[..]
        && !at(next, first.at(1.0))
    {
        *first = first.reversed();
    }
    for i in 1..curves.len() {
        let end = curves[i - 1].0.at(1.0);
        let next = &mut curves[i].0;
        if next.at(0.0).dist(end) >= NEAR {
            *next = next.reversed();
        }
        if next.at(0.0).dist(end) >= NEAR {
            return None;
        }
    }
    let closed = curves[curves.len() - 1].0.at(1.0).dist(curves[0].0.at(0.0)) < NEAR;
    // An end is called by the curve it is on, and by which end of that it is.
    let of = |curve: &Curve, label: &str, at: V2| {
        format!("{}:{label}", if curve.at(0.0).dist(at) < curve.at(1.0).dist(at) { "from" } else { "to" })
    };
    let ends = (!closed).then(|| {
        let (first, last) = (&curves[0], &curves[curves.len() - 1]);
        [of(&first.0, &first.1, first.0.at(0.0)).into(), of(&last.0, &last.1, last.0.at(1.0)).into()]
    });
    Some(Chain { curves, ends, turned: [false; 2] })
}

/// Chains that go the way their faces look when they are swept along the normal of their plane, for when they are swept
/// `back`, against it: they still look out then, but for a single line, which looks the other way.
fn looking_out(chains: Vec<Chain>, back: bool) -> Vec<Chain> {
    chains.into_iter().map(|c| if back && !is_line(&c) { c.reversed() } else { c }).collect()
}

/// Of what goes to both sides, Fusion turns the edge at its first point round.
fn turned(chain: Chain, both: bool) -> Chain {
    Chain { turned: [both, false], ..chain }
}

fn is_line(chain: &Chain) -> bool {
    matches!((&chain.curves[..], &chain.ends), ([(Curve::Line { .. }, _)], Some(_)))
}

/// The chain the way round that has it look out: closed by a line from end to end it goes round counter-clockwise. A
/// single line stays as it was drawn.
fn outward(chain: Chain) -> Result<Chain> {
    if is_line(&chain) {
        return Ok(chain);
    }
    let area = chain.area();
    if chain.ends.is_some() {
        let [first, last] = chain.tips();
        let line = Drawn::Plain(Curve::Line { a: last, b: first });
        let between = |t: f64| t > 1e-6 && t < 1.0 - 1e-6;
        let crosses = |(c, _): &(Curve, _)| meets(&line, &Drawn::Plain(*c)).iter().any(|(t, _)| between(*t));
        let long: f64 = chain.curves.iter().map(|(c, _)| c.len()).sum();
        if area.abs() < 1e-9 * long * long || chain.curves.iter().any(crosses) {
            let what = "A surface from curves that lie on both sides of the line between their ends";
            return Err(ModelError::needs_fusion(what));
        }
    }
    Ok(if area < 0.0 { chain.reversed() } else { chain })
}

/// The direction of the axis of a revolve, and the one out to the side that the curves are on. Fusion always turns them
/// towards the normal of their plane first, whichever way the axis was drawn.
pub(super) fn spindle<'a>(
    plane: &Frame,
    curves: impl Iterator<Item = &'a (Curve, mahito_kernel::Label)>,
    o: V3,
    d: V3,
) -> Result<(V3, V3)> {
    if d.dot(plane.z).abs() > 1e-7 || (o - plane.o).dot(plane.z).abs() > 1e-6 {
        return Err(ModelError::model("The axis is not in the profile's plane."));
    }
    let out = d.cross(plane.z);
    let side = curves
        .map(|(c, _)| (plane.at(c.at(0.5)) - o).dot(out))
        .fold(0.0, |a: f64, b| if b.abs() > a.abs() { b } else { a })
        .signum();
    let x = out * side;
    Ok((if d.cross(x).dot(plane.z) < 0.0 { -d } else { d }, x))
}
