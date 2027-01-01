//! What is made of surface bodies. What Fusion makes of them was measured; see `docs/design.md`.

use std::f64::consts::TAU;

use mahito_kernel::surfacing::UNSURE;
use mahito_kernel::{Going, Leg, Parted, Profile, extended, flat, left_of};

use super::surface::NEAR;
use super::*;
use crate::surfacing::{self, Extend, Part, Patch, Surfacing, Trim};

/// A part of a surface body that a cut leaves apart from the others.
#[derive(Clone, Debug)]
pub struct Cell {
    pub part: Part,
    pub brep: Arc<Brep>,
}

impl Model {
    /// The parts that the surface bodies of a component come to if they are cut along this.
    pub fn cells(&self, component: &str, tool: &surfacing::Tool) -> Result<Vec<Cell>> {
        let (mut own, step) = (self.clone(), self.now().cloned().unwrap_or_default());
        let mut work = Work { step, ..own.work(component) };
        let (plane, chain) = work.cut_along(&mut tool.clone())?;
        let own = if let surfacing::Tool::Body(id) = tool { Some(id) } else { None };
        let mut out = Vec::new();
        for body in work.own().cloned().collect::<Vec<_>>() {
            if body.solid.open.is_none() || Some(&body.id) == own {
                continue;
            }
            let parted = work.parted_by(&body, &plane, &chain)?;
            if parted.count() < 2 {
                continue;
            }
            for i in 0..parted.count() {
                let brep = Arc::new(Brep::of(&sure_of(parted.only(|part| part == i)?)?));
                let near = brep.middle().array();
                out.push(Cell { part: Part { of: body.id.clone(), inside: Some(parted.inside(i)), near }, brep });
            }
        }
        if out.is_empty() {
            return Err(ModelError::model("The tool does not cut a surface body of this component."));
        }
        Ok(out)
    }

    /// Whether the curves and edges of an outline all go round it the same way.
    pub fn goes_round(&self, component: &str, around: &[PathRef]) -> Result<bool> {
        let (mut own, step) = (self.clone(), self.now().cloned().unwrap_or_default());
        let (_, profile, ways) = Work { step, ..own.work(component) }.outlined(&mut around.to_vec())?;
        Ok(ways.len() == profile.curves().count() && ways.iter().all(|(_, left)| *left))
    }
}

/// A flat outline, and which of its curves go round counter-clockwise as they were drawn.
type Outline = (Frame, Profile, Vec<(mahito_kernel::Label, bool)>);

/// An error if it was cut by what nobody knows the place of.
fn sure_of(solid: Solid) -> Result<Solid> {
    let unsure = solid.open.iter().any(|rims| rims.beyond.iter().any(|f| &*f.label == UNSURE));
    if unsure {
        Err(ModelError::needs_fusion("Trimming with a curve or a face past the end of its arc"))
    } else {
        Ok(solid)
    }
}

