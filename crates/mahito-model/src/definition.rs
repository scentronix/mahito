//! What there is to a feature itself, to compare it with what it was before.

use serde_json::Value as Json;

use crate::datum::{By, Datum, PointRef, VertexRef};
use crate::doc::{
    Area, AxisRef, Chamfer, Circular, Combine, EdgeRef, EdgeSet, Extent, Extrude, FaceRef, Far, Feature, Fillet, Hole,
    Joint, JointEnd, Loft, Mirror, Occurrence, PathPattern, PathRef, Plane, PlaneRef, ProfileRef, Rectangular, Revolve,
    Row, Section, Shell, Side, Spot, Start, Sweep, Target, Thread, Threaded, Through, Until, Way, What,
};
use crate::eval::Model;
use crate::sheet::{Base, Contour, EdgeFlange, FlangeEdge, Hem, Refold, Sheet, Unfold};
use crate::sketch::{Dimension, Entity, Meant, Point, Shape, Sketch};

/// A feature without its dimensions, and without what only follows from others: where the things it
/// refers to are now.
pub struct Definition {
    /// What each is for, its name and its expression.
    pub quantities: Vec<(&'static str, String, String)>,
    pub rest: Json,
}

impl Definition {
    /// The same feature in two steps. `seen` has the models to look in for what it refers to, each with
    /// the feature's place in the timeline there.
    pub fn both(features: [&Feature; 2], seen: &[(&Model, usize)]) -> [Definition; 2] {
        let hits = features.map(|feature| {
            let mut hits = Vec::new();
            strip(&mut feature.what.clone(), &mut |r, occurrence| {
                hits.extend(r.look(seen, feature.home(), occurrence));
            });
            hits
        });
        let lists = lists(features, seen);
        [0, 1].map(|side| {
            let (mut what, mut quantities) = (features[side].what.clone(), Vec::new());
            if let Some(bodies) = what.participants_mut() {
                bodies.clone_from(&lists[side]);
            }
            what.visit(&mut |role, _, q| {
                let q = std::mem::take(q);
                quantities.push((role, q.name, q.expression));
            });
            let mut meant = hits[side].iter().enumerate().map(|(i, own)| meant(own, hits[1 - side].get(i)?));
            strip(&mut what, &mut |r, _| r.settle(&mut meant));
            Definition { quantities, rest: serde_json::to_value(what).unwrap_or_default() }
        })
    }
}

/// The bodies that both keep to, without the pieces that a list only has as an earlier feature has cut them off
/// since. None if one of them is from before every feature had a list: that says nothing of a change.
fn lists(features: [&Feature; 2], seen: &[(&Model, usize)]) -> [Option<Vec<String>>; 2] {
    let [Some(was), Some(now)] = features.map(|feature| feature.what.participants()) else { return [None, None] };
    let own = |list: &Vec<String>| {
        let follows = |id: &String| {
            let cut_off = |model: &Model| model.doc.origins().of(id).skip(1).any(|of| list.iter().any(|id| id == of));
            seen.iter().filter(|(model, _)| cut_off(model)).count() == 1
        };
        Some(list.iter().filter(|id| !follows(id)).cloned().collect())
    };
    [own(was), own(now)]
}

/// What a reference finds in a model.
struct Hit {
    /// How many go by the name it has for it. None if it was found by its place.
    named: usize,
    which: String,
}

/// What a reference means, in the model that tells best whether it is what the other step's means: where
/// a name finds it for both, before one where only its place does for one. Something else can lie there
/// now. Of those, one that has several by that name: where one is left, a reference to another finds it
/// too. Then the later model. None if no model has both, and they are compared as they are.
fn meant(own: &[Option<Hit>], other: &[Option<Hit>]) -> Option<String> {
    let both = own.iter().zip(other).enumerate().filter_map(|(k, (p, q))| Some((k, p.as_ref()?, q.as_ref()?)));
    let sure = |p: &Hit, q: &Hit| {
        let names = usize::from(p.named > 0) + usize::from(q.named > 0);
        (names, names == 2 && p.named.max(q.named) > 1)
    };
    let best = both.min_by_key(|(k, p, q)| (std::cmp::Reverse(sure(p, q)), *k));
    best.map(|(k, own, _)| format!("{} in {k}", own.which))
}

enum Reference<'a> {
    Face(&'a mut FaceRef),
    Edge(&'a mut EdgeRef),
    Vertex(&'a mut VertexRef),
    Profiles(&'a mut [ProfileRef]),
}

impl Reference<'_> {
    /// What each finds, in each of the models.
    fn look(&self, seen: &[(&Model, usize)], component: &str, occurrence: Option<&str>) -> Vec<Vec<Option<Hit>>> {
        let hit = |(named, which)| Hit { named, which };
        match self {
            Reference::Face(r) => {
                vec![seen.iter().map(|(model, i)| model.which_face(*i, component, occurrence, r).map(hit)).collect()]
            }
            Reference::Edge(r) => {
                vec![seen.iter().map(|(model, i)| model.which_edge(*i, component, occurrence, r).map(hit)).collect()]
            }
            Reference::Vertex(r) => {
                vec![seen.iter().map(|(model, i)| model.which_vertex(*i, component, occurrence, r).map(hit)).collect()]
            }
            Reference::Profiles(refs) => {
                let found: Vec<_> = seen.iter().map(|(model, _)| model.meant(refs).unwrap_or_default()).collect();
                let hit = |i: usize, all: &Vec<Meant>| {
                    let region = all.get(i)?.0.first()?;
                    let named = usize::from(region.curves.iter().any(|curve| refs[i].curves.contains(curve)));
                    Some(Hit { named, which: format!("{} {}", region.inside.x, region.inside.y) })
                };
                (0..refs.len()).map(|i| found.iter().map(|all| hit(i, all)).collect()).collect()
            }
        }
    }

    /// Leaves only what each means, if that is known. For a part of a body that goes before what it is
    /// called, which something earlier can change as well.
    fn settle(self, meant: &mut impl Iterator<Item = Option<String>>) {
        match self {
            Reference::Face(FaceRef { face, at, beside, among }) => {
                if let Some(which) = meant.next().flatten() {
                    (*face, *at, *beside, *among) = (which, [0.0; 3], Vec::new(), None);
                }
            }
            Reference::Edge(EdgeRef { between, at, beside, among, heading }) => {
                if let Some(which) = meant.next().flatten() {
                    *between = [which, String::new()];
                    (*at, *beside, *among, *heading) = ([0.0; 3], Vec::new(), None, None);
                }
            }
            Reference::Vertex(VertexRef { corner, at, among }) => {
                if let Some(which) = meant.next().flatten() {
                    (*corner, *at, *among) = (vec![which], [0.0; 3], None);
                }
            }
            // Regions that all of the same curves bound are told apart by where they are.
            Reference::Profiles(refs) => {
                for ProfileRef { sketch: _, curves: _, loops, at, hung } in refs {
                    *hung = None;
                    if let Some(which) = meant.next().flatten() {
                        (*loops, *at) = (vec![vec![which]], [0.0; 2]);
                    }
                }
            }
        }
    }
}

/// Whether a feature refers to a side by the names of several curves that make it, as only the fifth format has.
pub(crate) fn names_long_sides(what: &What) -> bool {
    let long = |names: &[String]| names.iter().any(|name| name.contains('+'));
    let read = |row: &Row| matches!(&row.way, Way::Read(sides) if long(sides));
    let mut found = matches!(what, What::Rectangular(p) if p.rows().any(read));
    strip(&mut what.clone(), &mut |reference, _| {
        found |= match reference {
            Reference::Face(r) => r.face.contains('+') || long(&r.beside),
            Reference::Edge(r) => long(&r.between) || long(&r.beside),
            Reference::Vertex(r) => long(&r.corner),
            Reference::Profiles(_) => false,
        }
    });
    found
}

/// Takes out what follows from something else, and shows each reference to `visit`, with the occurrence
/// it is in. Those of which there can be more or fewer come last, for the others to keep their places.
///
/// Every field is named here, also those that stay, so that a new one does not compile until somebody
/// has said whether it follows from something else.
fn strip(what: &mut What, visit: &mut dyn FnMut(Reference, Option<&str>)) {
    match what {
        What::Sketch(Sketch {
            plane,
            frame,
            points,
            curves,
            constraints: _,
            dimensions,
            edges,
            lacks,
            turned,
            regrouped,
            next,
        }) => {
            self::plane(plane, visit);
            *frame = None;
            let follows =
                curves.iter().filter(|c| c.projected.is_some()).flat_map(|c| c.shape.points().into_iter().cloned());
            let follows: Vec<String> = follows.collect();
            points.retain(|p| !follows.contains(&p.id));
            for Point { id: _, at, fixed: _ } in points {
                *at = [0.0; 2];
            }
            for Entity { id: _, shape, construction: _, fixed: _, projected, turned, face, ahead, stands_in } in curves
            {
                // Which way it runs in Fusion is not what was drawn.
                (*turned, *ahead, *stands_in) = (false, None, false);
                match shape {
                    Shape::Circle { centre: _, radius } => *radius = 0.0,
                    Shape::Ellipse { centre: _, ends: _, major, minor }
                    | Shape::EllipseArc { centre: _, start: _, end: _, major, minor } => {
                        // Below zero it goes round the other way.
                        (*major, *minor) = ([0.0; 2], minor.signum());
                    }
                    Shape::Spline { points: _, closed: _ }
                    | Shape::ControlSpline { points: _, degree: _, knots: _ } => {}
                    Shape::Line { start: _, end: _ } | Shape::Arc { centre: _, start: _, end: _ } => {}
                }
                if projected.is_some() {
                    // Of the kind that its edge has.
                    *shape = Shape::Spline { points: Vec::new(), closed: false };
                }
                projected.iter_mut().for_each(|edge| visit(Reference::Edge(edge), None));
                face.iter_mut().for_each(|face| visit(Reference::Face(face), None));
            }
            for Dimension { value: _, measure: _, on: _, text, way } in dimensions {
                (*text, *way) = ([0.0; 2], None);
            }
            (*edges, *lacks, *turned, *regrouped, *next) = (None, Vec::new(), false, false, 0);
        }
        What::Plane(Plane { from, offset: _ }) => self::plane(from, visit),
        What::Datum(Datum { by }) => datum(by, visit),
        What::Extrude(Extrude {
            home: _,
            profiles,
            faces,
            open: _,
            thin: _,
            operation: _,
            start,
            extent,
            bodies: _,
            joined: _,
            forward: _,
        }) => {
            match start {
                Some(Start::On(until)) => self::until(until, visit),
                Some(Start::Offset(_)) | None => {}
            }
            match extent {
                Extent::To { until, taper: _ } => self::until(until, visit),
                Extent::Sides { one, two } => {
                    for Side { end, taper: _ } in [one, two] {
                        match end {
                            Far::To(until) => self::until(until, visit),
                            Far::Distance(_) | Far::All {} => {}
                        }
                    }
                }
                Extent::Distance { .. } | Extent::Symmetric { .. } | Extent::All { .. } => {}
            }
            areas(faces, visit);
            visit(Reference::Profiles(profiles), None)
        }
        What::Revolve(Revolve {
            home: _,
            profiles,
            faces,
            axis,
            operation: _,
            angle: _,
            against: _,
            to,
            symmetric: _,
            forward: _,
            bodies: _,
            joined: _,
        }) => {
            to.iter_mut().for_each(|to| target(to, visit));
            self::axis(axis, visit);
            areas(faces, visit);
            visit(Reference::Profiles(profiles), None);
        }
        What::Sweep(Sweep {
            profiles,
            path,
            operation: _,
            one: _,
            against: _,
            two: _,
            twist: _,
            taper: _,
            parallel: _,
            bodies: _,
            joined: _,
            forward: _,
        }) => {
            visit(Reference::Profiles(profiles), None);
            for leg in path {
                self::leg(leg, visit);
            }
        }
        What::Loft(Loft { sections, operation: _, closed: _, bodies: _ }) => {
            for Section { through, end: _ } in sections {
                match through {
                    Through::Profiles(profiles) => visit(Reference::Profiles(profiles), None),
                    Through::Face(face) => visit(Reference::Face(face), None),
                    Through::Point(_) => {}
                }
            }
        }
        What::Hole(Hole { sketch: _, points: _, diameter: _, tip: _, depth: _, head: _, thread, bodies: _ }) => {
            thread.iter_mut().for_each(self::thread);
        }
        What::Thread(Threaded { faces, thread, inside: _, end: _ }) => {
            self::thread(thread);
            faces.iter_mut().for_each(|face| visit(Reference::Face(face), None));
        }
        What::Fillet(Fillet { sets }) | What::Chamfer(Chamfer { sets }) => {
            for EdgeSet { edges, size: _, second: _, chain: _ } in sets {
                edges.iter_mut().for_each(|edge| visit(Reference::Edge(edge), None));
            }
        }
        What::Shell(Shell { faces, bodies: _, thickness: _ }) => {
            faces.iter_mut().for_each(|face| visit(Reference::Face(face), None));
        }
        What::Combine(Combine { target: _, tools: _, operation: _, keep: _ }) => {}
        What::Mirror(Mirror { what: _, plane, combine: _ }) => self::plane(plane, visit),
        What::Rectangular(Rectangular { what: _, one, two, whole: _, without: _ }) => {
            for Row { axis, count: _, distance: _, way, symmetric: _ } in
                [Some(one), two.as_mut()].into_iter().flatten()
            {
                *way = Way::Drawn;
                self::axis(axis, visit);
            }
        }
        What::Circular(Circular {
            what: _,
            axis,
            count: _,
            angle: _,
            symmetric: _,
            forward: _,
            without: _,
            impossible,
        }) => {
            *impossible = false; // It follows from the angle.
            self::axis(axis, visit);
        }
        What::Along(PathPattern { what: _, path, count: _, distance: _, whole: _, symmetric: _, turned: _ }) => {
            path.iter_mut().for_each(|r| leg(r, visit));
        }
        What::Sheet(sheet) => match sheet {
            Sheet::Base(Base { profiles, side: _ }) => visit(Reference::Profiles(profiles), None),
            Sheet::Contour(Contour { sketch: _, curves: _, side: _, reach: _, radius: _ }) => {}
            Sheet::Unfold(Unfold { still, bends }) => {
                visit(Reference::Face(still), None);
                bends.iter_mut().flatten().for_each(|face| visit(Reference::Face(face), None));
            }
            Sheet::Refold(Refold { unfold: _ }) => {}
            Sheet::Hem(Hem { edge, shape: _, position: _, flipped: _ }) => visit(Reference::Edge(edge), None),
            Sheet::Edge(EdgeFlange {
                edges,
                distance: _,
                angle: _,
                position: _,
                datum: _,
                flipped: _,
                mitred: _,
                radius: _,
            }) => {
                for FlangeEdge { edge, width: _ } in edges {
                    visit(Reference::Edge(edge), None);
                }
            }
        },
        What::Occurrence(Occurrence { places: _, number: _, transform: _, placed: _, grounded: _, pins }) => {
            // Which joints a pin counts for takes both documents to say.
            pins.clear();
        }
        What::Joint(Joint { one, two, motion: _, offset: _, angle: _, flip: _, carries: _ }) => {
            for JointEnd { occurrence, on, centred } in [one, two] {
                *centred = false;
                match on {
                    Spot::Face(face) => visit(Reference::Face(face), occurrence.as_deref()),
                    Spot::Edge(edge) => visit(Reference::Edge(edge), occurrence.as_deref()),
                    Spot::Point(PointRef::Vertex(vertex)) => {
                        visit(Reference::Vertex(vertex), occurrence.as_deref());
                    }
                    Spot::Point(PointRef::Origin(_) | PointRef::Sketch(_) | PointRef::Feature(_)) => {}
                }
            }
        }
    }
}

/// The number only counts, and Fusion can count otherwise.
fn thread(Thread { of: _, designation: _, class: _, left: _, number, reach: _ }: &mut Thread) {
    *number = 0;
}

fn areas(faces: &mut [Area], visit: &mut dyn FnMut(Reference, Option<&str>)) {
    for Area { face, round } in faces {
        round.clear();
        visit(Reference::Face(face), None);
    }
}

fn until(
    Until { what, offset: _, chained: _, last: _, hint: _ }: &mut Until,
    visit: &mut dyn FnMut(Reference, Option<&str>),
) {
    target(what, visit);
}

fn target(what: &mut Target, visit: &mut dyn FnMut(Reference, Option<&str>)) {
    match what {
        Target::Plane(r) => plane(r, visit),
        Target::Face(face) => visit(Reference::Face(face), None),
        Target::Vertex(vertex) => visit(Reference::Vertex(vertex), None),
        Target::Body(_) => {}
    }
}

fn plane(r: &mut PlaneRef, visit: &mut dyn FnMut(Reference, Option<&str>)) {
    match r {
        PlaneRef::Origin(_) | PlaneRef::Feature(_) => {}
        PlaneRef::Face(face) => visit(Reference::Face(face), None),
    }
}

fn axis(r: &mut AxisRef, visit: &mut dyn FnMut(Reference, Option<&str>)) {
    match r {
        AxisRef::Origin(_) | AxisRef::Line(_) | AxisRef::Feature(_) => {}
        AxisRef::Edge(edge) => visit(Reference::Edge(edge), None),
        AxisRef::Face(face) => visit(Reference::Face(face), None),
    }
}

fn point(r: &mut PointRef, visit: &mut dyn FnMut(Reference, Option<&str>)) {
    match r {
        PointRef::Origin(_) | PointRef::Sketch(_) | PointRef::Feature(_) => {}
        PointRef::Vertex(vertex) => visit(Reference::Vertex(vertex), None),
    }
}

fn leg(r: &mut PathRef, visit: &mut dyn FnMut(Reference, Option<&str>)) {
    match r {
        PathRef::Curve(_) => {}
        PathRef::Edge(edge) => visit(Reference::Edge(edge), None),
    }
}

fn datum(by: &mut By, visit: &mut dyn FnMut(Reference, Option<&str>)) {
    match by {
        By::Through { plane, point } => {
            self::plane(plane, visit);
            self::point(point, visit);
        }
        By::Angle { line, angle: _, plane } | By::Piercing { line, plane } => {
            axis(line, visit);
            self::plane(plane, visit);
        }
        By::Middle { one, two } | By::Crossing { one, two } => {
            for r in [one, two] {
                self::plane(r, visit);
            }
        }
        By::Tangent { face, angle: _, plane } => {
            visit(Reference::Face(face), None);
            self::plane(plane, visit);
        }
        By::Touching { face, point } | By::Normal { face, point, bare: _ } => {
            visit(Reference::Face(face), None);
            self::point(point, visit);
        }
        By::Points { one, two, three } => {
            for r in [one, two, three] {
                self::point(r, visit);
            }
        }
        By::Lines { one, two } | By::Meeting { one, two } => {
            for r in [one, two] {
                self::axis(r, visit);
            }
        }
        By::Across { curve, at: _ } | By::Part { curve, at: _ } | By::Centre { curve } => leg(curve, visit),
        By::Round { face } | By::About { face, angle: _ } => visit(Reference::Face(face), None),
        By::Along { line } => axis(line, visit),
        By::Between { one, two } => {
            for r in [one, two] {
                self::point(r, visit);
            }
        }
        By::At { point } => self::point(point, visit),
        By::Corner { one, two, three } => {
            for r in [one, two, three] {
                self::plane(r, visit);
            }
        }
    }
}