impl Work<'_> {
    pub(super) fn surfacing(&mut self, s: &mut Surfacing) -> Result<()> {
        match s {
            Surfacing::Patch(p) => self.patch(p),
            Surfacing::Trim(t) => self.cut_back(t),
            Surfacing::Extend(e) => self.extend(e),
        }
    }

    fn patch(&mut self, p: &mut Patch) -> Result<()> {
        // Each edge runs as its curve was drawn, or as the edge does that it is on.
        let (plane, profile, ways) = if p.around.is_empty() {
            let (plane, profiles) = self.profiles(&mut p.profiles)?;
            let [profile] = <[_; 1]>::try_from(profiles)
                .map_err(|_| ModelError::needs_fusion("One patch of profiles that do not touch each other"))?;
            (plane, profile.joined(), None)
        } else {
            let (plane, profile, ways) = self.outlined_as(&mut p.around, p.looks.take())?;
            (plane, profile, Some(ways))
        };
        let side = |label: &str| self.label(&format!("side:{label}"));
        let named = |l: Loop| l.into_iter().map(|(c, label)| (c, side(&label))).collect();
        let profile = Profile { loops: profile.loops.into_iter().map(named).collect() };
        let ways = match ways {
            Some(ways) => ways.into_iter().map(|(label, left)| (side(&label), left)).collect(),
            None => self.settled(&p.profiles, &plane, &profile, false),
        };
        let label = self.label("patch");
        let solid = flat(&mut self.model.registry, &plane, &profile, &ways, label)?;
        self.new_body(Lump::new(Arc::new(solid)), None);
        Ok(())
    }

    /// The same, beginning with one of them that has it look this way if that is known.
    fn outlined_as(&self, refs: &mut [PathRef], looks: Option<[f64; 3]>) -> Result<Outline> {
        let Some(looks) = looks.map(V3::from) else { return self.outlined(refs) };
        for _ in 0..refs.len() {
            let found = self.outlined(refs)?;
            if found.0.z.dot(looks) > 0.0 {
                return Ok(found);
            }
            refs.rotate_left(1);
        }
        Err(ModelError::needs_fusion("A patch that looks the other way than the curves round it go"))
    }

    /// The flat outline that curves and edges make, and its plane. It looks to where the first one goes round to the
    /// left. Also which of them go round that way, and which the other.
    fn outlined(&self, refs: &mut [PathRef]) -> Result<Outline> {
        let mut legs = Vec::new();
        for (i, r) in refs.iter_mut().enumerate() {
            let name = match &r {
                PathRef::Curve([sketch, curve]) => format!("{sketch}.{curve}"),
                PathRef::Edge(_) => format!("edge{i}"),
            };
            legs.push((self.leg(r)?, name));
        }
        let bent = || ModelError::needs_fusion("A patch in an outline that is not flat");
        let places: Vec<V3> =
            legs.iter().flat_map(|(leg, _)| [0.0, 0.25, 0.5, 0.75, 1.0].map(|t| along(leg, t))).collect();
        let o = places[0];
        let far = |from: &dyn Fn(V3) -> f64| places.iter().map(|&p| from(p)).fold(0.0, f64::max);
        let x = *places.iter().max_by(|a, b| a.dist(o).total_cmp(&b.dist(o))).unwrap_or(&o) - o;
        let off = |p: V3| (p - o).cross(x.unit());
        let n = places.iter().map(|&p| off(p)).fold(V3::ZERO, |a, b| if b.len() > a.len() { b } else { a });
        if n.len() < NEAR {
            return Err(ModelError::model("The outline of the patch encloses nothing."));
        }
        // In the plane of the sketch that a curve is from, or of a round edge, to the last bit.
        let exact = legs.iter().find_map(|(leg, _)| if let Leg::Arc { z, .. } = leg { Some(*z) } else { None });
        let drawn = refs.iter().find_map(|r| match r {
            PathRef::Curve([sketch, _]) => self.feature_frame(sketch).ok().filter(|f| f.z.cross(n.unit()).len() < 1e-6),
            PathRef::Edge(_) => None,
        });
        let mut plane = match (drawn, exact) {
            (Some(frame), _) => frame,
            (None, Some(z)) => Frame::from_normal(o, z),
            _ => Frame::new(o, n.unit(), x.unit()),
        };
        if far(&|p| (p - plane.o).dot(plane.z).abs()) > NEAR {
            return Err(bent());
        }
        let way = |plane: &Frame, leg: &Leg| match *leg {
            Leg::Line { a, b } => Curve::Line { a: plane.flat(a), b: plane.flat(b) },
            Leg::Arc { c, z, a, sweep } => {
                let (c, a) = (plane.flat(c), plane.flat(a));
                Curve::Arc { c, r: a.dist(c), start: (a - c).angle(), sweep: sweep * z.dot(plane.z).signum() }
            }
        };
        // Each from where the one before it ends, as they can have been picked in any order.
        let round = |plane: &Frame| -> Result<(Loop, Vec<bool>)> {
            let open = "The outline of a patch has to close: its curves go on in one another all the way round.";
            let open = || ModelError::model(open);
            let mut rest: Loop = legs.iter().map(|(leg, name)| (way(plane, leg), name.as_str().into())).collect();
            let (mut out, mut onward) = (vec![rest.remove(0)], vec![true]);
            while !rest.is_empty() {
                let end = out[out.len() - 1].0.at(1.0);
                let near = |(c, _): &(Curve, _)| [0.0, 1.0].into_iter().any(|t| c.at(t).dist(end) < NEAR);
                let (curve, name) = rest.remove(rest.iter().position(near).ok_or_else(open)?);
                onward.push(curve.at(0.0).dist(end) < NEAR);
                out.push((if onward[onward.len() - 1] { curve } else { curve.reversed() }, name));
            }
            let closes = out[out.len() - 1].0.at(1.0).dist(out[0].0.at(0.0)) < NEAR;
            if closes { Ok((out, onward)) } else { Err(open()) }
        };
        if mahito_kernel::build::loop_area(&round(&plane)?.0) < 0.0 {
            plane = Frame { y: -plane.y, z: -plane.z, ..plane };
        }
        let (curves, onward) = round(&plane)?;
        let of = |name: &str| curves.iter().zip(&onward).find(|((_, label), _)| &**label == name).map(|(_, on)| *on);
        let profile = Profile::new(vec![curves.clone()]).joined();
        let mut ways = Vec::new();
        for (_, label) in profile.curves() {
            let mut all = label.split('+').map(of);
            let first = all.next().flatten();
            if let Some(way) = first.filter(|_| all.all(|way| way == first)) {
                ways.push((label.clone(), way));
            }
        }
        Ok((plane, profile, ways))
    }

    /// The plane and the curves in it that say where a trim cuts. What is on their left is inside.
    fn cut_along(&mut self, tool: &mut surfacing::Tool) -> Result<(Frame, Chain)> {
        let across = |plane: Frame, label| {
            // Seen from the side, with what it looks to on the right, as the surface that curves sweep.
            let seen = Frame { o: plane.o, x: plane.x, y: plane.z, z: plane.x.cross(plane.z) };
            let line = Curve::Line { a: v2(1.0, 0.0), b: v2(-1.0, 0.0) };
            let ends = Some(["?".into(), "?".into()]);
            (seen, Chain { curves: vec![(line, label)], ends, turned: [false; 2] })
        };
        match tool {
            surfacing::Tool::Origin(name) => {
                Ok(across(self.plane(&mut PlaneRef::Origin(name.clone()))?, self.label("cut")))
            }
            surfacing::Tool::Plane(id) => {
                Ok(across(self.plane(&mut PlaneRef::Feature(id.clone()))?, self.label("cut")))
            }
            surfacing::Tool::Curves(refs) => {
                let (plane, chain) = self.chain(refs)?;
                let named = |(c, label)| (c, self.label(&format!("side:{label}")));
                Ok((plane, Chain { curves: chain.curves.into_iter().map(named).collect(), ..chain }))
            }
            surfacing::Tool::Face(face) => {
                let (body, f) = self.face(face)?;
                self.faces_from_the_side(body.brep(), &[f])
            }
            surfacing::Tool::Body(id) => {
                let body = self.body(id)?;
                if body.solid.open.is_none() {
                    return Err(ModelError::model("A solid cannot trim. Take one of its faces."));
                }
                let brep = body.brep().clone();
                self.faces_from_the_side(&brep, &(0..brep.faces.len()).collect::<Vec<_>>())
            }
        }
    }

    /// Flat and round faces that are all along one direction, seen along that. They look to the right.
    fn faces_from_the_side(&self, brep: &Brep, faces: &[usize]) -> Result<(Frame, Chain)> {
        let other = || ModelError::needs_fusion("Trimming with faces that are not all along one direction");
        let round = faces.iter().find_map(|&f| match brep.surface(f) {
            Surface::Cylinder { axis, .. } => Some(*axis),
            _ => None,
        });
        let n = brep.normal(faces[0], brep.faces[faces[0]].inside);
        let tilted = faces.iter().map(|&f| n.cross(brep.normal(f, brep.faces[f].inside))).find(|d| d.len() > 1e-7);
        let along = round.or(tilted).unwrap_or_else(|| n.any_perpendicular()).unit();
        let o = brep.faces[faces[0]].inside;
        let plane = Frame::from_normal(o, along);
        let mut curves = Vec::new();
        for &f in faces {
            let borders = || brep.faces[f].loops.iter().flatten().map(|(e, _)| &brep.edges[*e as usize]);
            let looks = plane.local_dir(brep.normal(f, brep.faces[f].inside));
            if looks.z.abs() > 1e-7 {
                return Err(other());
            }
            let curve = match brep.surface(f) {
                Surface::Plane { .. } => {
                    // What it looks to is on the right.
                    let way = v2(looks.x, looks.y).unit().left();
                    let on = plane.flat(brep.faces[f].inside);
                    let reach = borders().flat_map(|e| &e.points).map(|&p| (plane.flat(p) - on).dot(way));
                    let (low, high) = reach.fold((0.0, 0.0), |(l, h): (f64, f64), t| (l.min(t), h.max(t)));
                    Curve::Line { a: on + way * low, b: on + way * high }
                }
                Surface::Cylinder { o, axis, r } if axis.cross(along).len() < 1e-7 => {
                    let mut arcs = borders().filter_map(|e| match &e.curve {
                        EdgeCurve::Circle { frame, start, sweep, .. } => {
                            let a = frame.at(v2(start.cos(), start.sin())) - frame.o;
                            let sign = frame.z.dot(plane.z).signum();
                            let a = plane.local_dir(a);
                            let (a, sweep) = (a.y.atan2(a.x), sign * sweep);
                            Some(if sweep < 0.0 { (a + sweep, -sweep) } else { (a, sweep) })
                        }
                        _ => None,
                    });
                    let (start, sweep) = arcs.next().ok_or_else(other)?;
                    let apart = |a: f64| a.sin().hypot(1.0 - a.cos()) > 1e-6;
                    if arcs.any(|(a, s)| apart(a - start) && sweep < TAU - 1e-6 || (s - sweep).abs() > 1e-6) {
                        return Err(other());
                    }
                    let (c, outward) = (
                        plane.flat(*o),
                        v2(looks.x, looks.y).dot(plane.flat(brep.faces[f].inside) - plane.flat(*o)) > 0.0,
                    );
                    // Outside is on the right of one that goes round to the left.
                    let arc = Curve::Arc { c, r: *r, start, sweep };
                    if outward { arc } else { arc.reversed() }
                }
                _ => return Err(other()),
            };
            curves.push(curve);
        }
        // One after the other, from one that nothing comes before.
        let begins = |c: &Curve| !curves.iter().any(|b| b.at(1.0).dist(c.at(0.0)) < NEAR);
        let first = curves.iter().position(begins).unwrap_or(0);
        let mut chain: Loop = vec![(curves.remove(first), self.label("cut:0"))];
        while !curves.is_empty() {
            let end = chain[chain.len() - 1].0.at(1.0);
            let next = curves.iter().position(|c| c.at(0.0).dist(end) < NEAR).ok_or_else(other)?;
            chain.push((curves.remove(next), self.label(&format!("cut:{}", chain.len()))));
        }
        let closes = chain[chain.len() - 1].0.at(1.0).dist(chain[0].0.at(0.0)) < NEAR;
        Ok((
            plane,
            Chain { curves: chain, ends: (!closes).then(|| ["?".into(), "?".into()]), turned: [false; 2] }.joined(),
        ))
    }

    fn parted_by(&mut self, body: &Body, plane: &Frame, chain: &Chain) -> Result<Parted> {
        let tool = left_of(&mut self.model.registry, plane, chain, &body.solid.bounds())?;
        Ok(Parted::new(&body.solid, &tool)?)
    }

    fn cut_back(&mut self, t: &mut Trim) -> Result<()> {
        let (plane, chain) = self.cut_along(&mut t.tool)?;
        let mut bodies: Vec<String> = Vec::new();
        for part in &t.gone {
            if !bodies.contains(&part.of) {
                bodies.push(part.of.clone());
            }
        }
        if bodies.is_empty() {
            return Err(ModelError::model(
                "No cells are selected: a trim takes away those whose `isSelected` is true.",
            ));
        }
        for id in bodies {
            let body = self.body(&id)?;
            if body.solid.open.is_none() {
                return Err(ModelError::needs_fusion("Trimming a body that has become a solid"));
            }
            let parted = self.parted_by(&body, &plane, &chain)?;
            let middles: Vec<V3> = (0..parted.count())
                .map(|i| Ok(Brep::of(&parted.only(|part| part == i)?).middle()))
                .collect::<Result<_>>()?;
            let mut gone: Vec<usize> = Vec::new();
            for part in t.gone.iter_mut().filter(|part| part.of == id) {
                let near = V3::from(part.near);
                let there = (0..middles.len())
                    .filter(|i| part.inside.is_none_or(|inside| parted.inside(*i) == inside) && !gone.contains(i));
                let found = there.min_by(|a, b| middles[*a].dist(near).total_cmp(&middles[*b].dist(near)));
                let i = found.ok_or_else(|| {
                    ModelError::new("LOST_REFERENCE", "A part that the trim took away is no longer there.")
                })?;
                (part.near, part.inside) = (middles[i].array(), Some(parted.inside(i)));
                gone.push(i);
            }
            if gone.len() == parted.count() {
                return Err(ModelError::needs_fusion("Trimming all of a surface body away"));
            }
            let left = Arc::new(sure_of(parted.only(|part| !gone.contains(&part))?)?);
            self.replace(&id, left_to_right(&left));
        }
        Ok(())
    }

    fn extend(&mut self, e: &mut Extend) -> Result<()> {
        let distance = self.value(&e.distance);
        let found = self.edges(&mut e.edges)?;
        let Some((body, _)) = found.first().cloned() else {
            return Err(ModelError::model("There is no edge for the surface to go on at."));
        };
        if found.iter().any(|(b, _)| b.id != body.id) {
            return Err(ModelError::model("The edges of an extend have to be of one body."));
        }
        if body.solid.open.is_none() || found.iter().any(|(b, e)| b.brep().edges[*e].rim.is_none()) {
            return Err(ModelError::model("A surface only goes on at a free edge, one that has a single face."));
        }
        match e.going {
            surfacing::Going::Natural if distance < 0.0 => {
                return Err(ModelError::model("A surface can only be made larger by a distance above zero."));
            }
            surfacing::Going::Tangent if distance < 0.0 => {
                return Err(ModelError::needs_fusion("A surface that goes on backwards"));
            }
            _ => {}
        }
        if distance.abs() < 1e-7 {
            return Ok(());
        }
        let brep = body.brep();
        let mut edges: Vec<u32> = found.iter().map(|(_, e)| *e as u32).collect();
        if e.chain {
            edges = mahito_kernel::tangent_chain(brep, &edges);
            edges.retain(|e| brep.edges[*e as usize].rim.is_some());
        }
        let named = edges.iter().enumerate().map(|(i, e)| (*e, self.label(&format!("on:{i}")))).collect::<Vec<_>>();
        let going = match e.going {
            surfacing::Going::Natural => Going::On,
            surfacing::Going::Tangent => Going::Straight,
            surfacing::Going::Perpendicular => Going::Square,
        };
        let solid = extended(&mut self.model.registry, brep, &named, distance, going, e.aligned)?;
        self.replace(&body.id, vec![Lump::new(Arc::new(solid))]);
        Ok(())
    }
}

/// The pieces of a surface body, as Fusion gives out their names: from where x is least.
fn left_to_right(solid: &Arc<Solid>) -> Vec<Lump> {
    let mut all = lumps(solid);
    all.sort_by(|a, b| a.solid.bounds().min.x.total_cmp(&b.solid.bounds().min.x));
    all
}

fn along(leg: &Leg, t: f64) -> V3 {
    match *leg {
        Leg::Line { a, b } => a.lerp(b, t),
        Leg::Arc { c, z, a, sweep } => Frame::rotation(c, z, sweep * t).point(a),
    }
}
