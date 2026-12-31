//! Works a document out: from parameters to values, sketches to profiles, features to bodies.

use std::cell::{LazyCell, OnceCell};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Arc, OnceLock};

use mahito_kernel::blend::Pick;
use mahito_kernel::build::{Curve, profile_contains};
use mahito_kernel::curves::{Drawn, JOIN, Oval, Stretch};
use mahito_kernel::{
    self as kernel, Blend, Blending, Bounds, Brep, Cap, EdgeCurve, Ends, Face, Flat, Frame, Keep, KernelError, Leave,
    Leg, Loop, Op, Patch, Path, Profile, Registry, Run, Slab, Solid, Stop, Surface, UNKNOWN, United, Upto, V2, V3,
    Ways, between, combine, opening, prism, resize, revolve, sew, shell, sweep, tangent_chain, upto, v2, v3,
};

use crate::datum::VertexRef;
use crate::doc::*;
use crate::place::{Axes, middle};
use crate::sheet::{Length, Rule};
use crate::sketch::{Entity, Found, Meant, REGROUPED, Shape, Sketch};
use crate::thread::measures;
use crate::units::{Kind, evaluate};

mod again;
mod along;
mod chain;
pub use chain::Drive;
mod apart;
mod areas;
mod datum;
mod parting;
mod parts;
mod pattern;
mod runs;
mod sheet;
mod spans;
mod stops;
mod turns;
mod until;
mod walls;
pub(crate) use sheet::Unrolled;
pub use sheet::{BendLine, FlatPattern, bends};

pub(crate) use again::Again;
pub use datum::{axis_way, find_vertex, origin_seat, vertex_ref};
pub(crate) use pattern::Course;

/// Why a document, or a change to one, does not work out.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelError {
    pub code: &'static str,
    pub message: String,
    /// The feature that failed.
    pub feature: Option<String>,
    /// Whether Fusion makes the feature all the same, and only warns.
    pub warning: bool,
    /// What can be done about it, if that is not the same for every error with this code.
    pub way: Option<Way>,
}

/// What helps where Mahito's own modeller stops. How a script does it is not told here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Have the rule trim two bends that meet.
    TrimBends,
    /// Draw every line of a contour from the end of the one before it.
    HeadToTail,
    /// Put a flange on each sheet with a feature of its own.
    InTurns,
    /// Measure a wall that is folded right back from the tangent of its bend.
    TangentHeight,
    /// Begin a hem at the edge or tangent to its side.
    HemPosition,
    /// Refold a part that is still unfolded.
    RefoldFirst,
    /// Take the flat pattern without what stands in its way.
    PlainSheet,
    /// Change its measures, or make the part in Fusion.
    OtherSheet,
}

impl ModelError {
    pub fn new(code: &'static str, message: impl Into<String>) -> ModelError {
        ModelError { code, message: message.into(), feature: None, warning: false, way: None }
    }

    /// The same error with what can be done about it.
    fn way(self, way: Way) -> ModelError {
        ModelError { way: self.way.or(Some(way)), ..self }
    }

    /// This kernel cannot do it; Fusion may.
    pub fn needs_fusion(what: &str) -> ModelError {
        ModelError::new("NEEDS_FUSION", format!("{what} is not something Mahito's own kernel can do."))
    }

    pub(crate) fn model(message: impl Into<String>) -> ModelError {
        ModelError::new("MODEL_ERROR", message)
    }
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.feature {
            Some(feature) => write!(f, "{feature}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl From<KernelError> for ModelError {
    fn from(error: KernelError) -> ModelError {
        match error {
            KernelError::Unsupported(what) => ModelError::needs_fusion(&what),
            KernelError::Impossible(why) => ModelError::model(why),
            KernelError::Broken(why) => ModelError::new(
                "NEEDS_FUSION",
                format!("Mahito's own kernel could not work out a clean result here. {why}"),
            ),
        }
    }
}

type Result<T> = std::result::Result<T, ModelError>;

/// A solid body, in its component's coordinates.
#[derive(Debug)]
pub struct Body {
    /// The feature that made it, and which of that feature's bodies it is: `f2:0`.
    pub id: String,
    pub component: String,
    pub solid: Arc<Solid>,
    pub(crate) brep: Boundary,
}

/// The exact boundary of a solid, once somebody has asked for it.
type Boundary = Arc<OnceLock<Arc<Brep>>>;

/// A solid in one piece, or with cavities.
#[derive(Clone, Debug)]
pub(crate) struct Lump {
    pub solid: Arc<Solid>,
    brep: Boundary,
}

impl Lump {
    pub fn new(solid: Arc<Solid>) -> Lump {
        Lump { solid, brep: Boundary::default() }
    }

    fn brep(&self) -> &Arc<Brep> {
        self.brep.get_or_init(|| Arc::new(Brep::of(&self.solid)))
    }
}

/// What takes the time in working a feature out. All that the result depends on is in it.
#[derive(Debug)]
enum Job {
    Combined(Arc<Solid>, Arc<Solid>, Op),
    United(Vec<Arc<Solid>>),
    Blended(Arc<Solid>, Blending),
    /// With these faces left open, and walls this thick.
    Hollowed(Arc<Solid>, Vec<usize>, f64),
    /// With these cylinders at this radius.
    Resized(Arc<Solid>, Vec<usize>, f64),
    /// The solid itself, for its exact boundary.
    Measured(Arc<Solid>),
}

impl Job {
    fn is_exactly(&self, other: &Job) -> bool {
        match (self, other) {
            (Job::Combined(a, b, op), Job::Combined(c, d, other)) => op == other && b.is_exactly(d) && a.is_exactly(c),
            (Job::United(parts), Job::United(others)) => {
                parts.len() == others.len() && parts.iter().zip(others).all(|(a, b)| a.is_exactly(b))
            }
            (Job::Blended(a, how), Job::Blended(b, other)) => how.is_exactly(other) && a.is_exactly(b),
            (Job::Hollowed(a, faces, t), Job::Hollowed(b, others, u))
            | (Job::Resized(a, faces, t), Job::Resized(b, others, u)) => {
                faces == others && t.is_exactly(u) && a.is_exactly(b)
            }
            (Job::Measured(a), Job::Measured(b)) => a.is_exactly(b),
            _ => false,
        }
    }
}

/// A job that is done.
#[derive(Debug)]
pub(crate) struct Made {
    job: Job,
    solid: Arc<Solid>,
    lumps: OnceLock<Vec<Lump>>,
}

impl Made {
    fn lumps(&self) -> &[Lump] {
        self.lumps.get_or_init(|| lumps(&self.solid))
    }
}

fn lumps(solid: &Arc<Solid>) -> Vec<Lump> {
    let several = solid.parted().map(|parts| parts.into_iter().map(|part| Lump::new(Arc::new(part))).collect());
    several.unwrap_or_else(|| vec![Lump::new(solid.clone())])
}

impl Body {
    pub(crate) fn new(id: String, component: &str, lump: Lump) -> Body {
        Body { id, component: component.to_owned(), solid: lump.solid, brep: lump.brep }
    }

    pub fn brep(&self) -> &Arc<Brep> {
        self.brep.get_or_init(|| Arc::new(Brep::of(&self.solid)))
    }
}

/// What a feature came to.
#[derive(Clone, Debug, Default)]
pub struct Output {
    /// A sketch's plane, or where an occurrence was put. Of what is there for construction, x of a plane is
    /// the direction Fusion gives it, z of an axis the way it goes, and a point only has a place.
    pub frame: Option<Frame>,
    /// A plane parallel to a face as it was before the fifth format, for the sketches of that time. They have to
    /// stay the same to the last bit, and the axes of a face come to other bits.
    pub(crate) older: Option<Frame>,
    /// The bodies it made or changed.
    pub bodies: Vec<String>,
    /// The solids it added or took away, for patterns to repeat.
    pub(crate) tools: Vec<Tool>,
    /// The way each row of a rectangular pattern goes, also of one that is suppressed.
    pub(crate) courses: Vec<Course>,
    /// The threads it made, and the copies of threads.
    pub(crate) threads: Vec<ThreadPlace>,
    /// What it rolled out flat.
    pub(crate) unrolled: Option<Unrolled>,
    /// Of a joint: where it is on its second part, and where its first stands to that at rest, and as it is driven.
    pub(crate) tie: Option<[Frame; 3]>,
    /// Points along the edges round the face a sketch came with that it has no curve for, because they have no formula.
    pub(crate) unseen: Vec<Vec<V3>>,
}

/// Where a thread is in its component. It is on faces, and only becomes shorter: what is made anew where some of it
/// was cut off is plain, though it can be as wide and in line with it.
#[derive(Clone, Debug)]
pub struct ThreadPlace {
    pub component: String,
    /// The feature the thread is of, also for a copy.
    pub thread: String,
    /// The names of the faces it is on.
    pub(crate) faces: Vec<String>,
    pub inside: bool,
    pub radius: f64,
    /// A point on its axis, the way that goes, and from where to where along it the thread is.
    pub at: V3,
    pub way: V3,
    pub from: f64,
    pub to: f64,
}

impl ThreadPlace {
    /// The same on a copy of its faces, which have this after their names.
    fn copied(&self, by: &Frame, mark: &str) -> ThreadPlace {
        let faces = self.faces.iter().map(|name| format!("{name}{mark}")).collect();
        ThreadPlace { faces, at: by.point(self.at), way: by.dir(self.way), ..self.clone() }
    }

    fn has(&self, label: &str) -> bool {
        self.faces.iter().any(|name| alike(name, label))
    }

    /// From where to where the faces of a body on this cylinder go, each with its name.
    fn round<'a>(&self, body: &'a Body) -> Vec<(&'a str, f64, f64)> {
        let brep = body.brep();
        let on = |f: usize| {
            let Surface::Cylinder { o, axis, r } = *brep.surface(f) else { return false };
            let off = o - self.at;
            (r - self.radius).abs() < 1e-6
                && axis.cross(self.way).len() < 1e-6
                && (off - self.way * off.dot(self.way)).len() < 1e-6
                && brep.solid.faces[brep.faces[f].source as usize].flip == self.inside
        };
        let range = |f: usize| {
            let (low, high) = along(brep, f, self.at, self.way);
            (&**brep.label(f), low, high)
        };
        (0..brep.faces.len()).filter(|f| on(*f)).map(range).collect()
    }

    /// What is left of it, on the bodies of its component. Of `all` threads the faces are not plain.
    fn left(self, all: &[ThreadPlace], bodies: &[Arc<Body>]) -> Vec<ThreadPlace> {
        let own = bodies.iter().filter(|b| b.component == self.component);
        let round: Vec<_> = own.flat_map(|b| self.round(b)).collect();
        let on = round.iter().filter(|(name, ..)| self.has(name));
        let ends = |(low, high): (f64, f64), (_, a, b): &(&str, f64, f64)| (low.min(*a), high.max(*b));
        let (low, high) = on.fold((f64::INFINITY, f64::NEG_INFINITY), ends);
        let mut left = vec![(self.from.max(low), self.to.min(high))];
        let threaded = |name: &str| all.iter().any(|w| w.component == self.component && w.has(name));
        for (_, low, high) in round.iter().filter(|(name, ..)| !threaded(name)) {
            left = left.into_iter().flat_map(|(from, to)| [(from, to.min(*low)), (from.max(*high), to)]).collect();
        }
        left.retain(|(from, to)| to - from > 1e-6);
        left.into_iter().map(|(from, to)| ThreadPlace { from, to, ..self.clone() }).collect()
    }
}

/// The state of the model after a feature.
#[derive(Clone, Debug, Default)]
pub(crate) struct Step {
    pub bodies: Vec<Arc<Body>>,
    /// Where each occurrence is, in its parent.
    pub places: BTreeMap<String, Frame>,
    /// The pieces that have been cut off so far, also those that something took away since.
    pub split_off: BTreeSet<String>,
    /// The threads there are, in the order they were made.
    pub threads: Vec<ThreadPlace>,
    pub output: Output,
    /// Why the feature could not be worked out. The model goes on without it.
    pub issue: Option<ModelError>,
    /// How many lines the registry knew after it.
    pub lines: usize,
    /// It lacks its bodies and places, because it was read from a file.
    pub bare: bool,
    pub made: Vec<Arc<Made>>,
}

/// A solid as the recipe it is built from, so that a copy elsewhere is built anew and not bent.
#[derive(Clone, Debug)]
pub(crate) struct Tool {
    pub shape: Recipe,
    pub operation: Operation,
    /// The bodies it keeps to, of those that are there. Missing: all of them.
    pub bodies: Option<Vec<String>>,
    /// Whether it is the first of those that were put to work together, and the bodies of their own that they
    /// came to.
    pub first: bool,
    pub own: Vec<Own>,
    /// For a copy: the feature it repeats, and the how manieth copy it is.
    pub copy: Option<(String, usize)>,
}

impl Tool {
    /// Whether an edge can run another way than up to 0.1.4, as far as that can be told without making it. Of what is
    /// joined or is in common with a body it is taken for granted, as it depends on the faces that meet.
    fn may_run_otherwise(&self) -> bool {
        let (Recipe::Prism { ends, .. } | Recipe::Turned { ends, .. } | Recipe::Swept { ends, .. }) = &self.shape
        else {
            return false;
        };
        let Ways::Settled(runs) = &ends.ways else { return false };
        match self.operation {
            Operation::New => runs.iter().any(|run| run.left != (ends.ranks[0] > 0)),
            Operation::Cut => false,
            Operation::Join | Operation::Intersect => !runs.is_empty(),
        }
    }
}

/// A body as it was when it was made, or cut off another.
#[derive(Clone, Debug)]
pub(crate) struct Own {
    pub body: String,
    pub faces: Vec<String>,
}

#[derive(Clone, Debug)]
pub(crate) enum Recipe {
    Prism {
        plane: Frame,
        profile: Profile,
        from: f64,
        to: f64,
        taper: f64,
        ends: Ends,
    },
    Turned {
        axis: Frame,
        profile: Profile,
        start: f64,
        sweep: f64,
        ends: Ends,
        /// The way y points in a sketch on its flat sides. It also says where the round ones begin to count
        /// angles, see `Face::up`. Zero: they are as they come.
        up: V3,
        /// Of what turns both ways each side ranks over those of the curves after it, or with -1 of those before it.
        /// 0 if they all rank the same.
        order: i32,
    },
    /// `at` is how far along the path the profile is.
    Swept {
        plane: Frame,
        profile: Profile,
        path: Path,
        at: f64,
        ends: Ends,
    },
    Lofted {
        patches: Vec<Patch>,
        caps: Vec<Cap>,
    },
    /// No solid, but something to do to those that are there.
    Again {
        what: Again,
    },
    /// Between two planes that may slant, along `run`. See [`between`]. `up` is the way it was extruded.
    Between {
        plane: Frame,
        run: V3,
        up: V3,
        profile: Profile,
        taper: f64,
        base: Flat,
        top: Flat,
        ends: Ends,
    },
    /// A sweep that goes past something, cut off there. See [`upto`].
    Upto {
        whole: Box<Recipe>,
        stop: Stop,
        how: Upto,
    },
    /// Walls that lean and come apart on the way. See [`opening`].
    Opening {
        plane: Frame,
        slabs: Vec<Slab>,
        slope: f64,
        ends: Ends,
    },
    /// One solid without others.
    Without {
        whole: Box<Recipe>,
        less: Vec<Recipe>,
    },
}

impl Recipe {
    fn build(&self, registry: &mut Registry) -> Result<Solid> {
        let mut solid = match self {
            Recipe::Prism { plane, profile, from, to, taper, ends } => {
                prism(registry, plane, profile, *from, *to, *taper, ends)?
            }
            Recipe::Turned { axis, profile, start, sweep, ends, up, order } => {
                let mut solid = revolve(registry, axis, profile, *start, *sweep, ends)?;
                if *up != V3::ZERO {
                    for face in &mut solid.faces {
                        face.up = if face.surface.is_plane() { *up } else { up.cross(axis.z) };
                    }
                }
                if *order != 0 {
                    let count = profile.curves().count() as i32;
                    for face in &mut solid.faces {
                        let side = profile.curves().position(|(_, label)| *label == face.label);
                        face.rank = side.map_or(face.rank * count, |i| -order * i as i32);
                    }
                }
                solid
            }
            Recipe::Swept { plane, profile, path, at, ends } => sweep(registry, plane, profile, path, *at, ends)?,
            Recipe::Lofted { patches, caps } => {
                let mut solid = sew(registry, patches, caps).map_err(|e| match e {
                    // Fusion makes some of these, and of others a part.
                    KernelError::Impossible(_) => {
                        KernelError::Unsupported("A loft whose sides turn back or run through each other".into())
                    }
                    e => e,
                })?;
                // The edges between its sides and the axis of a cylinder go from the first section to the last.
                let run = caps.first().map_or(V3::ZERO, |cap| cap.plane.n);
                for face in solid.faces.iter_mut().filter(|f| f.rank == 0) {
                    face.run = run;
                    if let Surface::Cylinder { axis, .. } = &mut face.surface
                        && axis.dot(run) < 0.0
                    {
                        *axis = -*axis;
                    }
                }
                solid
            }
            Recipe::Again { .. } => Solid::default(),
            Recipe::Between { plane, run, up, profile, taper, base, top, ends } => {
                let mut solid = between(registry, (plane, *run), profile, *taper, [base, top], ends)?;
                let sides = solid.faces.len() - 2;
                let mut curves = profile.curves();
                for face in &mut solid.faces[..sides] {
                    // Of an arc nobody has looked at which end angles begin.
                    let circle = curves.next().is_some_and(|(c, _)| c.plain().is_some_and(|c| c.is_circle()));
                    face.up = if face.surface.is_plane() {
                        *up
                    } else if circle {
                        face.up
                    } else {
                        V3::ZERO
                    };
                }
                solid
            }
            Recipe::Upto { whole, stop, how } => {
                let whole = whole.build(registry)?;
                let nothing = || ModelError::model("What it goes up to is not over its profile.");
                upto(registry, &whole, stop, how)?.ok_or_else(nothing)?
            }
            Recipe::Opening { plane, slabs, slope, ends } => opening(plane, slabs, *slope, ends)?,
            Recipe::Without { whole, less } => {
                let mut solid = whole.build(registry)?;
                for part in less {
                    solid = combine(&solid, &part.build(registry)?, Op::Difference)?;
                }
                solid
            }
        };
        let ends = match self {
            Recipe::Without { .. } | Recipe::Upto { .. } | Recipe::Lofted { .. } | Recipe::Again { .. } => {
                return Ok(solid);
            }
            Recipe::Prism { ends, .. }
            | Recipe::Turned { ends, .. }
            | Recipe::Swept { ends, .. }
            | Recipe::Between { ends, .. }
            | Recipe::Opening { ends, .. } => ends,
        };
        if ends.laid != [None; 3] {
            for face in &mut solid.faces {
                let which = [2, 1].into_iter().find(|i| face.label == *[&ends.start, &ends.end][i - 1]).unwrap_or(0);
                let flat = face.surface.is_plane();
                match ends.laid[which] {
                    // The two short ends of a wall along open curves have no such rule.
                    _ if which == 0 && flat && walls::is_short(&face.label) => face.up = V3::ZERO,
                    Some(up) if flat => face.up = up,
                    Some(UNKNOWN) => face.up = V3::ZERO,
                    _ => {}
                }
            }
        }
        Ok(solid)
    }

    /// Whether it goes up to something that is not flat, on whichever side of it that is.
    fn finds_its_end(&self) -> bool {
        match self {
            Recipe::Upto { .. } => true,
            Recipe::Without { whole, .. } => whole.finds_its_end(),
            _ => false,
        }
    }

    /// The way an extrusion goes, or the first side of one that goes both ways.
    fn way(&self) -> V3 {
        match self {
            Recipe::Prism { plane, .. } | Recipe::Opening { plane, .. } => plane.z,
            Recipe::Between { run, ends, .. } if ends.start.ends_with(":end") => -*run,
            Recipe::Between { run, .. } => *run,
            Recipe::Upto { how, .. } if how.inside => how.run,
            Recipe::Upto { how, .. } => -how.run,
            Recipe::Without { whole, .. } => whole.way(),
            Recipe::Turned { .. } | Recipe::Swept { .. } | Recipe::Lofted { .. } | Recipe::Again { .. } => V3::ZERO,
        }
    }

    /// The same solid moved, or reflected, with `suffix` on its face labels.
    fn moved(&self, by: &Frame, suffix: &str) -> Recipe {
        let mirrored = by.is_mirrored();
        let mark = |l: &mahito_kernel::Label| -> mahito_kernel::Label { format!("{l}{suffix}").into() };
        // As for a face, see `Solid::moved`.
        let up = |up: V3| by.dir(up) * if mirrored { -1.0 } else { 1.0 };
        let ends = |e: &Ends| Ends {
            start: mark(&e.start),
            end: mark(&e.end),
            ranks: e.ranks,
            ways: match &e.ways {
                Ways::Old => Ways::Old,
                Ways::Settled(runs) => {
                    let moved =
                        |r: &Run| Run { side: mark(&r.side), end: mark(&r.end), left: r.left != mirrored, ..*r };
                    Ways::Settled(runs.iter().map(moved).collect())
                }
            },
            up: up(e.up),
            laid: e.laid.map(|laid| laid.map(|it| if it == UNKNOWN { it } else { up(it) })),
        };
        let relabel = |p: Profile| Profile {
            loops: p.loops.into_iter().map(|l| l.into_iter().map(|(c, label)| (c, mark(&label))).collect()).collect(),
        };
        // A reflected frame is left-handed: turn its y round, and the drawing with it.
        let drawn = |plane: &Frame, profile: &Profile| {
            let moved = by.then(plane);
            if mirrored {
                (Frame { y: -moved.y, ..moved }, profile.mapped(|p| v2(p.x, -p.y), true))
            } else {
                (moved, profile.clone())
            }
        };
        // The edges of a reflection run as those of what it reflects do in the mirror. Those of a turned
        // one do so by turning the other way.
        let swapped = |e: Ends| if mirrored { Ends { ranks: e.ranks.map(|rank| -rank), ..e } } else { e };
        match self {
            Recipe::Prism { plane, profile, from, to, taper, ends: e } => {
                let (plane, profile) = drawn(plane, profile);
                let ends = swapped(ends(e));
                Recipe::Prism { plane, profile: relabel(profile), from: *from, to: *to, taper: *taper, ends }
            }
            Recipe::Turned { axis, profile, start, sweep, ends: e, up: own, order } => {
                let moved = by.then(axis);
                let (axis, sign) = if mirrored { (Frame { y: -moved.y, ..moved }, -1.0) } else { (moved, 1.0) };
                Recipe::Turned {
                    axis,
                    profile: relabel(profile.clone()),
                    start: sign * start,
                    sweep: sign * sweep,
                    ends: ends(e),
                    up: up(*own),
                    order: if mirrored { -order } else { *order },
                }
            }
            Recipe::Swept { plane, profile, path, at, ends: e } => {
                let (plane, profile) = drawn(plane, profile);
                let ends = swapped(ends(e));
                // The names in the path come last in the labels of the sides.
                Recipe::Swept { plane, profile, path: path.moved(by, mark), at: *at, ends }
            }
            Recipe::Lofted { patches, caps } => {
                let sign = if mirrored { -1 } else { 1 };
                let patch = |p: &Patch| Patch { label: mark(&p.label), ..p.moved(by) };
                let cap = |c: &Cap| Cap { label: mark(&c.label), rank: sign * c.rank, ..c.moved(by) };
                Recipe::Lofted { patches: patches.iter().map(patch).collect(), caps: caps.iter().map(cap).collect() }
            }
            Recipe::Again { what } => Recipe::Again { what: what.moved(by) },
            Recipe::Between { plane, run, up: way, profile, taper, base, top, ends: e } => {
                let (plane, profile) = drawn(plane, profile);
                let flat = |f: &Flat| Flat::through(by.point(f.n * f.d), by.dir(f.n));
                Recipe::Between {
                    plane,
                    run: by.dir(*run),
                    up: up(*way),
                    profile: relabel(profile),
                    taper: *taper,
                    base: flat(base),
                    top: flat(top),
                    ends: ends(e),
                }
            }
            Recipe::Upto { whole, stop, how } => Recipe::Upto {
                whole: Box::new(whole.moved(by, suffix)),
                stop: match stop {
                    Stop::Round { surface } => Stop::Round { surface: surface.moved(by) },
                    Stop::Skin { solid } => Stop::Skin { solid: Arc::new(solid.moved(by)) },
                },
                how: Upto {
                    run: by.dir(how.run),
                    start: mark(&how.start),
                    far: mark(&how.far),
                    end: mark(&how.end),
                    ..how.clone()
                },
            },
            Recipe::Opening { plane, slabs, slope, ends: e } => {
                let area = |area: &Profile| relabel(drawn(plane, area).1);
                let slab = |slab: &Slab| Slab { areas: slab.areas.iter().map(area).collect(), ..*slab };
                let (slabs, ends) = (slabs.iter().map(slab).collect(), swapped(ends(e)));
                Recipe::Opening { plane: drawn(plane, &Profile::default()).0, slabs, slope: *slope, ends }
            }
            Recipe::Without { whole, less } => Recipe::Without {
                whole: Box::new(whole.moved(by, suffix)),
                less: less.iter().map(|part| part.moved(by, suffix)).collect(),
            },
        }
    }
}

/// A document and what it evaluates to.
#[derive(Clone, Debug)]
pub struct Model {
    pub doc: Document,
    pub(crate) steps: Vec<Step>,
    registry: Registry,
    pub(crate) values: BTreeMap<String, (f64, Kind)>,
    /// How many features are looked at; none for all of them.
    marker: Option<usize>,
    pub(crate) origin: Option<Arc<Origin>>,
    /// How many of the first steps are still those of the origin.
    pub(crate) unchanged: usize,
    /// Those steps that lack their bodies with them, once somebody has asked for one.
    full: Arc<OnceLock<Vec<Step>>>,
    /// Jobs done before for the feature at the same place in the timeline. One that comes up again to
    /// the last bit has the same result.
    known: Vec<Vec<Arc<Made>>>,
}

/// What a model was when it was worked out from the start.
#[derive(Debug)]
pub(crate) struct Origin {
    /// The document as it was read, and afterwards. Both have the same features.
    pub before: Document,
    /// The patterns whose copies were one body in the text it was read from, see [`Document::part`].
    pub parted: Vec<String>,
    pub after: Document,
    pub registry: Registry,
    pub values: BTreeMap<String, (f64, Kind)>,
    /// Whether going through the timeline once was enough.
    pub once: bool,
}

impl Model {
    pub fn new(doc: Document) -> Result<Model> {
        Model::unsettled(doc).settled(0)?.renewed()
    }

    pub(crate) fn unsettled(doc: Document) -> Model {
        Model {
            doc,
            steps: Vec::new(),
            registry: Registry::default(),
            values: BTreeMap::new(),
            marker: None,
            origin: None,
            unchanged: 0,
            full: Arc::default(),
            known: Vec::new(),
        }
    }

    /// Works out the features from one on, those before it being worked out, and notes it as an origin.
    fn settled(mut self, from: usize) -> Result<Model> {
        let (before, parted) = (self.doc.clone(), Vec::new());
        let once = self.update(from)?;
        self.origin = Some(Arc::new(Origin {
            before,
            parted,
            after: self.doc.clone(),
            registry: self.registry.clone(),
            values: self.values.clone(),
            once,
        }));
        self.unchanged = self.steps.len();
        Ok(self)
    }

    /// A document of the third format says which copies touch. In an older one they were one body, also those
    /// of a pattern that is suppressed now, and it is worked out again without that body.
    fn renewed(self) -> Result<Model> {
        let Some(origin) = self.origin.as_ref().filter(|origin| origin.before.mahito < 3) else { return Ok(self) };
        let mut doc = origin.before.clone();
        let mut touching = self.doc.touching.clone();
        let (mut all, mut suppressed) = (doc.clone(), false);
        all.timeline.iter_mut().for_each(|f| suppressed |= std::mem::take(&mut f.suppressed));
        if suppressed && doc.timeline.iter().any(|f| !f.what.repeated().is_empty() && !touching.contains(&f.id)) {
            touching.extend(self.like(all).map(|model| model.doc.touching).unwrap_or_default());
        }
        touching.retain(|id| !doc.touching.contains(id));
        if touching.is_empty() {
            return Ok(self);
        }
        touching.iter().for_each(|pattern| doc.part(pattern));
        let mut model = self.like(doc)?;
        if let Some(origin) = model.origin.as_mut().and_then(Arc::get_mut) {
            origin.parted = touching.into_iter().collect();
        }
        Ok(model)
    }

    /// Goes on from an origin, whose steps this has.
    pub(crate) fn resume(&mut self, origin: Origin) {
        (self.registry, self.values) = (origin.registry.clone(), origin.values.clone());
        self.origin = Some(Arc::new(origin));
    }

    /// The model that the text of the document works out to. This one can differ from it in how round
    /// faces are divided, when a feature is gone that asked for a division.
    pub fn afresh(&self) -> Result<Model> {
        let text = self.doc.to_json();
        let doc = Document::from_json(&text).map_err(|e| ModelError::new("BAD_DOCUMENT", e))?;
        self.like(doc)?.renewed()
    }

    /// What another document works out to.
    ///
    /// Only what differs is worked out: features that are as they were at the origin, with nothing
    /// different before them, and jobs that were done before, are taken over.
    fn like(&self, doc: Document) -> Result<Model> {
        let mut model = Model::unsettled(doc);
        model.known = self.steps.iter().map(|step| step.made.clone()).collect();
        model.values = values(&model.doc)?;
        let same = self.unchanged_in(&model);
        if let (Some(last), Some(origin)) = (same.checked_sub(1), &self.origin) {
            model.steps = self.steps_up_to(same);
            model.registry = origin.registry.first(model.steps[last].lines);
            for (it, was) in model.doc.timeline.iter_mut().zip(&origin.after.timeline[..same]) {
                let name = std::mem::take(&mut it.name);
                *it = Feature { name, ..was.clone() };
            }
            // A text in which all is of steel does not say them.
            for (id, copy) in &origin.after.copies {
                if origin.after.timeline[..same].iter().any(|f| made_by(&f.id, id)) {
                    model.doc.copies.entry(id.clone()).or_insert_with(|| copy.clone());
                }
            }
        }
        model.settled(same)
    }

    /// How many of the first features would come to the same in another document, step for step.
    fn unchanged_in(&self, other: &Model) -> usize {
        let Some(origin) = &self.origin else { return 0 };
        let (before, doc) = (&origin.before, &other.doc);
        if !origin.once || !before.components.iter().all(|c| doc.component(&c.id).is_some()) {
            return 0;
        }
        let as_before = |i: &usize| {
            let (was, is) = (&before.timeline[*i], &doc.timeline[*i]);
            // The reason for an issue can name something that comes later.
            let rules =
                [(before, &origin.values), (doc, &other.values)].map(|(doc, values)| going_by(doc, values, was));
            self.steps[*i].issue.is_none() && written(was) == written(is) && rules[0] == rules[1] && {
                let mut same = true;
                was.what.each(&mut |_, _, q| {
                    let value = |values: &BTreeMap<String, (f64, Kind)>| values.get(&q.name).map(|(v, _)| v.to_bits());
                    same &= value(&origin.values) == value(&other.values);
                });
                same
            }
        };
        let count = (0..self.unchanged.min(doc.timeline.len())).take_while(as_before).count();
        let named = |doc: &Document| given_to(doc, &before.timeline[..count]);
        let names = named(before);
        if names == named(&origin.after) && names == named(doc) { count } else { 0 }
    }

    /// The first steps, of which the last has its bodies.
    fn steps_up_to(&self, count: usize) -> Vec<Step> {
        match self.steps[..count].last() {
            Some(last) if last.bare => {
                self.filled(count, self.steps[..count].iter().rposition(|step| !step.bare).unwrap_or(0))
            }
            _ => self.steps[..count].to_vec(),
        }
    }

    /// The first steps of the origin, with their bodies from one on, which means working out again
    /// those that lack them: with what the registry knew in the end, they come to the same.
    fn filled(&self, count: usize, from: usize) -> Vec<Step> {
        let Some(origin) = &self.origin else { return Vec::new() };
        let before = &origin.before;
        // Going on from the middle, the document has to be as it was there.
        let known = origin.once && {
            let Document { bodies, splits, touching, counters, .. } = &origin.after;
            (bodies, splits, touching, counters) == (&before.bodies, &before.splits, &before.touching, &before.counters)
        };
        let mut model = Model::unsettled(before.clone());
        (model.registry, model.values) = (origin.registry.clone(), origin.values.clone());
        for (i, was) in self.steps[..count].iter().enumerate() {
            let step = if known && (i < from || !was.bare) {
                model.doc.timeline[i] = origin.after.timeline[i].clone();
                was.clone()
            } else {
                Step { lines: was.lines, ..model.step(i) }
            };
            model.steps.push(step);
        }
        model.steps
    }

    /// One of the steps, if its bodies need not be worked out for it.
    pub(crate) fn whole(&self, i: usize) -> Option<&Step> {
        Some(&self.steps[i]).filter(|step| !step.bare).or_else(|| self.full.get()?.get(i))
    }

    /// The state after the first so many features, with its bodies.
    fn step_after(&self, count: usize) -> Option<&Step> {
        let step = self.steps[..count.min(self.steps.len())].last()?;
        let Some(last) = self.steps.iter().rposition(|step| step.bare).filter(|_| step.bare) else { return Some(step) };
        let full = self.full.get_or_init(|| {
            let mut steps = self.filled(last + 1, 0);
            // A body that no later feature changed is the same one in the steps that follow.
            for i in (0..=last).rev() {
                let (steps, later) = steps.split_at_mut(i + 1);
                let later = later.first().or(self.steps.get(i + 1));
                for body in &mut steps[i].bodies {
                    let same = |b: &&Arc<Body>| b.id == body.id && b.solid.is_exactly(&body.solid);
                    if let Some(later) = later.and_then(|step| step.bodies.iter().find(same)) {
                        *body = later.clone();
                    }
                }
            }
            steps
        });
        full[..count].last()
    }

    /// The same model with every circle divided into this many facets, for a finer or coarser mesh. With
    /// it the features that work out here and not there: the component each is in, and why.
    pub fn dividing(&self, turn: usize) -> Result<(Model, Vec<(String, ModelError)>)> {
        let mut model = Model { registry: Registry::dividing(turn), ..Model::unsettled(self.doc.clone()) };
        model.marker = self.marker;
        model.update(0)?;
        let steps = self.steps.iter().zip(&model.steps).zip(&self.doc.timeline);
        let lost = steps
            .take(self.marker.unwrap_or(usize::MAX))
            .filter(|((usual, _), _)| usual.issue.is_none())
            .filter_map(|((_, step), feature)| Some((feature.component.clone(), step.issue.clone()?)))
            .collect();
        Ok((model, lost))
    }

    /// Changes the document and works out what follows, from the first feature the change can
    /// touch. A feature that no longer works out is left out, and keeps an issue that says why.
    /// If the change itself fails, or a parameter does, the model stays as it was.
    pub fn change<T>(&mut self, from: usize, change: impl FnOnce(&mut Document) -> Result<T>) -> Result<T> {
        self.attempt(from, change, |_| None)
    }

    /// Changes one feature, which has to work out afterwards.
    pub fn edit<T>(&mut self, id: &str, change: impl FnOnce(&mut Document) -> Result<T>) -> Result<T> {
        self.attempt(self.doc.position(id).unwrap_or(self.doc.timeline.len()), change, |_| Some(id.to_owned()))
    }

    fn attempt<T>(
        &mut self,
        from: usize,
        change: impl FnOnce(&mut Document) -> Result<T>,
        must: impl FnOnce(&T) -> Option<String>,
    ) -> Result<T> {
        let before = self.clone();
        let result = change(&mut self.doc).and_then(|value| {
            self.update(from)?;
            if let Some(first) = self.circles_too_far(&before) {
                self.update(first)?;
            }
            match must(&value).and_then(|id| self.issue(&id)) {
                Some(issue) if !issue.warning => Err(issue.clone()),
                _ => Ok(value),
            }
        });
        if result.is_err() {
            *self = before;
        }
        result
    }

    /// Why a feature could not be worked out, if it could not.
    pub fn issue(&self, id: &str) -> Option<&ModelError> {
        self.steps.get(self.doc.position(id)?)?.issue.as_ref()
    }

    /// The first feature that could not be worked out.
    pub fn first_issue(&self) -> Option<&ModelError> {
        self.steps.iter().filter_map(|step| step.issue.as_ref()).find(|issue| !issue.warning)
    }

    /// Adds a feature at the end of the timeline, in a component. One with a `home` gets a new component, in
    /// that. Returns its id.
    pub fn add(&mut self, component: &str, what: What) -> Result<String> {
        // There Fusion stops at the end of whatever is visible. An older document can have one, and keeps it.
        if let What::Extrude(e) = &what
            && e.extent.is_endless()
            && matches!(e.operation, Operation::New | Operation::Join)
        {
            return Err(ModelError::needs_fusion("Going through everything with a new body or a join"));
        }
        match what.home().map(str::to_owned) {
            Some(home) => self.add_apart(&home, what),
            None => self.append(|doc| Ok(doc.append(component, what))),
        }
    }

    fn append(&mut self, add: impl FnOnce(&mut Document) -> Result<String>) -> Result<String> {
        if self.marker.is_some() {
            return Err(ModelError::needs_fusion("Adding a feature in the middle of the timeline"));
        }
        let id = self.attempt(self.doc.timeline.len(), add, |id| Some(id.clone()))?;
        self.choose_bodies(&id);
        Ok(id)
    }

    /// Fusion chooses the bodies of a join, cut or intersection that was given none when it is made: those it
    /// changes. The list stands from then on, so a cut that gets deeper takes nothing else, and a join that
    /// met nothing stays a body of its own.
    fn choose_bodies(&mut self, id: &str) {
        let Some(at) = self.doc.position(id) else { return };
        let Feature { component, what, .. } = &self.doc.timeline[at];
        let before: Vec<_> = self.bodies_after(at).iter().filter(|b| b.component == *component).collect();
        let after = self.bodies_after(at + 1);
        let changed = before.iter().filter(|b| !after.iter().any(|a| Arc::ptr_eq(a, b)));
        let list = what.participants().cloned().unwrap_or_else(|| changed.map(|b| b.id.clone()).collect());
        let there: BTreeSet<String> = before.iter().map(|b| b.id.clone()).collect();
        // A piece of them that is not there now, as its split is gone for the moment, is not left out.
        let listed = with_pieces(&self.doc, &list, |by, piece| by != id && !there.contains(piece));
        let Some(bodies) = self.doc.timeline[at].what.participants_mut() else { return };
        *bodies = Some(listed);
        // Patterns take them from here. The bodies after this feature are the same either way.
        let list: Vec<String> = list.into_iter().filter(|b| there.contains(b)).collect();
        for tool in &mut self.steps[at].output.tools {
            tool.bodies = Some(list.clone());
        }
    }

    /// Takes a feature out. What is built on it has to do without.
    pub fn remove(&mut self, id: &str) -> Result<()> {
        let Some(at) = self.doc.position(id) else { return Ok(()) };
        self.change(at, |doc| {
            let gone = doc.timeline.remove(at);
            doc.pin_without(&gone.id, at);
            let prefix = format!("{}:", gone.id);
            doc.bodies.retain(|body, _| !body.starts_with(&prefix));
            doc.made_of.retain(|body, _| !body.starts_with(&prefix));
            doc.copies.retain(|body, _| !body.starts_with(&prefix));
            doc.numbers.retain(|copy, _| !copy.starts_with(&prefix));
            doc.touching.remove(&gone.id);
            // What a list still names, and what that was cut from: it goes on standing for it.
            let listed: BTreeSet<&String> =
                doc.timeline.iter().filter_map(|feature| feature.what.participants()).flatten().collect();
            let origins = doc.origins();
            let named: BTreeSet<&str> = listed.into_iter().flat_map(|body| origins.of(body)).collect();
            let done = doc.apart().filter(|s| s.by == id && !s.off().any(|(piece, _)| named.contains(piece)));
            let done: Vec<String> = done.map(|s| s.key.to_owned()).collect();
            doc.splits.retain(|key, _| !done.contains(key));
            if let What::Occurrence(o) = &gone.what {
                let used = doc.timeline.iter().any(|f| matches!(&f.what, What::Occurrence(p) if p.places == o.places));
                if !used {
                    if doc.timeline.iter().any(|f| f.component == o.places) {
                        return Err(ModelError::needs_fusion("Deleting a component that has features of its own"));
                    }
                    doc.components.retain(|c| c.id != o.places);
                }
            }
            Ok(())
        })
    }

    /// Looks at the model as it was after the first so many features.
    pub fn roll_to(&mut self, count: usize) {
        self.marker = (count < self.doc.timeline.len()).then_some(count);
    }

    pub fn marker(&self) -> usize {
        self.marker.unwrap_or(self.doc.timeline.len())
    }

    fn now(&self) -> Option<&Step> {
        self.step_after(self.marker())
    }

    pub fn value(&self, name: &str) -> Option<(f64, Kind)> {
        self.values.get(name).copied()
    }

    /// The first feature a parameter's change can reach.
    pub fn first_use(&self, name: &str) -> usize {
        let mut affected = vec![name.to_owned()];
        let quantities = self.doc.quantities();
        loop {
            let known = affected.len();
            let uses = |text: &str| crate::units::names(text).iter().any(|n| affected.contains(n));
            let more: Vec<String> = self
                .doc
                .parameters
                .iter()
                .map(|p| (&p.name, &p.expression))
                .chain(quantities.iter().map(|(_, _, _, q)| (&q.name, &q.expression)))
                .filter(|(n, e)| !affected.contains(n) && uses(e))
                .map(|(n, _)| n.clone())
                .collect();
            affected.extend(more);
            if affected.len() == known {
                break;
            }
        }
        let first = quantities.iter().find(|(_, _, _, q)| affected.contains(&q.name)).map(|(f, _, _, _)| f.id.clone());
        let first = first.and_then(|id| self.doc.position(&id)).unwrap_or(self.doc.timeline.len());
        first.min(self.doc.first_by_rules_of(&affected))
    }

    pub fn bodies(&self) -> &[Arc<Body>] {
        self.now().map_or(&[], |s| &s.bodies)
    }

    /// The bodies there are after the first so many features, which must have been filled in.
    pub(crate) fn bodies_after(&self, count: usize) -> &[Arc<Body>] {
        self.step_after(count).map_or(&[], |s| &s.bodies)
    }

    /// The bodies that a feature keeps to where it is: those of its list, and for a piece that is not cut off
    /// this time the body it was cut from. One that is not there at all is among them. Empty without a list.
    pub fn listed(&self, feature: &str) -> Vec<String> {
        let Some(at) = self.doc.position(feature) else { return Vec::new() };
        let list = self.doc.timeline[at].what.participants().map_or(&[][..], |list| list);
        standing(&self.doc, self.step_after(at).unwrap_or(&Step::default()), list)
    }

    /// The bodies that a feature in this place of the timeline can refer to: those of its component, or
    /// of the one that an occurrence places.
    fn referable(
        &self,
        i: usize,
        component: &str,
        occurrence: Option<&str>,
    ) -> impl Iterator<Item = &Arc<Body>> + Clone {
        let component = match occurrence.map(|id| self.doc.feature(id).map(|f| &f.what)) {
            None => Some(component.to_owned()),
            Some(Some(What::Occurrence(o))) => Some(o.places.clone()),
            Some(_) => None,
        };
        self.bodies_after(i).iter().filter(move |b| Some(&b.component) == component.as_ref())
    }

    /// How many faces came from where a reference says, and which one such a feature finds by it.
    pub(crate) fn which_face(
        &self,
        i: usize,
        component: &str,
        occurrence: Option<&str>,
        r: &FaceRef,
    ) -> Option<(usize, String)> {
        let bodies = self.referable(i, component, occurrence);
        let several = Faces::called(&r.face, bodies.clone()).0.len();
        find_face(bodies, r).map(|(body, f)| (several, format!("{} {f}", body.id)))
    }

    /// The way one side of an extrusion goes, if it was worked out.
    pub fn way(&self, id: &str, second: bool) -> Option<V3> {
        let shape = &self.output(id)?.tools.first()?.shape;
        Some(if second && !shape.finds_its_end() { -shape.way() } else { shape.way() })
    }

    pub(crate) fn which_edge(
        &self,
        i: usize,
        component: &str,
        occurrence: Option<&str>,
        r: &EdgeRef,
    ) -> Option<(usize, String)> {
        let bodies = self.referable(i, component, occurrence);
        let several = Edges::between(&r.between, bodies.clone()).0.len();
        find_edge(bodies, r).map(|(body, e)| (several, format!("{} {e}", body.id)))
    }

    pub(crate) fn which_vertex(
        &self,
        i: usize,
        component: &str,
        occurrence: Option<&str>,
        r: &VertexRef,
    ) -> Option<(usize, String)> {
        let (body, v, several) = find_vertex(self.referable(i, component, occurrence), r)?;
        Some((several, format!("{} {v}", body.id)))
    }

    /// About how many bytes its solids take, after every feature.
    pub fn size(&self) -> usize {
        let mut seen = HashSet::new();
        // An exact boundary has a solid of its own.
        let twice = |b: &&Arc<Body>| b.brep.get().is_some();
        let steps = || self.steps.iter().chain(self.full.get().into_iter().flatten());
        let bodies = steps().flat_map(|s| &s.bodies);
        let exact = bodies.clone().filter(twice).map(|b| (Arc::as_ptr(&b.solid), true, &b.solid));
        let plain = bodies.map(|b| &b.solid).chain(steps().flat_map(|s| &s.made).map(|made| &made.solid));
        let all = exact.chain(plain.map(|solid| (Arc::as_ptr(solid), false, solid)));
        all.filter(|(at, exact, _)| seen.insert((*at, *exact))).map(|(_, _, solid)| solid.size()).sum()
    }

    pub fn body(&self, id: &str) -> Option<&Arc<Body>> {
        self.bodies().iter().find(|b| b.id == id)
    }

    pub fn output(&self, feature: &str) -> Option<&Output> {
        self.steps.get(self.doc.position(feature)?).map(|s| &s.output)
    }

    /// The threads of a component, with their copies, in the order they were made.
    pub fn thread_places(&self, component: &str) -> Vec<&ThreadPlace> {
        let all = self.now().map_or(&[][..], |step| &step.threads);
        all.iter().filter(|w| w.component == component).collect()
    }

    /// Where an occurrence is in its parent component.
    pub fn place(&self, occurrence: &str) -> Frame {
        self.now().and_then(|s| s.places.get(occurrence)).copied().unwrap_or(Frame::WORLD)
    }

    pub fn profiles(&self, sketch: &str) -> Result<Vec<Found>> {
        self.doc.sketch(sketch).map_or(Ok(Vec::new()), |s| s.profiles(|curve| format!("{sketch}.{curve}")))
    }

    /// The regions that each of a feature's references to profiles means, and whether it is as it was.
    pub fn meant(&self, refs: &[ProfileRef]) -> Result<Vec<Meant>> {
        let mut out = vec![(Vec::new(), Some(false)); refs.len()];
        for id in sketches(refs) {
            let Some(sketch) = self.doc.sketch(id) else { continue };
            let (places, own): (Vec<usize>, Vec<&ProfileRef>) =
                refs.iter().enumerate().filter(|(_, r)| r.sketch == *id).unzip();
            for (i, found) in places.into_iter().zip(sketch.meant(&own, |curve| format!("{id}.{curve}"))?) {
                out[i] = found;
            }
        }
        Ok(out)
    }

    /// Works out an expression with the document's parameters.
    pub fn evaluate(&self, text: &str, kind: Kind) -> Result<f64> {
        evaluate(text, kind, self.doc.units, &mut |name| {
            self.value(name).ok_or_else(|| format!("There is no parameter '{name}'."))
        })
        .map_err(|e| ModelError::new("BAD_EXPRESSION", e))
    }

    /// Works everything out again from one feature on. Tells whether once was enough.
    fn update(&mut self, from: usize) -> Result<bool> {
        self.values = values(&self.doc)?;
        self.known.resize_with(self.steps.len().max(self.doc.timeline.len()), Vec::new);
        for i in from..self.steps.len() {
            self.known[i].extend(self.steps[i].made.iter().cloned());
        }
        self.steps = self.steps_up_to(from);
        self.full = Arc::default();
        self.unchanged = self.unchanged.min(from);
        for turn in 0..6 {
            self.registry.stale = false;
            for i in self.steps.len()..self.doc.timeline.len() {
                let step = self.step(i);
                self.steps.push(step);
            }
            if !self.registry.stale {
                self.known.clear();
                return Ok(turn == 0);
            }
            // A round surface was used before all its divisions were known. They are now.
            for (known, step) in self.known.iter_mut().zip(self.steps.drain(..)) {
                known.extend(step.made);
            }
            self.unchanged = 0;
        }
        Err(ModelError::model("The model does not settle."))
    }

    fn quantity_value(&self, q: &Quantity) -> f64 {
        self.values.get(&q.name).map_or(0.0, |(v, _)| *v)
    }

    /// What a feature added now would start from.
    pub(crate) fn work(&mut self, component: &str) -> Work<'_> {
        let step = self.steps.last().cloned().unwrap_or_default();
        Work {
            model: self,
            step,
            component: component.to_owned(),
            from: component.to_owned(),
            feature: String::new(),
            splits: Vec::new(),
            known: Vec::new(),
            images: BTreeMap::new(),
            fresh: BTreeSet::new(),
            places: Vec::new(),
            left_out: BTreeSet::new(),
            spare: BTreeSet::new(),
            spares: Vec::new(),
            copied: BTreeMap::new(),
            otherwise: false,
            elsewhere: false,
            unsure: false,
            asleep: false,
        }
    }

    /// Whether the path of a sweep goes on along the normal of its profiles' plane, and against it.
    pub fn sweep_sides(&mut self, component: &str, sweep: &Sweep) -> Result<[bool; 2]> {
        let (plane, _, path, at) = self.work(component).way(&mut sweep.clone())?;
        let along = path.sets_off().dot(plane.z) > 0.0;
        Ok(if both_ways(&path, at) { [true; 2] } else { [along, !along] })
    }

    /// Whether curves make a path that ends where it began. An error if they make none.
    pub fn closes(&mut self, component: &str, path: &[PathRef]) -> Result<bool> {
        Ok(self.work(component).path(&mut path.to_vec())?.closed)
    }

    /// The same of the path of a sweep, by the bodies there were before it. It or a later feature can
    /// have taken the edges of the path away.
    pub fn path_closes(&mut self, feature: &str, path: &[PathRef]) -> Result<bool> {
        let i = self.doc.position(feature).unwrap_or(0);
        let component = self.doc.timeline[i].component.clone();
        let step = self.step_after(i).cloned().unwrap_or_default();
        let work = Work { step, ..self.work(&component) };
        Ok(work.path(&mut path.to_vec())?.closed)
    }

    fn step(&mut self, i: usize) -> Step {
        let before = i.checked_sub(1).map_or_else(Step::default, |j| self.steps[j].clone());
        let before = Step { output: Output::default(), issue: None, made: Vec::new(), ..before };
        let mut feature = self.doc.timeline[i].clone();
        // What is not there for now has to be asked for too, for when it is there again.
        let asked = feature.what.is_forward();
        if feature.suppressed {
            let mut step = before.clone();
            if asked {
                let id = feature.id.clone();
                let mut work =
                    Work { step: before.clone(), feature: id, asleep: true, ..self.work(&feature.component) };
                // One that lacks its profile could not be made by an older Mahito either.
                let _ = work.run(&mut feature.what);
                let (otherwise, elsewhere) = (work.otherwise || work.unsure, work.elsewhere);
                let feature = &mut self.doc.timeline[i];
                (feature.otherwise, feature.elsewhere) = (otherwise, elsewhere);
            }
            if let What::Rectangular(p) = &mut feature.what {
                let work = Work { step: before, feature: feature.id.clone(), ..self.work(&feature.component) };
                // Nobody can tell while what it goes along is not there.
                step.output.courses = work.courses(p).unwrap_or_default();
            }
            return step;
        }
        let known = self.known.get(i).cloned().unwrap_or_default();
        let mut work = Work {
            step: before.clone(),
            from: feature.home().to_owned(),
            feature: feature.id.clone(),
            known,
            ..self.work(&feature.component)
        };
        let mut step = match work.run(&mut feature.what).and_then(|()| work.measured()) {
            Ok(()) => {
                feature.otherwise = work.otherwise || work.changed().any(|b| b.solid.runs_otherwise());
                feature.elsewhere = work.elsewhere;
                work.keep_threads(&before.bodies);
                let step = Step { lines: work.model.registry.count(), ..work.step };
                // References found again are written back with where they are now.
                self.doc.timeline[i] = feature;
                step
            }
            Err(e) => {
                // Of a joint too nobody knows then what it would take along.
                let carries = matches!(&feature.what, What::Joint(j) if j.carries);
                let (otherwise, elsewhere) = (carries || asked && (work.otherwise || work.unsure), work.elsewhere);
                let feature = &mut self.doc.timeline[i];
                (feature.otherwise, feature.elsewhere) = (otherwise, elsewhere);
                Step { issue: Some(e), lines: self.registry.count(), ..before }
            }
        };
        if let Some(issue) = &mut step.issue {
            issue.feature.get_or_insert_with(|| self.doc.feature_name(&self.doc.timeline[i]));
        }
        step
    }
}

/// A plane from its other side, and a profile there: backwards is forwards on that.
fn backwards(plane: &Frame, profile: &Profile) -> (Frame, Profile) {
    (Frame { y: -plane.y, z: -plane.z, ..*plane }, profile.mapped(|q| v2(q.x, -q.y), true))
}

/// Whether an edge, by points along it, goes through a profile or along its border, and not only up to it.
fn enters(edge: &[V2], profile: &Profile) -> bool {
    let on = |p: V2, (c, _): &(Stretch, mahito_kernel::Label)| {
        let (t, ends) = (c.curve.nearest(p), [c.from.min(c.to) - 1e-6, c.from.max(c.to) + 1e-6]);
        c.curve.at(t).dist(p) < 1e-5 && [t - 1.0, t, t + 1.0].iter().any(|t| (ends[0]..=ends[1]).contains(t))
    };
    let closed = edge[0].dist(edge[edge.len() - 1]) < 1e-6;
    let between = if closed { edge } else { &edge[1..edge.len() - 1] };
    let border: Vec<Curve> = profile.curves().flat_map(|(c, _)| c.chords(&c.stops())).collect();
    let crosses = |[a, b]: [V2; 2], [c, d]: [V2; 2]| {
        let sides = |a: V2, b: V2, c: V2, d: V2| (b - a).cross(c - a) * (b - a).cross(d - a) < 0.0;
        sides(a, b, c, d) && sides(c, d, a, b)
    };
    between.iter().any(|p| profile.curves().any(|c| on(*p, c)))
        || edge.windows(2).any(|w| {
            profile_contains(profile, (w[0] + w[1]) * 0.5)
                || border.iter().any(|c| crosses([w[0], w[1]], [c.at(0.0), c.at(1.0)]))
        })
}

/// Whether a path goes on at both sides of a profile that is this far along it.
fn both_ways(path: &Path, at: f64) -> bool {
    path.closed || at > 1e-6
}

/// Whether a body got its id from this feature.
pub(crate) fn made_by(feature: &str, body: &str) -> bool {
    body.strip_prefix(feature).is_some_and(|rest| rest.starts_with(':'))
}

/// The feature that made what has this id or label: the `f2` of `f2:0` and `f2:side:f1.c3`.
fn made_in(name: &str) -> &str {
    name.split(':').next().unwrap_or_default()
}

/// A feature as the document has it, but for its name, on which nothing depends.
fn written(feature: &Feature) -> String {
    serde_json::to_string(&Feature { name: String::new(), ..feature.clone() }).unwrap_or_default()
}

/// The sheet metal rule that a feature goes by, and its lengths to the last bit. Nothing for one that goes by
/// none.
fn going_by(doc: &Document, values: &BTreeMap<String, (f64, Kind)>, feature: &Feature) -> Option<(Rule, Vec<u64>)> {
    let What::Sheet(_) = feature.what else { return None };
    let rule = doc.rule(&feature.component)?;
    let lengths = Length::ALL.iter().map(|of| values.get(&rule.key(*of)).map_or(0, |(v, _)| v.to_bits())).collect();
    Some((Rule { name: String::new(), ..rule.clone() }, lengths))
}

/// Which bodies of these features have names, and what is noted of pieces they left and of their copies.
fn given_to(doc: &Document, features: &[Feature]) -> String {
    let own =
        |key: &String| features.iter().any(|f| key.strip_prefix(&f.id).is_some_and(|k| k.starts_with([':', ' '])));
    let bodies: Vec<&String> = doc.bodies.keys().filter(|key| own(key)).collect();
    let splits: Vec<_> = doc.splits.iter().filter(|(key, _)| own(key)).collect();
    let touching: Vec<&String> = doc.touching.iter().filter(|id| features.iter().any(|f| f.id == **id)).collect();
    serde_json::to_string(&(bodies, splits, touching)).unwrap_or_default()
}

/// Every parameter's value.
pub(crate) fn values(doc: &Document) -> Result<BTreeMap<String, (f64, Kind)>> {
    let mut source: BTreeMap<&str, (&str, Kind)> = BTreeMap::new();
    for p in &doc.parameters {
        source.insert(&p.name, (&p.expression, p.kind.into()));
    }
    for (_, _, kind, q) in doc.quantities() {
        source.insert(&q.name, (&q.expression, kind));
    }
    fn find(
        name: &str,
        doc: &Document,
        source: &BTreeMap<&str, (&str, Kind)>,
        done: &mut BTreeMap<String, (f64, Kind)>,
        open: &mut Vec<String>,
    ) -> std::result::Result<(f64, Kind), String> {
        if let Some(v) = done.get(name) {
            return Ok(*v);
        }
        let Some(&(text, kind)) = source.get(name) else {
            return Err(format!("There is no parameter '{name}'."));
        };
        if open.iter().any(|n| n == name) {
            return Err(format!("The parameter '{name}' depends on itself."));
        }
        open.push(name.to_owned());
        let value = evaluate(text, kind, doc.units, &mut |other| find(other, doc, source, done, open))?;
        open.pop();
        done.insert(name.to_owned(), (value, kind));
        Ok((value, kind))
    }
    let mut done = BTreeMap::new();
    for name in source.keys() {
        find(name, doc, &source, &mut done, &mut Vec::new())
            .map_err(|e| ModelError::new("BAD_EXPRESSION", format!("Parameter '{name}': {e}")))?;
    }
    doc.rule_values(&mut done)?;
    Ok(done)
}

fn no_longer_closed(r: &ProfileRef) -> ModelError {
    ModelError::new("LOST_REFERENCE", format!("The profile bounded by {} is no longer closed.", r.curves.join(", ")))
}

/// The sketches that profiles are in.
fn sketches(refs: &[ProfileRef]) -> Vec<&String> {
    let mut out: Vec<&String> = Vec::new();
    for r in refs {
        if !out.contains(&&r.sketch) {
            out.push(&r.sketch);
        }
    }
    out
}

/// A list of bodies, with the body it stands for in the place of each that is not there: a piece that is not
/// cut off this time is still part of the body it was cut from. One that was cut off and then taken away is
/// gone, and stays in the list as it is.
fn standing(doc: &Document, step: &Step, list: &[String]) -> Vec<String> {
    let there: BTreeSet<&str> = step.bodies.iter().map(|b| b.id.as_str()).collect();
    let origins = doc.origins();
    let stands = |id| {
        let found = origins.of(id).find(|at| there.contains(at) || step.split_off.contains(*at));
        found.filter(|at| there.contains(at)).unwrap_or(id)
    };
    let mut known: BTreeSet<&str> = BTreeSet::new();
    list.iter().map(|id| stands(id)).filter(|id| known.insert(id)).map(str::to_owned).collect()
}

/// A list of bodies with the pieces cut off them, as far as `takes` the feature that did and the piece.
fn with_pieces(doc: &Document, list: &[String], takes: impl Fn(&str, &str) -> bool) -> Vec<String> {
    let mut out: Vec<&str> = list.iter().map(String::as_str).collect();
    let mut known: BTreeSet<&str> = out.iter().copied().collect();
    loop {
        let before = out.len();
        for split in doc.apart() {
            for (piece, from) in split.off() {
                if known.contains(from) && !known.contains(piece) && takes(split.by, piece) {
                    known.insert(piece);
                    out.push(piece);
                }
            }
        }
        if out.len() == before {
            return out.into_iter().map(str::to_owned).collect();
        }
    }
}

/// A name as what comes before those of curves, those, and what comes after: `f2:side:`, `f1.c3+f1.c5` and `#f4.1`.
fn parts(name: &str) -> (&str, &str, &str) {
    let from = name.find(":side:").map_or(name.len(), |at| at + ":side:".len());
    let to = name[from..].find([':', '#']).map_or(name.len(), |n| from + n);
    (&name[..from], &name[from..to], &name[to..])
}

/// Whether two names are of the same face. A side that goes on along several curves has the names of all of them,
/// and is found by each, as such curves come together and apart.
fn alike(a: &str, b: &str) -> bool {
    a == b
        || (a.contains('+') || b.contains('+')) && {
            let ((p, x, s), (q, y, t)) = (parts(a), parts(b));
            (p, s) == (q, t) && x.split('+').any(|x| y.split('+').any(|y| x == y))
        }
}

/// The same for the names at both sides of an edge, whichever comes first.
fn same_edge(a: &[String; 2], b: &[String; 2]) -> bool {
    alike_edges(a, b) || alike_edges(&reversed(a), b)
}

fn alike_edges(a: &[String; 2], b: &[String; 2]) -> bool {
    alike(&a[0], &b[0]) && alike(&a[1], &b[1])
}

/// Whether they are of the same edge, at a side that has more or fewer curves in one than in the other.
fn is_regrouped(a: &[String; 2], b: &[String; 2]) -> bool {
    a != b && *a != reversed(b) && same_edge(a, b)
}

/// How much two lists of names differ.
fn unlike(a: &[String], b: &[String]) -> usize {
    let lacks = |a: &[String], b: &[String]| a.iter().filter(|x| !b.iter().any(|y| alike(x, y))).count();
    lacks(a, b) + lacks(b, a)
}

fn names_of(brep: &Brep, faces: impl Iterator<Item = u32>, but: &[u32]) -> Vec<String> {
    let mut out: Vec<String> = faces.filter(|f| !but.contains(f)).map(|f| brep.label(f as usize).to_string()).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The faces around a face.
fn around(brep: &Brep, f: usize) -> Vec<String> {
    let edges = brep.faces[f].loops.iter().flatten().map(|(e, _)| &brep.edges[*e as usize]);
    names_of(brep, edges.flat_map(|e| e.faces), &[f as u32])
}

/// The faces at the ends of an edge.
fn at_ends(brep: &Brep, e: usize) -> Vec<String> {
    let edge = &brep.edges[e];
    let near = brep.edges.iter().filter(|other| other.vertices.iter().any(|v| edge.vertices.contains(v)));
    names_of(brep, near.flat_map(|other| other.faces), &edge.faces)
}

fn edge_names(brep: &Brep, e: usize) -> [String; 2] {
    brep.edges[e].faces.map(|f| brep.label(f as usize).to_string())
}

fn reversed([a, b]: &[String; 2]) -> [String; 2] {
    [b.clone(), a.clone()]
}

/// Where a reference has found a part of a side of several curves that have come apart since: that, and the pieces of
/// the side that it goes on in, which `beside` tells of two. What a cut has parted from it is not among them.
fn goes_on_in(first: usize, count: usize, beside: impl Fn(usize, usize) -> bool) -> Vec<usize> {
    let mut all = vec![first];
    let mut next = 0;
    while let Some(&from) = all.get(next) {
        let more: Vec<usize> = (0..count).filter(|to| !all.contains(to) && beside(from, *to)).collect();
        all.extend(more);
        next += 1;
    }
    all
}

fn face_pieces(brep: &Brep, f: usize, name: &str) -> Vec<usize> {
    if !name.contains('+') {
        return vec![f];
    }
    goes_on_in(f, brep.faces.len(), |from, to| {
        let sides = [from as u32, to as u32];
        let meet = |e: &mahito_kernel::Edge| e.faces == sides || e.faces == [sides[1], sides[0]];
        alike(brep.label(to), name) && brep.label(to) != brep.label(from) && brep.edges.iter().any(meet)
    })
}

fn edge_pieces(brep: &Brep, e: usize, between: &[String; 2]) -> Vec<usize> {
    if !between.iter().any(|name| name.contains('+')) {
        return vec![e];
    }
    goes_on_in(e, brep.edges.len(), |from, to| {
        let (names, own) = (edge_names(brep, to), edge_names(brep, from));
        let meet = brep.edges[from].vertices.iter().any(|v| brep.edges[to].vertices.contains(v));
        meet && same_edge(&names, between) && names != own && names != reversed(&own)
    })
}

/// An error if the side at an edge has come apart there, for what takes only one. Which of the pieces Fusion goes on
/// with depends on how they were drawn, in a way that is not known.
fn whole_edge(brep: &Brep, e: usize, between: &[String; 2]) -> Result<()> {
    if edge_pieces(brep, e, between).len() == 1 {
        return Ok(());
    }
    Err(ModelError::new(
        "NEEDS_FUSION",
        "The side at this edge has come apart, and Mahito does not know which of its pieces Fusion goes on with. Pick \
         one of their edges.",
    ))
}

/// How badly something fits a reference: in what is around it, then in where it is.
type Miss = (usize, f64);

fn by_miss(p: &Miss, q: &Miss) -> std::cmp::Ordering {
    p.0.cmp(&q.0).then(p.1.total_cmp(&q.1))
}

fn centre(places: &[V3]) -> V3 {
    places.iter().fold(V3::ZERO, |s, p| s + *p) * (1.0 / places.len().max(1) as f64)
}

fn among(places: &[V3], place: V3) -> Among {
    Among { of: places.len(), off: (place - centre(places)).array() }
}

/// How far one of several places is from where it was among them, if there are as many as then.
fn astray(places: &[V3], place: V3, was: Option<Among>) -> Option<f64> {
    was.filter(|was| was.of == places.len() && was.of > 1).map(|was| (place - centre(places)).dist(V3::from(was.off)))
}

/// The faces that came from one place.
struct Faces<'a>(Vec<(&'a Arc<Body>, usize)>, Vec<V3>);

impl<'a> Faces<'a> {
    fn called(name: &str, bodies: impl Iterator<Item = &'a Arc<Body>>) -> Faces<'a> {
        let all: Vec<_> = bodies
            .flat_map(|b| (0..b.brep().faces.len()).map(move |f| (b, f)))
            .filter(|(b, f)| alike(b.brep().label(*f), name))
            .collect();
        let places = all.iter().map(|(b, f)| b.brep().faces[*f].centroid).collect();
        Faces(all, places)
    }

    fn miss(&self, r: &FaceRef, (b, f): (&Arc<Body>, usize)) -> Miss {
        let (at, brep) = (V3::from(r.at), b.brep());
        let far = astray(&self.1, brep.faces[f].centroid, r.among).unwrap_or_else(|| {
            if brep.face_at(at, 1e-5) == Some(f) {
                0.0
            } else {
                brep.faces[f].inside.dist(at).min(brep.faces[f].centroid.dist(at)) + 1e-6
            }
        });
        (if r.beside.is_empty() { 0 } else { unlike(&around(brep, f), &r.beside) }, far)
    }

    fn best(&self, r: &FaceRef) -> Option<(&'a Arc<Body>, usize)> {
        self.0.iter().map(|one| (self.miss(r, *one), *one)).min_by(|(p, _), (q, _)| by_miss(p, q)).map(|(_, one)| one)
    }
}

/// The edges between two faces.
struct Edges<'a>(Vec<(&'a Arc<Body>, usize)>, Vec<V3>);

impl<'a> Edges<'a> {
    fn between(names: &[String; 2], bodies: impl Iterator<Item = &'a Arc<Body>>) -> Edges<'a> {
        let all: Vec<_> = bodies
            .flat_map(|b| (0..b.brep().edges.len()).map(move |e| (b, e)))
            .filter(|(b, e)| {
                let [p, q] = b.brep().edges[*e].faces.map(|f| b.brep().label(f as usize));
                let [a, b] = names;
                (alike(p, a) && alike(q, b)) || (alike(p, b) && alike(q, a))
            })
            .collect();
        let places = all.iter().map(|(b, e)| b.brep().edges[*e].middle()).collect();
        Edges(all, places)
    }

    fn miss(&self, r: &EdgeRef, (b, e): (&Arc<Body>, usize)) -> Miss {
        let (brep, edge) = (b.brep(), &b.brep().edges[e]);
        let ends = if r.beside.is_empty() { 0 } else { unlike(&at_ends(brep, e), &r.beside) };
        // An edge with the same on both sides, as where a free-form face closes, runs either way.
        let turned = r.between[0] != r.between[1]
            && r.heading.is_some_and(|heading| {
                let way = V3::from(heading).dot(edge.heading());
                (if alike(brep.label(edge.faces[0] as usize), &r.between[0]) { way } else { -way }) < 0.0
            });
        let far = astray(&self.1, edge.middle(), r.among).unwrap_or_else(|| edge.middle().dist(V3::from(r.at)));
        (ends + usize::from(turned), far)
    }

    fn best(&self, r: &EdgeRef) -> Option<(&'a Arc<Body>, usize)> {
        self.0.iter().map(|one| (self.miss(r, *one), *one)).min_by(|(p, _), (q, _)| by_miss(p, q)).map(|(_, one)| one)
    }
}

/// The faces a solid has, by where they came from.
fn names_in(solid: &Solid) -> Vec<String> {
    let mut used: Vec<u32> = solid.facets.iter().map(|f| f.face).collect();
    used.sort_unstable();
    used.dedup();
    let mut out: Vec<String> = used.iter().map(|f| solid.faces[*f as usize].label.to_string()).collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn place_of(solid: &Solid) -> V3 {
    let bounds = solid.bounds();
    (bounds.min + bounds.max) * 0.5
}

/// Finds the face a reference means among bodies.
pub fn find_face<'a>(
    bodies: impl Iterator<Item = &'a Arc<Body>> + Clone,
    r: &FaceRef,
) -> Option<(&'a Arc<Body>, usize)> {
    Faces::called(&r.face, bodies.clone())
        .best(r)
        .or_else(|| bodies.into_iter().find_map(|b| Some((b, b.brep().face_at(V3::from(r.at), 1e-5)?))))
}

pub fn find_edge<'a>(
    bodies: impl Iterator<Item = &'a Arc<Body>> + Clone,
    r: &EdgeRef,
) -> Option<(&'a Arc<Body>, usize)> {
    let at = V3::from(r.at);
    Edges::between(&r.between, bodies.clone()).best(r).or_else(|| {
        let near = |(b, e): (&'a Arc<Body>, usize)| {
            let edge = &b.brep().edges[e];
            let round = matches!(edge.curve, EdgeCurve::Line | EdgeCurve::Circle { .. });
            let d = edge.distance(at);
            (d < if round { 1e-4 } else { 1e-2 * edge.length }).then_some((d, b, e))
        };
        let edges = bodies.flat_map(|b| (0..b.brep().edges.len()).map(move |e| (b, e)));
        edges.filter_map(near).min_by(|p, q| p.0.total_cmp(&q.0)).map(|(_, b, e)| (b, e))
    })
}

/// Whether what was found for one of several is rather what became of another of them.
fn taken(mine: Miss, others: impl Iterator<Item = Miss>) -> bool {
    others.into_iter().any(|m| m.0 < mine.0 || (m.0 == mine.0 && m.1 < mine.1 - 1e-6))
}

/// What became of a face that somebody has held on to since the bodies were `was`. Of two that came
/// from the same place only one may be left, and that need not be this one. A side whose curves have come together
/// or apart since is another one, as in Fusion.
pub fn follow_face<'a>(
    was: &[Arc<Body>],
    now: impl Iterator<Item = &'a Arc<Body>> + Clone,
    r: &FaceRef,
) -> Option<(&'a Arc<Body>, usize)> {
    let left = Faces::called(&r.face, now.clone());
    let Some(found) = left.best(r) else { return find_face(now, r) };
    let old = Faces::called(&r.face, was.iter());
    let others = old.0.iter().map(|(b, f)| left.miss(&old.refer(b.brep(), *f, &Frame::WORLD), found));
    let same = *r.face == **found.0.brep().label(found.1);
    (same && !taken(left.miss(r, found), others)).then_some(found)
}

pub fn follow_edge<'a>(
    was: &[Arc<Body>],
    now: impl Iterator<Item = &'a Arc<Body>> + Clone,
    r: &EdgeRef,
) -> Option<(&'a Arc<Body>, usize)> {
    let left = Edges::between(&r.between, now.clone());
    let Some(found) = left.best(r) else { return find_edge(now, r) };
    let old = Edges::between(&r.between, was.iter());
    let others = old.0.iter().map(|(b, e)| left.miss(&old.refer(b.brep(), *e, &Frame::WORLD), found));
    let names = edge_names(found.0.brep(), found.1);
    let same = names == r.between || names == reversed(&r.between);
    (same && !taken(left.miss(r, found), others)).then_some(found)
}

impl Faces<'_> {
    /// How to refer to a face, which these are to be told apart from. `home` leads from where the
    /// face is seen to where they are.
    fn refer(&self, brep: &Brep, f: usize, home: &Frame) -> FaceRef {
        let (face, several) = (&brep.faces[f], self.0.len() > 1);
        FaceRef {
            face: brep.label(f).to_string(),
            at: home.point(face.inside).array(),
            beside: if several { around(brep, f) } else { Vec::new() },
            among: several.then(|| among(&self.1, home.point(face.centroid))),
        }
    }
}

impl Edges<'_> {
    fn refer(&self, brep: &Brep, e: usize, home: &Frame) -> EdgeRef {
        let (edge, several) = (&brep.edges[e], self.0.len() > 1);
        EdgeRef {
            between: edge_names(brep, e),
            at: home.point(edge.middle()).array(),
            beside: if several { at_ends(brep, e) } else { Vec::new() },
            among: several.then(|| among(&self.1, home.point(edge.middle()))),
            heading: several.then(|| home.dir(edge.heading()).array()),
        }
    }
}

/// How to refer to a face, among the bodies it has to be told apart in. `home` leads from where the
/// face is seen to where those are.
pub fn face_ref<'a>(bodies: impl Iterator<Item = &'a Arc<Body>>, brep: &Brep, f: usize, home: &Frame) -> FaceRef {
    Faces::called(brep.label(f), bodies).refer(brep, f, home)
}

pub fn edge_ref<'a>(bodies: impl Iterator<Item = &'a Arc<Body>>, brep: &Brep, e: usize, home: &Frame) -> EdgeRef {
    Edges::between(&edge_names(brep, e), bodies).refer(brep, e, home)
}

/// Whether a face has an edge, both as they are now.
pub fn borders<'a>(bodies: impl Iterator<Item = &'a Arc<Body>> + Clone, face: &FaceRef, edge: &EdgeRef) -> bool {
    let (face, edge) = (find_face(bodies.clone(), face), find_edge(bodies, edge));
    face.zip(edge).is_some_and(|((a, f), (b, e))| a.id == b.id && b.brep().edges[e].faces.contains(&(f as u32)))
}

/// Brings a reference up to date with what it was found to mean. While that has something else
/// around it than it should, or nothing to be told apart from, it may be another piece than the one
/// meant, and the reference stays as it is.
fn renew_face(r: &mut FaceRef, now: FaceRef) {
    if r.beside.is_empty() || now.face != r.face || now.beside == r.beside {
        *r = now;
    }
}

fn renew_edge(r: &mut EdgeRef, now: EdgeRef) {
    let same = now.between == r.between;
    let turned = match (now.heading, r.heading) {
        (Some(p), Some(q)) if r.between[0] != r.between[1] => (V3::from(p).dot(V3::from(q)) < 0.0) == same,
        _ => false,
    };
    if r.beside.is_empty() || !(same || now.between == reversed(&r.between)) || (now.beside == r.beside && !turned) {
        *r = now;
    }
}

/// The frame of a plane with this normal. A sketch on a face in a document without its axes has it too.
fn sketch_frame(on: V3, n: V3) -> Frame {
    let o = n * n.dot(on);
    // Upright planes read with z up; level ones with x to the right.
    let x = if n.cross(V3::Z).len() > 1e-9 { V3::Z.cross(n) } else { V3::Y.cross(n) };
    Frame::new(o, n, x)
}

fn no_plane(name: &str) -> ModelError {
    ModelError::model(format!("There is no origin plane '{name}'."))
}

pub fn origin_plane(name: &str) -> Option<Frame> {
    Some(match name {
        "XY" => Frame::WORLD,
        "XZ" => Frame { o: V3::ZERO, x: V3::X, y: -V3::Z, z: V3::Y },
        "YZ" => Frame { o: V3::ZERO, x: -V3::Z, y: V3::Y, z: V3::X },
        _ => return None,
    })
}

/// The frame a joint takes from a flat face or round edge: its normal, and the x axis Fusion picks by that
/// alone. Fusion tells what slants from 1e-11 on, but here that much can come from rounding.
pub fn joint_frame(o: V3, n: V3) -> Frame {
    let second = if n.cross(V3::X).len() < 1e-7 {
        V3::Z
    } else if n.dot(V3::X).abs() < 1e-7 {
        V3::X
    } else {
        -V3::X
    };
    Frame::new(o, n, second)
}

/// Every step of a joint from the frame of its second part to that of its first, in the order Fusion takes them.
fn joint_steps(motion: Motion, offset: V3, angle: f64, flip: bool) -> Frame {
    let own = Frame::WORLD;
    let motion = match motion {
        Motion::Rigid => own,
        Motion::Revolute { axis, value } => Frame::rotation(own.o, axis.of(&own), value),
        Motion::Slider { axis, value } => Frame::translation(axis.of(&own) * value),
    };
    let turned = Frame::rotation(own.o, own.z, angle);
    let flipped = if flip { Frame { y: -own.y, z: -own.z, ..own } } else { own };
    motion.then(&Frame::translation(offset)).then(&turned).then(&flipped)
}

/// The occurrences that joints tie to one, itself included.
fn tied(occurrence: &str, links: &[Joint]) -> Vec<String> {
    let mut out = vec![occurrence.to_owned()];
    let mut i = 0;
    while i < out.len() {
        for j in links {
            let (Some(a), Some(b)) = (&j.one.occurrence, &j.two.occurrence) else { continue };
            for (p, q) in [(a, b), (b, a)] {
                if *p == out[i] && !out.contains(q) {
                    out.push(q.clone());
                }
            }
        }
        i += 1;
    }
    out
}

/// One feature being worked out.
pub(crate) struct Work<'a> {
    model: &'a mut Model,
    step: Step,
    component: String,
    /// Where what the feature refers to is: its own component, or the one it says.
    from: String,
    feature: String,
    /// The bodies it has cut so far, as the document keeps their pieces.
    splits: Vec<String>,
    known: Vec<Arc<Made>>,
    /// For each copy it makes of other features, which body there stands for which of the original's.
    images: BTreeMap<usize, BTreeMap<String, String>>,
    /// The bodies that are new to the document.
    fresh: BTreeSet<String>,
    /// Where each copy it makes is in the pattern, counted from the original.
    places: Vec<[i64; 2]>,
    /// For each body that is a copy, what it is one of and the how manieth copy that is in. What came to more
    /// than there is in the original goes by the feature or the body it is from: `f2/0`, `f1:0/0`.
    copied: BTreeMap<String, (String, usize)>,
    /// Whether edges run another way than up to 0.1.4 because their faces rank otherwise.
    otherwise: bool,
    /// Whether a joint sits elsewhere on a face than up to 0.1.4.
    elsewhere: bool,
    /// Whether that may be so by what the feature sweeps, for one that is not made.
    unsure: bool,
    /// It is suppressed: nothing comes of it but that.
    asleep: bool,
    /// The how manieth copies are left out of the pattern, and the ids of the bodies they would have made: all
    /// others are called as if those were there.
    left_out: BTreeSet<usize>,
    spare: BTreeSet<String>,
    /// How many ids to spare for them, once so many of the tools have done their work, and for the how manieth copy.
    spares: Vec<(usize, usize, usize)>,
}

impl Work<'_> {
    /// Does a job, unless it was done before.
    fn made(&mut self, job: Job) -> Result<Arc<Made>> {
        let made = match self.known.iter().find(|made| made.job.is_exactly(&job)) {
            Some(made) => made.clone(),
            None => {
                let solid = match &job {
                    Job::Measured(solid) => solid.clone(),
                    Job::Combined(a, b, op) => Arc::new(combine(a, b, *op)?),
                    Job::United(parts) => {
                        let mut all = United::default();
                        parts.iter().try_for_each(|part| all.add(part))?;
                        Arc::new(all.finish())
                    }
                    // The body's own boundary, which was made to pick the edges and faces from.
                    Job::Blended(solid, how) => Arc::new(how.on(&self.boundary(solid))?),
                    Job::Hollowed(solid, open, thickness) => Arc::new(shell(&self.boundary(solid), open, *thickness)?),
                    Job::Resized(solid, faces, radius) => {
                        Arc::new(resize(&self.boundary(solid), faces, *radius, is_blend_or_tip)?)
                    }
                };
                // A body is in one piece, and taking it apart would number it anew.
                let lumps = match job {
                    Job::Measured(_) => OnceLock::from(vec![Lump::new(solid.clone())]),
                    _ => OnceLock::new(),
                };
                Arc::new(Made { job, solid, lumps })
            }
        };
        self.step.made.push(made.clone());
        Ok(made)
    }

    /// Whether some of these solids would be one body if they were put together.
    fn touch(&mut self, solids: &[Arc<Solid>]) -> bool {
        let mut bounds: Vec<_> = solids.iter().map(|solid| solid.bounds()).collect();
        bounds.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        let close = bounds.iter().enumerate().any(|(i, one)| {
            let mut beside = bounds[i + 1..].iter().take_while(|b| b.min.x <= one.max.x + 1e-6);
            beside.any(|b| b.touches(one, 1e-6))
        });
        let apart = || solids.iter().map(|solid| lumps(solid).len()).sum();
        close && self.made(Job::United(solids.to_vec())).is_ok_and(|whole| whole.lumps().len() < apart())
    }

    fn boundary(&self, solid: &Arc<Solid>) -> Arc<Brep> {
        let body = self.step.bodies.iter().find(|b| Arc::ptr_eq(&b.solid, solid));
        body.map_or_else(|| Arc::new(Brep::of(solid)), |b| b.brep().clone())
    }

    fn value(&self, q: &Quantity) -> f64 {
        self.model.quantity_value(q)
    }

    fn own(&self) -> impl Iterator<Item = &Arc<Body>> + Clone {
        self.step.bodies.iter().filter(|b| b.component == self.from)
    }

    fn face(&self, r: &mut FaceRef) -> Result<(Arc<Body>, usize)> {
        let (body, f) = find_face(self.own(), r)
            .ok_or_else(|| ModelError::new("LOST_REFERENCE", format!("The face '{}' is no longer there.", r.face)))?;
        let found = (body.clone(), f);
        renew_face(r, face_ref(self.own(), found.0.brep(), f, &Frame::WORLD));
        Ok(found)
    }

    /// The edge of a feature that takes only one.
    fn edge(&self, r: &mut EdgeRef) -> Result<(Arc<Body>, usize)> {
        let between = r.between.clone();
        let (body, e) = self.any_edge(r)?;
        whole_edge(body.brep(), e, &between)?;
        Ok((body, e))
    }

    fn any_edge(&self, r: &mut EdgeRef) -> Result<(Arc<Body>, usize)> {
        let found = self.where_edge(r)?;
        renew_edge(r, edge_ref(self.own(), found.0.brep(), found.1, &Frame::WORLD));
        Ok(found)
    }

    fn where_edge(&self, r: &EdgeRef) -> Result<(Arc<Body>, usize)> {
        let (body, e) = find_edge(self.own(), r).ok_or_else(|| {
            ModelError::new(
                "LOST_REFERENCE",
                format!("The edge between '{}' and '{}' is no longer there.", r.between[0], r.between[1]),
            )
        })?;
        Ok((body.clone(), e))
    }

    /// The faces a feature takes several of. Where the curves of a side have come apart since, that is all of its
    /// pieces, as in Fusion, and where they have come together it is the side once.
    fn faces(&self, refs: &mut Vec<FaceRef>) -> Result<Vec<(Arc<Body>, usize)>> {
        let mut found: Vec<(Arc<Body>, usize)> = Vec::new();
        for mut r in std::mem::take(refs) {
            let name = r.face.clone();
            let (body, f) = self.face(&mut r)?;
            for piece in face_pieces(body.brep(), f, &name) {
                let own = if piece == f { r.clone() } else { face_ref(self.own(), body.brep(), piece, &Frame::WORLD) };
                let joined = name.contains('+') || own.face.contains('+');
                if !joined || !found.iter().any(|(b, o)| b.id == body.id && *o == piece) {
                    found.push((body.clone(), piece));
                    refs.push(own);
                }
            }
        }
        Ok(found)
    }

    /// The same for edges.
    fn edges(&self, refs: &mut Vec<EdgeRef>) -> Result<Vec<(Arc<Body>, usize)>> {
        let joined = |r: &[String; 2]| r.iter().any(|name| name.contains('+'));
        let mut found: Vec<(Arc<Body>, usize)> = Vec::new();
        for mut r in std::mem::take(refs) {
            let names = r.between.clone();
            let (body, e) = self.any_edge(&mut r)?;
            for piece in edge_pieces(body.brep(), e, &names) {
                let own = if piece == e { r.clone() } else { edge_ref(self.own(), body.brep(), piece, &Frame::WORLD) };
                let once = joined(&names) || joined(&own.between);
                if !once || !found.iter().any(|(b, o)| b.id == body.id && *o == piece) {
                    found.push((body.clone(), piece));
                    refs.push(own);
                }
            }
        }
        Ok(found)
    }

    fn feature_frame(&self, id: &str) -> Result<Frame> {
        self.model.output(id).and_then(|o| o.frame).ok_or_else(|| {
            let what = match self.model.doc.feature(id) {
                Some(f) => format!("'{}' is left out itself, or comes later.", self.model.doc.feature_name(f)),
                None => "What it was built on is no longer there.".into(),
            };
            ModelError::new("LOST_REFERENCE", what)
        })
    }

    fn flat_face(&self, r: &mut FaceRef) -> Result<(Arc<Body>, usize)> {
        let (body, f) = self.face(r)?;
        if body.brep().surface(f).is_plane() { Ok((body, f)) } else { Err(ModelError::model("That face is not flat.")) }
    }

    /// A plane, with the axes of a sketch in it that holds none of its own. On a face, and on a plane parallel
    /// to one, only a document from before the fifth format has such a sketch, and it keeps the axes that
    /// Mahito had there then. All others are Fusion's.
    pub(crate) fn plane(&self, r: &mut PlaneRef) -> Result<Frame> {
        match r {
            PlaneRef::Origin(name) => origin_plane(name).ok_or_else(|| no_plane(name)),
            PlaneRef::Feature(id) => {
                let id = id.clone();
                let seat = self.seat(r)?;
                let older = self.model.output(&id).and_then(|o| o.older);
                Ok(older.unwrap_or_else(|| Axes::on_plane(&seat, self.model.doc.base(r)).frame()))
            }
            PlaneRef::Face(face) => {
                let (body, f) = self.flat_face(face)?;
                let brep = body.brep();
                let at = brep.faces[f].inside;
                Ok(sketch_frame(at, brep.normal(f, at)))
            }
        }
    }

    fn axis(&self, r: &mut AxisRef) -> Result<(V3, V3)> {
        match r {
            AxisRef::Origin(name) => match name.as_str() {
                "X" => Ok((V3::ZERO, V3::X)),
                "Y" => Ok((V3::ZERO, V3::Y)),
                "Z" => Ok((V3::ZERO, V3::Z)),
                _ => Err(ModelError::model(format!("There is no origin axis '{name}'."))),
            },
            AxisRef::Line([sketch, line]) => {
                let frame = self.feature_frame(sketch)?;
                match self.drawn_curve(sketch, line)?.and_then(|drawn| drawn.plain()) {
                    Some(Curve::Line { a, b }) => Ok((frame.at(a), (frame.at(b) - frame.at(a)).unit())),
                    _ => Err(ModelError::new("LOST_REFERENCE", format!("The line '{line}' is not in its sketch."))),
                }
            }
            AxisRef::Edge(edge) => {
                let (body, e) = self.edge(edge)?;
                let edge = &body.brep().edges[e];
                match &edge.curve {
                    EdgeCurve::Line => {
                        Ok((edge.points[0], (edge.points[edge.points.len() - 1] - edge.points[0]).unit()))
                    }
                    EdgeCurve::Circle { frame, .. } if !edge.inside => Ok((frame.o, frame.z)),
                    EdgeCurve::Ellipse { .. } => Err(ModelError::needs_fusion("The axis of an elliptical edge")),
                    _ => Err(ModelError::model("That edge has no axis.")),
                }
            }
            AxisRef::Face(face) => {
                let (body, f) = self.face(face)?;
                let surface = body.brep().surface(f);
                if let Surface::EllipticalCylinder { .. } = surface {
                    return Err(ModelError::needs_fusion("The axis of an elliptical face"));
                }
                surface.axis().ok_or_else(|| ModelError::model("That face has no axis."))
            }
            AxisRef::Feature(id) => self.constructed_axis(id),
        }
    }

    /// Whether anybody has looked which way the axis of a side of a loft points, or a straight edge of one. None if
    /// it is neither.
    fn lofted(&self, r: &mut AxisRef) -> Result<Option<bool>> {
        let (body, faces) = match r {
            AxisRef::Face(face) => self.face(face).map(|(body, f)| (body, vec![f as u32]))?,
            AxisRef::Edge(edge) => {
                let (body, e) = self.edge(edge)?;
                let edge = &body.brep().edges[e];
                if !matches!(edge.curve, EdgeCurve::Line) {
                    return Ok(None);
                }
                let faces = edge.faces.to_vec();
                (body, faces)
            }
            _ => return Ok(None),
        };
        let brep = body.brep();
        let labels = || faces.iter().map(|f| &brep.solid.faces[brep.faces[*f as usize].source as usize].label);
        let maker = |label: &mahito_kernel::Label| match &self.model.doc.feature(label.split(':').next()?)?.what {
            What::Loft(loft) => Some(loft),
            _ => None,
        };
        let Some(loft) = labels().find_map(maker) else { return Ok(None) };
        // Not of a copy, nor of the edges round an end or where a side closes.
        let side = |label: &mahito_kernel::Label| {
            maker(label) == Some(loft) && label.contains(":side:") && !label.contains('#')
        };
        let seam = matches!(faces[..], [one, two] if one == two);
        Ok(Some(datum::is_plain(loft) && !seam && labels().all(side)))
    }

    /// The bodies it made or changed.
    fn changed(&self) -> impl Iterator<Item = &Arc<Body>> {
        self.step.bodies.iter().filter(|b| self.step.output.bodies.contains(&b.id))
    }

    /// An error if a body with a free-form or an elliptical face cannot be measured. The others always can.
    fn measured(&mut self) -> Result<()> {
        let free = |b: &&Arc<Body>| b.solid.faces.iter().any(|f| f.surface.is_free_or_oval());
        for body in self.changed().filter(free).cloned().collect::<Vec<_>>() {
            if body.brep.get().is_none() {
                // A change works the feature out again, and mostly it comes to the same.
                let same = self.made(Job::Measured(body.solid.clone()))?;
                same.lumps().iter().for_each(|lump| _ = body.brep.set(lump.brep().clone()));
            }
            body.brep().check_measures()?;
        }
        Ok(())
    }

    fn run(&mut self, what: &mut What) -> Result<()> {
        match what {
            What::Sketch(s) => self.sketch(s),
            What::Plane(p) => {
                let moved = |base: Frame| Frame { o: base.o + base.z * self.value(&p.offset), ..base };
                let older = match &mut p.from {
                    face @ PlaneRef::Face(_) => Some(self.plane(face)?),
                    PlaneRef::Feature(id) => self.model.output(id).and_then(|o| o.older),
                    PlaneRef::Origin(_) => None,
                };
                let from = self.seat(&mut p.from)?;
                let frame = moved(Frame { z: older.map_or(from.z, |o| o.z), ..from });
                (self.step.output.frame, self.step.output.older) = (Some(frame), older.map(moved));
                Ok(())
            }
            What::Datum(d) => self.datum(d),
            What::Extrude(e) => self.extrude(e),
            What::Revolve(r) => self.revolve(r),
            What::Sweep(s) => self.sweep(s),
            What::Loft(l) => self.loft(l),
            What::Hole(h) => self.hole(h),
            What::Thread(t) => self.thread(t),
            What::Fillet(f) => self.blends(&mut f.sets, true),
            What::Chamfer(c) => self.blends(&mut c.sets, false),
            What::Shell(s) => self.shell(s),
            What::Combine(c) => self.combine(c),
            What::Mirror(Mirror { what: Repeated::Occurrences(_), .. }) => {
                Err(ModelError::needs_fusion("Mirroring a component"))
            }
            What::Mirror(m) => self.mirror(m),
            What::Rectangular(p) => self.rectangular(p),
            What::Along(p) => self.path_pattern(p),
            What::Circular(p) => {
                // As long as nobody knows better.
                self.otherwise = p.forward;
                let (o, mut d) = self.axis(&mut p.axis)?;
                let n = whole(self.value(&p.count), 1)?;
                let total = self.value(&p.angle);
                if p.impossible {
                    return Err(ModelError::model(
                        "A circular pattern goes round by at most 360 degrees, and by more than none.",
                    ));
                }
                let round = total.abs() > std::f64::consts::TAU - 1e-9;
                if matches!(p.axis, AxisRef::Edge(_)) && self.lofted(&mut p.axis)? == Some(false) {
                    return Err(sideways());
                }
                if let (AxisRef::Face(face), true) = (&mut p.axis, p.forward) {
                    let (body, f) = self.face(face)?;
                    match axis_way(self.model, body.brep(), f) {
                        Some(way) => {
                            self.otherwise = way.dot(d) < 0.0;
                            d = way;
                        }
                        None if round => self.otherwise = false, // It comes to the same.
                        None => return Err(pattern::unsure_about()),
                    }
                }
                if self.asleep {
                    return Ok(());
                }
                let step = if round { total / f64::from(n) } else { total / f64::from((n - 1).max(1)) };
                let (before, mut moves) = (p.before(n), Vec::new());
                for k in (0..n).map(|i| i64::from(i) - i64::from(before)).filter(|k| *k != 0) {
                    if p.without.contains(&k) {
                        self.left_out.insert(moves.len());
                    }
                    moves.push(([k, 0], Frame::rotation(o, d, step * k as f64)));
                }
                self.repeat(&p.what, moves)
            }
            What::Sheet(s) => self.sheet(s),
            What::Occurrence(o) => {
                if self.model.doc.component(&o.places).is_none() {
                    return Err(ModelError::model(format!("There is no component '{}'.", o.places)));
                }
                let at = Frame::from_matrix(&o.transform);
                self.step.places.insert(self.feature.clone(), at);
                self.step.output.frame = Some(at);
                Ok(())
            }
            What::Joint(j) => {
                let made = self.joint(j);
                if made.is_err() || self.asleep {
                    // Where its ends are may not have been looked at, and the format goes by that.
                    let _ = [&j.one, &j.two].map(|end| self.joint_end(&mut end.clone()));
                }
                made
            }
        }
    }

    fn sketch(&mut self, s: &mut Sketch) -> Result<()> {
        let before = s.frame.map(|axes| axes.frame());
        let frame = match (&mut s.plane, &mut s.frame) {
            (PlaneRef::Face(face), Some(axes)) => {
                let (body, f) = self.flat_face(face)?;
                let brep = body.brep();
                let known = self.model.doc.knows_sketches_on(brep.label(f)) && !self.model.was_unfolded(&body.solid);
                if !known && !axes.is_along(brep, f) {
                    return Err(ModelError::needs_fusion("A sketch on this face of sheet metal, which has turned,"));
                }
                *axes = axes.followed(brep, f)?;
                axes.frame()
            }
            (plane @ PlaneRef::Feature(_), Some(axes)) => {
                let seat = self.seat(plane)?;
                *axes = axes.along_plane(&seat);
                axes.frame()
            }
            (plane, _) => self.plane(plane)?,
        };
        // Projected curves follow their edges.
        let mut found = Vec::new();
        let (mut drawn, mut round) = (Vec::new(), Vec::<(String, Rounding)>::new());
        let over = before.is_some_and(|before| before.z.dot(frame.z) < 0.0);
        let borders: Vec<[String; 2]> =
            s.curves.iter().filter_map(|c| Some(c.projected.as_ref()?.between.clone())).collect();
        // The piece of each face on which the first of its curves begins, and the curves whose edge is on another.
        let (mut homes, mut away, mut regrouped) = (BTreeMap::new(), Vec::new(), false);
        let mut known = BTreeMap::new();
        for c in &mut s.curves {
            let Some(edge) = &mut c.projected else { continue };
            let of = c.face.as_ref().map(|face| face.face.clone());
            let home = of.as_ref().and_then(|of| homes.get(of));
            let (body, e, side) = self.outline_edge(edge, &mut c.face, home, &borders, &mut known)?;
            let brep = body.brep();
            if let (Some(of), Some(side)) = (of, side) {
                let own = (body.clone(), brep.edges[e].faces[side] as usize);
                if home.is_some_and(|home| (&home.0.id, home.1) != (&own.0.id, own.1)) {
                    away.push(c.id.clone());
                }
                let named = c.face.as_ref().is_some_and(|face| *face.face == **brep.label(own.1));
                regrouped |= !named || is_regrouped(&edge_names(brep, e), &edge.between);
                homes.entry(of).or_insert(own);
            }
            if let Some(mut curve) = project(&frame, brep, e) {
                if let (Drawn::Spline(s), None) = (&mut curve, side) {
                    // Beside the same face it goes on the same way, whichever way the edge runs by now.
                    let [left, right] = brep.edges[e].faces.map(|f| brep.label(f as usize));
                    let now = (left != right).then_some(left < right);
                    if c.ahead.zip(now).is_some_and(|(was, now)| was != now) {
                        *s = s.reversed();
                    }
                    c.ahead = c.ahead.or(now);
                }
                match side {
                    Some(side) => {
                        let ahead = is_ahead(brep, brep.edges[e].faces[side] as usize, &frame);
                        round.push((c.id.clone(), Rounding::new(curve, &frame, &brep.edges[e], side == 0, ahead)));
                    }
                    None => drawn.push((c.id.clone(), curve)),
                }
            }
            found.push((c.id.clone(), body, e));
        }
        s.regrouped = regrouped;
        if s.leans_on_unsure() {
            return Err(ModelError::needs_fusion(REGROUPED));
        }
        let stand_in = self.stand_ins(s, &mut round, &homes, &away, &frame)?;
        for c in &mut s.curves {
            c.stands_in = stand_in.contains(&c.id);
            if let (true, Some(face)) = (c.stands_in, &mut c.face)
                && let Some((body, f)) = homes.get(&face.face)
            {
                face.at = body.brep().faces[*f].inside.array();
            }
        }
        let now: BTreeMap<&str, bool> = round.iter().filter_map(|(id, now)| Some((id.as_str(), now.ahead?))).collect();
        // What hangs on such a spline goes another way on the near end of a body than on the far one.
        if s.curves.iter().any(|c| {
            let open = c.shape.ends().is_some_and(|[a, b]| a != b) && matches!(c.shape, Shape::ControlSpline { .. });
            let turned = c.ahead.zip(now.get(c.id.as_str())).is_some_and(|(was, now)| (was != over) != *now);
            open && c.face.is_some() && (over || turned)
        }) {
            return Err(ModelError::needs_fusion("A sketch with the splines of a face that has turned over"));
        }
        s.turned ^= over && !round.is_empty();
        let back = torn(s, &round, &drawn);
        round.iter_mut().filter(|(id, _)| back.contains(id)).for_each(|(_, now)| now.turn_back());
        let splines: Vec<(usize, Drawn)> = drawn
            .iter()
            .enumerate()
            .filter(|(_, (_, d))| matches!(d, Drawn::Spline(_)))
            .map(|(i, (_, d))| (i, d.clone()))
            .collect();
        keep_ends(s, &mut drawn, &before.unwrap_or(frame), &frame);
        // The points of a spline stay where they are too, but it begins in the other one if it runs the other way.
        for (i, as_it_runs) in splines {
            let (id, kept) = &mut drawn[i];
            if kept.at(0.0).dist(as_it_runs.at(0.0)) > 1e-6
                && let Some([start, end]) = ends_of(s, id)
            {
                s.set_ends(id, [end, start]);
                *kept = as_it_runs;
            }
        }
        let laps = laps(s, &round);
        let was = |id: &str| s.curve(id).and_then(|c| c.ahead).map(|was| was != over);
        let ahead: BTreeMap<&str, bool> =
            round.iter().filter_map(|(id, now)| Some((id.as_str(), now.ahead?))).collect();
        let is = |id: &str| ahead.get(id).copied();
        let turned = laps.iter().filter(|lap| over || was(&lap.id).zip(is(&lap.id)).is_some_and(|(was, is)| was != is));
        turn_measures(s, &turned.map(|lap| &lap.id).cloned().collect(), &laps);
        for (id, now) in &round {
            if let Some(c) = s.curves.iter_mut().find(|c| c.id == *id) {
                c.ahead = now.ahead.or(c.ahead);
            }
        }
        if !laps.is_empty() {
            go_round(s, &laps, &round, &mut drawn);
        }
        let feature = &self.feature;
        s.forget_own_points(|id| {
            // Whatever refers to a point does so by its name.
            let other = self.model.doc.timeline.iter().filter(|f| f.id != *feature);
            other.filter_map(|f| serde_json::to_string(&f.what).ok()).any(|what| what.contains(&format!("\"{id}\"")))
        });
        drawn.extend(round.into_iter().map(|(id, round)| (id, round.drawn)));
        follow(s, drawn.iter());
        // It would stay where it was, and what is built on it would be wrong.
        if found.iter().any(|(_, body, e)| project(&frame, body.brep(), *e).is_none()) {
            return Err(ModelError::needs_fusion("A sketch with a curve from an edge that has no formula any more"));
        }
        s.lacks.clear();
        if let PlaneRef::Face(face) = &mut s.plane {
            let (body, f) = self.face(face)?;
            let brep = body.brep();
            let own: Vec<usize> = brep.faces[f].loops.iter().flatten().map(|(e, _)| *e as usize).collect();
            let has = |e: &usize| found.iter().any(|(_, b, o)| b.id == body.id && o == e);
            let plain = |e: &usize| matches!(brep.edges[*e].curve, EdgeCurve::Line | EdgeCurve::Circle { .. });
            // An older document does not say so. It has all lines and circles, if any, unless somebody chose.
            let edges =
                *s.edges.get_or_insert_with(|| own.iter().any(&has) && own.iter().filter(|e| plain(e)).all(&has));
            if edges {
                s.lacks.extend(own.iter().filter(|e| !has(e)).map(|e| brep.edges[*e].middle().array()));
            }
            // Also with one of them deleted, Fusion has the others.
            if edges || s.curves.iter().any(|c| c.face.is_some()) {
                let unseen =
                    |e: &&usize| !has(e) && brep.edges[**e].length > 1e-6 && project(&frame, brep, **e).is_none();
                self.step.output.unseen = own.iter().filter(unseen).map(|e| brep.edges[*e].points.clone()).collect();
            }
        }
        let values: Vec<f64> = s.dimensions.iter().map(|d| self.value(&d.value)).collect();
        s.solve(&values).map_err(|unmet| unmet.error)?;
        if let Some(why) = s.undrawn() {
            return Err(why.into());
        }
        self.step.output.frame = Some(frame);
        Ok(())
    }

    /// The edge that a curve of a sketch follows, and on which side of it the face is that it came with, if that is
    /// there: one whose face is gone goes on as if it had come by itself. `home` is the piece of that face that its
    /// outline goes on with, once that is known, and `borders` has the faces at each edge in the sketch.
    fn outline_edge(
        &self,
        edge: &mut EdgeRef,
        face: &mut Option<FaceRef>,
        home: Option<&(Arc<Body>, usize)>,
        borders: &[[String; 2]],
        known: &mut BTreeMap<(String, usize), FaceRef>,
    ) -> Result<(Arc<Body>, usize, Option<usize>)> {
        // What was whole when the curve came has nothing in `beside`. That stays so while it is in pieces, for the
        // same one to be found whatever happens in between.
        let whole = |face: &FaceRef| face.beside.is_empty() && Faces::called(&face.face, self.own()).0.len() > 1;
        let of = match (home, face.as_mut()) {
            (Some(home), _) => Some(home.clone()),
            (_, Some(face)) if whole(face) => find_face(self.own(), face).map(|(body, f)| (body.clone(), f)),
            (_, Some(face)) => {
                let mut now = face.clone();
                let found = self.face(&mut now).ok();
                if now.face == face.face || !alike(&now.face, &face.face) {
                    *face = now;
                }
                found
            }
            _ => None,
        };
        let piece = of.as_ref().and_then(|of| self.piece(edge, borders, of, home.is_some()));
        let was_whole = piece.as_ref().is_some_and(|(_, divided)| *divided) && edge.beside.is_empty();
        let (body, e) = match piece {
            Some((piece, _)) => piece,
            None => self.where_edge(edge)?,
        };
        // It keeps the curves that its sides had, to be the same line when they come apart or together again.
        if was_whole || is_regrouped(&edge_names(body.brep(), e), &edge.between) {
            edge.at = body.brep().edges[e].middle().array();
        } else {
            renew_edge(edge, edge_ref(self.own(), body.brep(), e, &Frame::WORLD));
        }
        let called =
            |name: &str| body.brep().edges[e].faces.iter().position(|f| alike(body.brep().label(*f as usize), name));
        let side = of.and_then(|of| side_of(&of, &body, e).or_else(|| called(&face.as_ref()?.face)));
        if let (Some(side), Some(face)) = (side, face) {
            let (brep, f) = (body.brep(), body.brep().edges[e].faces[side] as usize);
            if whole(face) || (*face.face != **brep.label(f) && alike(brep.label(f), &face.face)) {
                face.at = brep.faces[f].inside.array();
            } else {
                let now = known.entry((body.id.clone(), f));
                renew_face(face, now.or_insert_with(|| face_ref(self.own(), brep, f, &Frame::WORLD)).clone());
            }
        }
        Ok((body, e, side))
    }

    /// The edge for a curve that came with a face, and whether that is in pieces now. Then it is the one on the piece of
    /// that face that the curve goes on with, if that is `known`. If the edge was whole when the curve came, it is the
    /// first of those on the way round.
    fn piece(
        &self,
        edge: &EdgeRef,
        borders: &[[String; 2]],
        face: &(Arc<Body>, usize),
        known: bool,
    ) -> Option<((Arc<Body>, usize), bool)> {
        let mut pieces = Edges::between(&edge.between, self.own());
        if let [(body, e)] = pieces.0[..] {
            return Some(((body.clone(), e), false));
        }
        let at_home = |(b, e): &(&Arc<Body>, usize)| {
            known && b.id == face.0.id && b.brep().edges[*e].faces.contains(&(face.1 as u32))
        };
        if pieces.0.iter().any(at_home) {
            pieces.0.retain(at_home);
        }
        let near = pieces.best(edge)?;
        let ends = |(b, e): &(&Arc<Body>, usize)| {
            let points = &b.brep().edges[*e].points;
            [points[0], points[points.len() - 1]]
        };
        // Where a piece begins, and where it ends.
        let way = |piece: &(&Arc<Body>, usize)| {
            let [a, b] = ends(piece);
            side_of(face, piece.0, piece.1).map(|side| if side == 0 { [a, b] } else { [b, a] })
        };
        let first = if !edge.beside.is_empty() {
            None
        } else if matches!(near.0.brep().edges[near.1].curve, EdgeCurve::Line) {
            let [from, to] = way(&near)?;
            let along = (to - from).unit();
            let far = |p: V3| (p - from).cross(along).len();
            let in_line = pieces.0.iter().filter_map(|piece| Some((piece, way(piece)?)));
            let in_line = in_line.filter(|(_, [a, b])| far(*a) < 1e-6 && far(*b) < 1e-6 && (*b - *a).dot(along) > 0.0);
            in_line.min_by(|(_, p), (_, q)| p[0].dot(along).total_cmp(&q[0].dot(along))).map(|(piece, _)| *piece)
        } else {
            // What is round begins where another of the edges in the sketch ends.
            let others = borders.iter().filter(|names| !same_edge(names, &edge.between));
            let corners: Vec<V3> =
                others.flat_map(|names| Edges::between(names, self.own()).0).flat_map(|e| ends(&e)).collect();
            let begins = |piece: &&(&Arc<Body>, usize)| {
                way(piece).is_some_and(|[p, _]| corners.iter().any(|corner| corner.dist(p) < 1e-6))
            };
            pieces.0.iter().find(begins).copied()
        };
        let (body, e) = first.unwrap_or(near);
        Some(((body.clone(), e), true))
    }

    /// Closes the outlines of faces that fell apart, as Fusion does: a line whose edge is on another piece goes along
    /// the side of the groove, between the lines it was between. Gives those that do.
    fn stand_ins(
        &self,
        s: &Sketch,
        round: &mut [(String, Rounding)],
        homes: &BTreeMap<String, (Arc<Body>, usize)>,
        away: &[String],
        plane: &Frame,
    ) -> Result<Vec<String>> {
        let of = |id: &str| s.curve(id).and_then(|c| Some(&c.face.as_ref()?.face));
        let meets_edge = |id: &str, at: V2| {
            let between = s.curve(id).and_then(|c| c.projected.as_ref()).map(|edge| &edge.between);
            let pieces = between.map(|names| Edges::between(names, self.own()).0).unwrap_or_default();
            pieces.iter().any(|(b, e)| {
                let points = &b.brep().edges[*e].points;
                meets(plane.flat(points[0]), at) || meets(plane.flat(points[points.len() - 1]), at)
            })
        };
        let mut found = Vec::new();
        for id in away {
            let laps = laps(s, round);
            let Some(own) = laps.iter().find(|lap| lap.id == *id) else { continue };
            let next_to = |at: V2| {
                let others = laps.iter().filter(|lap| Some(&lap.of) == of(id) && !away.contains(&lap.id));
                others.into_iter().find(|lap| meets_edge(&lap.id, at))
            };
            let (from, to) = match (next_to(own.from), next_to(own.to)) {
                (None, None) => continue,
                (Some(before), Some(after)) => (before.to, after.from),
                _ => return Err(ModelError::needs_fusion(FELL_APART)),
            };
            let home = of(id).and_then(|of| homes.get(of));
            let along = home.is_some_and(|(body, f)| {
                let brep = body.brep();
                brep.faces[*f].loops.iter().flatten().any(|(e, forward)| {
                    let edge = &brep.edges[*e as usize];
                    let (a, b) = (plane.flat(edge.points[0]), plane.flat(edge.points[edge.points.len() - 1]));
                    let (a, b) = if *forward { (a, b) } else { (b, a) };
                    matches!(edge.curve, EdgeCurve::Line) && meets(a, from) && meets(b, to)
                })
            });
            let measured = s.constraints.iter().map(|c| &c.on).chain(s.dimensions.iter().map(|d| &d.on));
            let straight = s.curve(id).is_some_and(|c| matches!(c.shape, Shape::Line { .. }));
            // In Fusion the line itself stays on its edge, and what goes by it does too.
            if !along || !straight || measured.into_iter().any(|on| on.contains(id)) {
                return Err(ModelError::needs_fusion(FELL_APART));
            }
            found.push((id.clone(), Curve::Line { a: from, b: to }));
        }
        for (id, line) in &found {
            if let Some((_, now)) = round.iter_mut().find(|(own, _)| own == id) {
                (now.drawn, now.first) = (Drawn::Plain(*line), 0);
            }
        }
        Ok(found.into_iter().map(|(id, _)| id).collect())
    }

    /// The curve of a sketch that an axis or a path goes by.
    fn drawn_curve(&self, sketch: &str, curve: &str) -> Result<Option<Drawn>> {
        let Some(s) = self.model.doc.sketch(sketch) else { return Ok(None) };
        let Some(c) = s.curve(curve) else { return Ok(None) };
        sure(s, curve)?;
        if c.stands_in { Err(ModelError::needs_fusion(FELL_APART)) } else { Ok(Some(s.geometry(c))) }
    }

    /// The profiles a feature names, in their plane.
    fn profiles(&self, refs: &mut Vec<ProfileRef>) -> Result<(Frame, Vec<Profile>)> {
        let first = refs.first().ok_or_else(|| ModelError::model("There is no profile to work on."))?.sketch.clone();
        let frame = self.feature_frame(&first)?;
        for r in &*refs {
            if r.sketch != first && !self.feature_frame(&r.sketch)?.near(&frame, 1e-7) {
                return Err(ModelError::needs_fusion("One feature from profiles in different planes"));
            }
        }
        let mut found = self.model.meant(refs)?;
        if refs.iter().any(|r| r.loops.is_empty()) {
            let mut exact = Vec::new();
            for id in sketches(refs) {
                let Some(sketch) = self.model.doc.sketch(id) else { continue };
                let own = refs.iter().zip(&found).filter(|(r, _)| r.sketch == *id);
                if let Some((lost, _)) = own.clone().find(|(_, (found, _))| found.is_empty()) {
                    return Err(no_longer_closed(lost));
                }
                exact.extend(sketch.refer(id, own.flat_map(|(_, (found, _))| found.clone()).collect())?);
            }
            *refs = exact;
            found = self.model.meant(refs)?;
        }
        if let (Some(lost), true) = (refs.first(), found.iter().all(|(found, _)| found.is_empty())) {
            return Err(no_longer_closed(lost));
        }
        for (r, (found, _)) in refs.iter_mut().zip(&found) {
            let Some(sketch) = self.model.doc.sketch(&r.sketch) else { continue };
            sketch.still_means(r, found).map_err(ModelError::needs_fusion)?;
        }
        for (r, (found, whole)) in refs.iter_mut().zip(&found) {
            // One that is only beside its line for now is picked as it was, for when that comes back.
            if let (Some(f), Some(whole)) = (found.first(), whole) {
                f.renew(r, *whole);
            }
        }
        // One sweep for what touches: Fusion has one outline there, whose edges all run the same way.
        let mut out = Vec::new();
        for id in sketches(refs) {
            let Some(sketch) = self.model.doc.sketch(id) else { continue };
            let own: Vec<Found> =
                refs.iter().zip(&found).filter(|(r, _)| r.sketch == *id).flat_map(|(_, (f, _))| f).cloned().collect();
            for whole in sketch.together(&own, |curve| format!("{id}.{curve}"))? {
                let whole = whole.exact()?;
                let unseen = self.model.output(id).map_or(&[][..], |o| &o.unseen);
                if unseen.iter().any(|edge| enters(&edge.iter().map(|p| frame.flat(*p)).collect::<Vec<_>>(), &whole)) {
                    return Err(ModelError::needs_fusion(
                        "A profile over an edge without a formula, which its sketch lacks,",
                    ));
                }
                out.push(whole);
            }
        }
        Ok((frame, out))
    }

    fn label(&self, end: &str) -> mahito_kernel::Label {
        format!("{}:{end}", self.feature).into()
    }

    /// The ends of what this feature sweeps. How Fusion ranks them against the sides is read off
    /// from what it makes: see `Face::rank`.
    fn ends(&self, ranks: [i32; 2], ways: Ways, up: V3) -> Ends {
        Ends { start: self.label("start"), end: self.label("end"), ranks, ways, up, laid: [None; 3] }
    }

    /// How the edges run that a sweep has with `end`, in the plane of its sketch: those of the outline as their curves
    /// were drawn, and those of a hole round it. `up` says whether it goes from there the way the sketch looks. A curve
    /// that was in a hole when the feature was made and is in the outline now, or the reverse, goes on as it did. A side
    /// of curves that were drawn against each other is left out, as no rule was found for it.
    fn settled(&self, refs: &[ProfileRef], plane: &Frame, profile: &Profile, up: bool, end: &str) -> Vec<Run> {
        let along = |name: &str, curve: &Stretch| {
            let (id, of) = name.split_once('.')?;
            let sketch = self.model.doc.sketch(id)?;
            let of = sketch.curve(of)?;
            match (&curve.curve, sketch.geometry(of)) {
                // An arc goes round to the left, however it was drawn, unless it was told to look down. An ellipse goes
                // round away from its second axis and an arc of one towards it, or the reverse if that is the longer.
                (Drawn::Plain(Curve::Arc { sweep, .. }) | Drawn::Oval(Oval { sweep, .. }), _) => {
                    let (major, side) = match &of.shape {
                        Shape::Ellipse { major, minor, .. } => (major, -minor),
                        Shape::EllipseArc { major, minor, .. } => (major, *minor),
                        _ => return Some((*sweep > 0.0) != of.turned),
                    };
                    let long = major[0].hypot(major[1]);
                    Some((*sweep > 0.0) == ((side > 0.0) != (side.abs() > long * (1.0 + 1e-7))))
                }
                (Drawn::Spline(_), _) => Some(curve.from < curve.to),
                (Drawn::Plain(Curve::Line { a, b }), Drawn::Plain(Curve::Line { a: p, b: q })) => {
                    let frame = self.feature_frame(id).ok()?;
                    Some((frame.at(q) - frame.at(p)).dot(plane.at(*b) - plane.at(*a)) > 0.0)
                }
                _ => None,
            }
        };
        // A reference to a profile keeps the loops it had then, but does not say what several make together.
        let kept =
            LazyCell::new(|| self.model.meant(refs).is_ok_and(|all| all.iter().all(|(_, whole)| *whole == Some(true))));
        let hole = |now: bool, name: &str| {
            let mut then = Vec::new();
            for r in refs {
                let curve = name.strip_prefix(&r.sketch).and_then(|curve| curve.strip_prefix('.'));
                let has = |l: &[String]| l.iter().any(|c| Some(c.strip_prefix('-').unwrap_or(c)) == curve);
                then.extend(r.loops.iter().enumerate().filter(|(_, l)| has(l)).map(|(i, _)| i > 0));
            }
            let then = if let [one] = then[..] { one } else { now || then.contains(&true) };
            if then != now && *kept { now } else { then }
        };
        let mut settled = Vec::new();
        for (i, (curve, label)) in profile.loops.iter().enumerate().flat_map(|(i, l)| l.iter().map(move |c| (i, c))) {
            let mut ways =
                parts(label).1.split('+').map(|name| if hole(i > 0, name) { Some(true) } else { along(name, curve) });
            let first = ways.next().flatten();
            if let Some(way) = first.filter(|_| ways.all(|way| way == first)) {
                settled.push(Run { side: label.clone(), end: self.label(end), left: way != up, shared: false });
            }
        }
        settled
    }

    /// Side faces carry the feature as well as the curve: `f2:side:f1.c3`. Curves that go on in each other make
    /// one face, as in Fusion, if this is not an older feature: see [`Extrude::joined`].
    fn owned(&self, profile: Profile, joined: bool) -> Profile {
        let profile = if joined { profile.joined() } else { profile };
        let own = |l: Loop| l.into_iter().map(|(c, label)| (c, self.label(&format!("side:{label}")))).collect();
        Profile { loops: profile.loops.into_iter().map(own).collect() }
    }

    fn extrude(&mut self, e: &mut Extrude) -> Result<()> {
        let mut swept = Vec::new();
        let from = match &e.open {
            Some(line) => vec![self.wall_along(line, e)?],
            None => self.areas(&mut e.profiles, &mut e.faces)?,
        };
        self.within_reach(e)?;
        for (home, y, profiles) in from {
            let (plane, reach) = self.reach(e, home)?;
            // A wall goes along the outline of them all, also if they are of several sketches.
            let profiles = if e.thin.is_some() && profiles.len() > 1 { areas::together(&profiles)? } else { profiles };
            swept.extend(profiles.into_iter().map(|profile| (y, plane, reach.clone(), profile)));
        }
        let from = swept.iter().map(|(_, plane, reach, profile)| (*plane, reach.from, profile));
        self.beside(&e.extent, &from.collect::<Vec<_>>())?;
        let mut shapes: Vec<Recipe> = Vec::new();
        for (y, plane, reach, profile) in swept {
            self.unbroken(&e.extent, &plane, &profile)?;
            let mut parts = match &e.thin {
                Some(thin) => self.walled(e, thin, plane, &reach, profile)?,
                None => self.drawn(e, plane, &reach, &self.owned(profile, e.joined))?,
            };
            parts.iter_mut().for_each(|part| spans::lay(part, e, y, &plane, &reach));
            shapes.append(&mut parts);
        }
        // Each looks for something round, or a body, where it is itself.
        if shapes.iter().any(|shape| shape.finds_its_end() && shape.way().dot(shapes[0].way()) < 0.0) {
            return Err(until::on_both_sides());
        }
        let tool = |shape| Tool {
            shape,
            operation: e.operation,
            bodies: e.bodies.clone(),
            first: false,
            own: Vec::new(),
            copy: None,
        };
        self.apply(shapes.into_iter().map(tool).collect())
    }

    fn revolve(&mut self, r: &mut Revolve) -> Result<()> {
        let areas = self.areas(&mut r.profiles, &mut r.faces)?;
        let (o, d) = self.axis(&mut r.axis)?;
        if areas.iter().any(|(plane, ..)| d.dot(plane.z).abs() > 1e-7 || (o - plane.o).dot(plane.z).abs() > 1e-6) {
            return Err(ModelError::model("The axis is not in the profile's plane."));
        }
        let angle = self.value(&r.angle);
        let full = angle.abs() > std::f64::consts::TAU - 1e-9;
        // Fusion makes the two ways one after the other, and the round edges tell. An older document has them all alike.
        let both = angle > 0.0
            && match &r.against {
                Some(against) => self.value(against) > 0.0,
                None => r.symmetric && !full && r.forward,
            };
        let (start, sweep) = match &r.against {
            Some(against) => turns::both_ways(angle, self.value(against))?,
            None if r.symmetric && !full => (-angle, 2.0 * angle),
            None => (0.0, angle),
        };
        // With both angles on one side of the profile it turns on from the one nearer to that.
        let on = r.forward && r.against.is_some() && start * (start + sweep) > 0.0;
        let back = on && start < 0.0;
        let (start, sweep) = if back { (start + sweep, -sweep) } else { (start, sweep) };
        self.otherwise |= r.forward && !full && (both || !r.symmetric);
        if both
            && r.against.is_some()
            && areas.iter().flat_map(|(.., all)| all).any(|profile| profile.plain().is_none())
        {
            return Err(ModelError::needs_fusion(
                "A revolution with an angle each way of a profile with an ellipse or a spline round it",
            ));
        }
        let mut tools = Vec::new();
        for (plane, y, profile) in
            areas.into_iter().flat_map(|(plane, y, all)| all.into_iter().map(move |p| (plane, y, p)))
        {
            // The side of the axis the profile is on becomes its outward direction.
            let out = d.cross(plane.z);
            let side = profile
                .curves()
                .map(|(c, _)| (plane.at(c.at(0.5)) - o).dot(out))
                .fold(0.0, |a: f64, b| if b.abs() > a.abs() { b } else { a })
                .signum();
            let x = out * side;
            // Fusion always turns the profile towards its sketch's normal first.
            let d = if d.cross(x).dot(plane.z) < 0.0 { -d } else { d };
            let axis = Frame::new(o, d, x);
            let mirrored = x.cross(d).dot(plane.z) < 0.0;
            let map = |p: V2| {
                let q = plane.at(p) - o;
                v2(q.dot(x), q.dot(d))
            };
            let profile = self.owned(profile, r.joined);
            let on_axis = |label: &mahito_kernel::Label| {
                let own = |(_, name): &&(Stretch, mahito_kernel::Label)| name == label;
                profile.curves().find(own).is_some_and(|(c, _)| {
                    [0.0, 0.5, 1.0].iter().all(|t| (plane.at(c.at(*t)) - o).cross(d).len() < 1e-6)
                })
            };
            let ways = if !r.forward || !r.faces.is_empty() {
                Ways::Old
            } else if full {
                Ways::RANKS
            } else {
                let up = angle > 0.0 || r.to.is_some();
                let runs = self.settled(&r.profiles, &plane, &profile, up, "start");
                let (axis, mut runs): (Vec<_>, Vec<_>) = runs.into_iter().partition(|run| on_axis(&run.side));
                if r.symmetric || r.against.is_some() {
                    runs.clear();
                }
                // On the axis the two ends meet, and that edge goes by its line however far it turns. Up to something it
                // goes round the start.
                let way = |run: &Run| run.left || r.to.is_some();
                if let Some(first) = axis.first().filter(|first| axis.iter().all(|run| way(run) == way(first))) {
                    runs.push(Run { side: self.label("end"), left: way(first), ..first.clone() });
                }
                Ways::Settled(runs)
            };
            // What is not settled runs as in an extrusion: round the way it goes from the profile.
            let one_way = !r.symmetric && r.against.is_none();
            let ranks = [if on || one_way && (angle > 0.0) == r.forward { -1 } else { 1 }, 1];
            let order = if !both {
                0
            } else if mirrored {
                -1
            } else {
                1
            };
            // A sketch on either end lies as one on the profile, turned as far as that end is.
            let turned = |angle: f64| Some(if y == UNKNOWN { y } else { Frame::rotation(V3::ZERO, d, angle).dir(y) });
            let profile = profile.mapped(map, mirrored);
            tools.push(Tool {
                shape: match &mut r.to {
                    Some(to) => {
                        let laid = [None, turned(0.0), None];
                        self.turned_to(to, axis, profile, Ends { laid, ..self.ends([-1, 1], ways, plane.y) })?
                    }
                    None => {
                        let mut ends = Ends {
                            laid: [None, turned(start), turned(start + sweep)],
                            ..self.ends(ranks, ways, plane.y)
                        };
                        if back {
                            std::mem::swap(&mut ends.start, &mut ends.end);
                        }
                        Recipe::Turned { axis, profile, start, sweep, ends, up: V3::ZERO, order }
                    }
                },
                operation: r.operation,
                bodies: r.bodies.clone(),
                first: false,
                own: Vec::new(),
                copy: None,
            });
        }
        self.apply(tools)
    }

    /// The curves of a path, one after the other.
    fn path(&self, refs: &mut [PathRef]) -> Result<Path> {
        let mut curves = Vec::new();
        for (i, r) in refs.iter_mut().enumerate() {
            let name = match &r {
                PathRef::Curve([sketch, curve]) => format!("{sketch}.{curve}"),
                PathRef::Edge(_) => format!("edge{i}"),
            };
            curves.push((self.leg(r)?, name.into()));
        }
        Ok(Path::new(curves)?)
    }

    /// A curve of a sketch as it was drawn, or an edge.
    fn leg(&self, r: &mut PathRef) -> Result<Leg> {
        Ok(match r {
            PathRef::Curve([sketch, curve]) => {
                let frame = self.feature_frame(sketch)?;
                let drawn = self.drawn_curve(sketch, curve)?;
                let lost = || format!("The path's curve '{curve}' is not in its sketch.");
                let drawn = drawn.ok_or_else(|| ModelError::new("LOST_REFERENCE", lost()))?.plain();
                match drawn.ok_or_else(|| ModelError::needs_fusion("Following an ellipse or a spline"))? {
                    Curve::Line { a, b } => Leg::Line { a: frame.at(a), b: frame.at(b) },
                    arc @ Curve::Arc { c, sweep, .. } => Leg::Arc {
                        c: frame.at(c),
                        z: frame.z * sweep.signum(),
                        a: frame.at(arc.at(0.0)),
                        sweep: sweep.abs(),
                    },
                }
            }
            PathRef::Edge(edge) => {
                let (body, e) = self.edge(edge)?;
                let edge = &body.brep().edges[e];
                match &edge.curve {
                    EdgeCurve::Line => Leg::Line { a: edge.points[0], b: edge.points[edge.points.len() - 1] },
                    EdgeCurve::Circle { frame, r, start, sweep } if !edge.inside => Leg::Arc {
                        c: frame.o,
                        z: frame.z,
                        a: frame.at(v2(r * start.cos(), r * start.sin())),
                        sweep: *sweep,
                    },
                    _ => return Err(ModelError::needs_fusion("Following a curve that is not a line or an arc")),
                }
            }
        })
    }

    /// Where the profiles of a sweep are, and the path from there with how far along it they are.
    fn way(&mut self, s: &mut Sweep) -> Result<(Frame, Vec<Profile>, Path, f64)> {
        let (plane, profiles) = self.profiles(&mut s.profiles)?;
        // With the point half way each curve, so that a circle counts from its middle.
        let curves = profiles.iter().flat_map(Profile::curves);
        let places: Vec<V3> =
            curves.flat_map(|(c, _)| [c.start(), c.at((c.from + c.to) * 0.5)]).map(|p| plane.at(p)).collect();
        let (path, at) = self.path(&mut s.path)?.from_profile(&plane, centre(&places))?;
        Ok((plane, profiles, path, at))
    }

    fn sweep(&mut self, s: &mut Sweep) -> Result<()> {
        let (plane, profiles, path, at) = self.way(s)?;
        if s.parallel && !path.is_straight() {
            return Err(ModelError::needs_fusion("A sweep in parallel orientation along more than one straight line"));
        }
        for (angle, what) in [(&s.twist, "A sweep with a twist"), (&s.taper, "A sweep with a taper")] {
            if self.value(angle) != 0.0 {
                return Err(ModelError::needs_fusion(what));
            }
        }

        let one = self.value(&s.one);
        let two = if both_ways(&path, at) { s.two.as_ref().map_or(1.0, |two| self.value(two)) } else { 1.0 };
        let all = |part: f64| part > 1.0 - 1e-9;
        let within = |part: f64| (0.0..=1.0 + 1e-9).contains(&part) && (part > 0.0 || path.closed);
        if !within(one) || !within(two) || one + two == 0.0 {
            return Err(ModelError::model(if path.closed {
                "The distances of a sweep are the parts of the path it takes each way: from 0 to 1, and not both 0."
            } else {
                "The distance of a sweep is the part of the path it takes: above 0 and at most 1."
            }));
        }
        let len = path.len();
        let whole = if path.closed { all(one) || (one + two - 1.0).abs() < 1e-6 } else { all(one) && all(two) };
        let (path, at) = if whole {
            (path, at)
        } else if path.closed {
            // Fusion leaves out the other side where the two would overlap.
            let two = if one + two > 1.0 { 0.0 } else { two };
            (path.part(at - two * len, at + one * len), two * len)
        } else {
            (path.part(at * (1.0 - two), at + (len - at) * one), at * two)
        };
        let begins = !path.closed && at < 1e-6;
        let up = path.sets_off().dot(plane.z) > 0.0;
        let hole = |p: &Profile| p.loops.len() > 1 && path.is_simple(p);
        self.otherwise |= s.forward && begins && up && profiles.iter().any(hole);
        let tools = profiles.into_iter().map(|profile| {
            let profile = self.owned(profile, s.joined);
            let ways = match (s.forward, begins) {
                (false, _) => Ways::Old,
                (_, false) => Ways::RANKS,
                _ => Ways::Settled(self.settled(&s.profiles, &plane, &profile, up, "start")),
            };
            let ends = self.ends([if begins && up { -1 } else { 1 }, 1], ways, plane.y);
            Tool {
                shape: Recipe::Swept { plane, profile, path: path.clone(), at, ends },
                operation: s.operation,
                bodies: s.bodies.clone(),
                first: false,
                own: Vec::new(),
                copy: None,
            }
        });
        self.apply(tools.collect())
    }

    fn loft(&mut self, l: &mut Loft) -> Result<()> {
        let last = l.sections.len().saturating_sub(1);
        let mut leave = [Leave::Free; 2];
        let mut sections = Vec::new();
        for (i, section) in l.sections.iter_mut().enumerate() {
            sections.push(match &mut section.through {
                Through::Profiles(refs) => {
                    let (plane, mut profiles) = self.profiles(refs)?;
                    if profiles.len() > 1 {
                        return Err(ModelError::needs_fusion("A loft of profiles that do not touch"));
                    }
                    let bent = || ModelError::needs_fusion("A loft of a profile with an ellipse or a spline");
                    let mut loops = self.owned(profiles.remove(0), true).plain().ok_or_else(bent)?;
                    if loops.len() > 1 {
                        return Err(ModelError::needs_fusion("A loft of a profile with a hole in it"));
                    }
                    kernel::Section::Region { plane, outline: loops.remove(0) }
                }
                Through::Face(face) => self.outline_of(face)?,
                Through::Point([sketch, point]) => {
                    let frame = self.feature_frame(sketch)?;
                    let drawn = self.model.doc.sketch(sketch);
                    drawn.map_or(Ok(()), |s| sure(s, point))?;
                    let drawn = drawn.and_then(|s| s.point(point)).map(|p| p.at);
                    let lost = || format!("The loft's point '{point}' is not in its sketch.");
                    let [x, y] = drawn.ok_or_else(|| ModelError::new("LOST_REFERENCE", lost()))?;
                    kernel::Section::Point { at: frame.at(v2(x, y)), normal: frame.z }
                }
            });
            let Some(end) = &section.end else { continue };
            if i != 0 && i != last {
                return Err(ModelError::model("Only the first and the last section of a loft have an end condition."));
            }
            leave[usize::from(i != 0)] = match end {
                EndCondition::Direction { angle, weight } => {
                    Leave::Direction { angle: self.value(angle), weight: self.value(weight) }
                }
                EndCondition::Tangent { weight } => Leave::Level { weight: self.value(weight) },
            };
        }
        let (patches, caps) = kernel::loft(&sections, leave, l.closed, &self.ends([-1, 1], Ways::RANKS, V3::ZERO))?;
        let shape = Recipe::Lofted { patches, caps };
        self.apply(vec![Tool {
            shape,
            operation: l.operation,
            bodies: l.bodies.clone(),
            first: false,
            own: Vec::new(),
            copy: None,
        }])
    }

    /// What is round a flat face, with the sides called after the faces beyond.
    fn outline_of(&self, face: &mut FaceRef) -> Result<kernel::Section> {
        let (body, f) = self.face(face)?;
        let brep = body.brep();
        if !brep.surface(f).is_plane() {
            return Err(ModelError::needs_fusion("A loft of a face that is not flat"));
        }
        let [border] = &brep.faces[f].loops[..] else {
            return Err(ModelError::needs_fusion("A loft of a face with a hole in it"));
        };
        if border.len() == 1 && self.model.was_unfolded(&body.solid) {
            return Err(ModelError::needs_fusion("A loft of a round face on a body with a flange that was unfolded"));
        }
        let at = brep.faces[f].inside;
        let out = brep.normal(f, at);
        // A circle on it runs as the edge does.
        let against = matches!(&border[..], [(e, _)] if brep.edges[*e as usize].heads().dot(out) < 0.0);
        let plane = sketch_frame(at, if against { -out } else { out });
        let flat = |p: V3| plane.flat(p);
        let curve = |&(e, forward): &(u32, bool)| {
            let edge = &brep.edges[e as usize];
            let ends = [edge.points[0], edge.points[edge.points.len() - 1]].map(flat);
            let [a, b] = if forward { ends } else { [ends[1], ends[0]] };
            let drawn = match &edge.curve {
                EdgeCurve::Line => Curve::Line { a, b },
                EdgeCurve::Circle { frame, r, sweep, .. } if !edge.inside => {
                    let c = flat(frame.o);
                    let way = frame.z.dot(plane.z).signum() * if forward { 1.0 } else { -1.0 };
                    Curve::Arc { c, r: *r, start: (a - c).angle(), sweep: way * sweep }
                }
                _ => return Err(ModelError::needs_fusion("A loft of a face with other edges than lines and arcs")),
            };
            let beyond = edge.faces[usize::from(edge.faces[0] == f as u32)];
            // What comes after a `#` is what repeated a face, and nothing repeated these.
            let name = brep.label(beyond as usize).replace('#', "~");
            Ok((drawn, self.label(&format!("side:{name}"))))
        };
        Ok(kernel::Section::Region { plane, outline: border.iter().map(curve).collect::<Result<_>>()? })
    }

    fn hole(&mut self, h: &mut Hole) -> Result<()> {
        let frame = self.feature_frame(&h.sketch)?;
        let mut radius = self.value(&h.diameter) * 0.5;
        let tip = self.value(&h.tip);
        if radius <= 0.0 {
            return Err(ModelError::model("A hole needs a diameter above zero."));
        }
        if let Some(thread) = &h.thread {
            radius = thread_radius(thread, true)?;
        }
        let through = h.depth.is_none();
        let depth = match &h.depth {
            Some(q) => self.value(q),
            None => {
                let bounds = Bounds::of(self.own().flat_map(|b| {
                    let b = b.solid.bounds();
                    [b.min, b.max]
                }));
                bounds.size() + (bounds.centre() - frame.o).len() + 1.0
            }
        };
        if depth <= 0.0 {
            return Err(ModelError::model("A hole needs a depth above zero."));
        }
        // The half outline, going down: from the rim, past any head, to the tip.
        let mut outline = Vec::new();
        match &h.head {
            Some(Head::Counterbore { diameter, depth: down }) => {
                let (r, down) = (self.value(diameter) * 0.5, self.value(down));
                if r <= radius || down >= depth {
                    return Err(ModelError::model("A counterbore must be wider and shallower than its hole."));
                }
                outline.extend([(v2(r, 0.0), "bore"), (v2(r, down), "step"), (v2(radius, down), "wall")]);
            }
            Some(Head::Countersink { diameter, angle }) => {
                let (r, angle) = (self.value(diameter) * 0.5, self.value(angle));
                let down = (r - radius) / (angle * 0.5).tan();
                if r <= radius || down >= depth {
                    return Err(ModelError::model("A countersink must be wider than its hole, and end before it."));
                }
                outline.extend([(v2(r, 0.0), "sink"), (v2(radius, down), "wall")]);
            }
            None => outline.push((v2(radius, 0.0), "wall")),
        }
        if !(tip > 0.0 && tip < std::f64::consts::PI + 1e-9) {
            return Err(ModelError::model("A hole's tip angle is above 0 and at most 180 degrees."));
        }
        outline.push((v2(radius, depth), "tip"));
        let flat = through || (tip - std::f64::consts::PI).abs() < 1e-9;
        outline.push((v2(0.0, if flat { depth } else { depth + radius / (tip * 0.5).tan() }), "axis"));
        outline.push((v2(0.0, 0.0), "mouth"));
        // Fusion lays a sketch on the floor of a hole by the axis the hole is nearest to.
        let [x, y, z] = frame.z.array().map(f64::abs);
        let up = if z > x.max(y) - 1e-9 {
            -V3::Y
        } else if y > x - 1e-9 {
            -V3::X
        } else {
            -V3::Z
        };
        let mut tools = Vec::new();
        for id in &h.points {
            let sketch =
                self.model.doc.sketch(&h.sketch).ok_or_else(|| ModelError::model("The hole's sketch is gone."))?;
            if sketch.point(id).is_none() {
                return Err(ModelError::new("LOST_REFERENCE", format!("The point '{id}' is not in its sketch.")));
            }
            sure(sketch, id)?;
            let axis = Frame::new(frame.at(sketch.at(id)), -frame.z, frame.x);
            let n = outline.len();
            let curves: Loop<Curve> = (0..n)
                .map(|i| {
                    let line = Curve::Line { a: outline[i].0, b: outline[(i + 1) % n].0 };
                    (line, self.label(&format!("{}:{id}", outline[i].1)))
                })
                .collect();
            tools.push(Tool {
                shape: Recipe::Turned {
                    axis,
                    profile: Profile::new(vec![curves]),
                    start: 0.0,
                    sweep: std::f64::consts::TAU,
                    ends: self.ends([1, 1], Ways::RANKS, V3::ZERO),
                    up,
                    order: 0,
                },
                operation: Operation::Cut,
                bodies: h.bodies.clone(),
                first: false,
                own: Vec::new(),
                copy: None,
            });
        }
        self.apply(tools)?;
        let Some(thread) = &h.thread else { return Ok(()) };
        for id in &h.points {
            let Some(sketch) = self.model.doc.sketch(&h.sketch) else { continue };
            let (top, wall) = (frame.at(sketch.at(id)), self.label(&format!("wall:{id}")));
            let walls = Faces::called(&wall, self.own()).0;
            let deep = walls.iter().map(|(b, f)| along(b.brep(), *f, top, -frame.z).1).fold(0.0, f64::max);
            let (from, to) = match &thread.reach {
                Some(reach) => {
                    self.reaches(reach, deep)?;
                    let from = self.value(&reach.offset);
                    (from, from + self.value(&reach.length))
                }
                None => (0.0, deep),
            };
            let (component, thread) = (self.component.clone(), self.feature.clone());
            let (at, way, faces) = (top, -frame.z, vec![wall.to_string()]);
            let threads = &mut self.step.output.threads;
            threads.push(ThreadPlace { component, thread, faces, inside: true, radius, at, way, from, to });
        }
        Ok(())
    }

    /// Adds the threads of this feature, and takes off what it cut from the others.
    fn keep_threads(&mut self, before: &[Arc<Body>]) {
        let Step { bodies, threads, output, .. } = &mut self.step;
        let same = bodies.len() == before.len() && bodies.iter().zip(before).all(|(a, b)| Arc::ptr_eq(a, b));
        if threads.is_empty() && output.threads.is_empty() || same {
            return;
        }
        threads.extend(output.threads.iter().cloned());
        let all = std::mem::take(threads);
        *threads = all.iter().flat_map(|w| w.clone().left(&all, bodies)).collect();
    }

    /// Whether a thread is within the cylinder it is on.
    fn reaches(&self, reach: &Reach, long: f64) -> Result<()> {
        let (offset, length) = (self.value(&reach.offset), self.value(&reach.length));
        if length <= 0.0 || offset < 0.0 {
            return Err(ModelError::model("A thread needs a length above zero, and an offset that is not below it."));
        }
        if offset + length > long + 1e-6 {
            let mm = |cm: f64| (cm * 1e4).round() / 1e3;
            return Err(ModelError::model(format!(
                "The thread ends at {} mm, and what it is on at {} mm. Make it shorter, or as long as the cylinder: \
                 `isFullLength = true`.",
                mm(offset + length),
                mm(long)
            )));
        }
        Ok(())
    }

    fn thread(&mut self, t: &mut Threaded) -> Result<()> {
        let radius = thread_radius(&t.thread, t.inside)?;
        let mut jobs: Vec<(Arc<Body>, Vec<usize>)> = Vec::new();
        for (body, f) in self.faces(&mut t.faces)? {
            let brep = body.brep();
            let Surface::Cylinder { o, axis, .. } = *brep.surface(f) else {
                return Err(ModelError::model("A thread goes on a cylinder, and that face is none."));
            };
            if brep.solid.faces[brep.faces[f].source as usize].flip != t.inside {
                let (is, wants) = if t.inside { ("a shaft", "a hole") } else { ("a hole", "a shaft") };
                return Err(ModelError::model(format!("That face is {is}, and the thread is one for {wants}.")));
            }
            let (mut from, mut to) = along(brep, f, o, axis);
            if let Some(reach) = &t.thread.reach {
                self.reaches(reach, to - from)?;
                let (offset, length) = (self.value(&reach.offset), self.value(&reach.length));
                match t.end {
                    End::High => (from, to) = (to - offset - length, to - offset),
                    End::Low => (from, to) = (from + offset, from + offset + length),
                }
            }
            let (component, thread) = (self.component.clone(), self.feature.clone());
            let (at, way, faces) = (o, axis, vec![brep.label(f).to_string()]);
            let threads = &mut self.step.output.threads;
            threads.push(ThreadPlace { component, thread, faces, inside: t.inside, radius, at, way, from, to });
            match jobs.iter_mut().find(|(b, _)| b.id == body.id) {
                Some((_, list)) => list.push(f),
                None => jobs.push((body, vec![f])),
            }
        }
        if jobs.is_empty() {
            return Err(ModelError::model("The thread has no faces."));
        }
        for (body, faces) in jobs {
            let left = self.made(Job::Resized(body.solid.clone(), faces, radius))?;
            self.replace(&body.id, left.lumps().to_vec());
        }
        Ok(())
    }

    /// Puts the tools to work on the component's bodies.
    fn apply(&mut self, mut tools: Vec<Tool>) -> Result<()> {
        self.unsure = tools.iter().any(Tool::may_run_otherwise);
        if self.asleep {
            return Ok(());
        }
        if !self.model.doc.touching.is_empty() {
            let mut listed = tools.iter().filter_map(|tool| tool.bodies.as_ref()).flatten();
            listed.try_for_each(|id| self.parted(id).map_or(Ok(()), Err))?;
        }
        let mut at = 0;
        let mut hit = false;
        let mut copies: Vec<Arc<Solid>> = Vec::new();
        while at < tools.len() {
            self.spare_ids(at);
            if tools[at].is_again() {
                at += self.again(&mut tools[at..])?;
                continue;
            }
            let (operation, only) = (tools[at].operation, self.keeps_to(&tools[at]));
            // Tools with the same job go together: one boolean instead of one each. But what is a body of its
            // own in the original is one in every copy, and of a body that is copied along, the pieces that the
            // next one keeps to are only known after this one.
            let joins = |tool: &Tool| {
                let listed = only.is_some() && !(tool.own.is_empty() && self.images.is_empty());
                let alone = tool.first && (operation == Operation::New || listed);
                let same = tool.copy == tools[at].copy && tool.bodies == tools[at].bodies;
                tool.operation == operation && !tool.is_again() && !alone && (same || self.keeps_to(tool) == only)
            };
            let end = (at + 1..tools.len()).find(|&i| !joins(&tools[i])).unwrap_or(tools.len());
            let solid = self.united(&tools[at..end])?;
            if operation == Operation::New && tools[at].copy.is_some() {
                copies.push(solid.clone());
            }
            let (bodies, splits) = (self.step.output.bodies.len(), self.splits.len());
            let there: BTreeSet<&String> = self.step.bodies.iter().map(|b| &b.id).collect();
            let present: Option<Vec<String>> =
                only.as_ref().map(|only| only.iter().filter(|id| there.contains(id)).cloned().collect());
            let met = self.operate(&solid, operation, present.as_ref().map(|list| list.iter().collect()))?;
            let own = if met { Vec::new() } else { self.own_since(bodies) };
            if let Some((of, nth)) = tools[at].copy.clone() {
                self.pair(nth, &of, &tools[at].own, &own);
                self.pair_pieces(&of, nth, splits);
            }
            for tool in &mut tools[at..end] {
                (tool.bodies, tool.first, tool.own) = (present.clone(), false, Vec::new());
            }
            (tools[at].first, tools[at].own) = (true, own);
            // Some copies may miss, but not all.
            hit |= met;
            if tools.get(end).is_none_or(|next| next.operation != operation || next.is_again()) {
                if !hit && matches!(operation, Operation::Cut | Operation::Intersect) {
                    return Err(ModelError::model(if only.is_none() {
                        "There is no body there to cut or intersect."
                    } else {
                        "None of the bodies it keeps to is there to cut or intersect: those given as \
                         `participantBodies` or changed when it was made. Copies in patterns and mirrors keep \
                         to them too, and take none that was added later."
                    }));
                }
                hit = false;
                if !self.model.doc.touching.contains(&self.feature) && self.touch(&copies) {
                    self.model.doc.touching.insert(self.feature.clone());
                }
                copies.clear();
            }
            at = end;
        }
        self.step.output.tools.extend(tools);
        Ok(())
    }

    fn united(&mut self, tools: &[Tool]) -> Result<Arc<Solid>> {
        let before = self.model.registry.clone();
        let registry = &mut self.model.registry;
        let parts: Result<Vec<_>> = tools.iter().map(|tool| Ok(Arc::new(tool.shape.build(registry)?))).collect();
        if let Ok([one]) = parts.as_deref() {
            return Ok(one.clone());
        }
        if let Ok(made) = parts.and_then(|parts| self.made(Job::United(parts))) {
            return Ok(made.solid.clone());
        }
        // The registry is not to learn of what comes after the one that fails.
        self.model.registry = before;
        let mut all = United::default();
        for tool in tools {
            all.add(&tool.shape.build(&mut self.model.registry)?)?;
        }
        Ok(Arc::new(all.finish()))
    }

    /// The bodies that a tool keeps to now, if it has a list: those, and the pieces cut off them since. In a
    /// copy, a body that is copied along has its copy in its place.
    fn keeps_to(&self, tool: &Tool) -> Option<Vec<String>> {
        let list = tool.bodies.as_ref()?;
        let doc = &self.model.doc;
        let (of, none) = (tool.copy.as_ref(), BTreeMap::new());
        let since = doc.position(of.map_or(&self.feature, |(of, _)| of));
        let images = of.and_then(|(_, nth)| self.images.get(nth)).unwrap_or(&none);
        let copied: Vec<String> = list.iter().map(|id| images.get(id).unwrap_or(id).clone()).collect();
        // A piece that the original left out is left out in the copy.
        let left_out = images.iter().filter(|(was, _)| !list.contains(was)).map(|(_, now)| now.as_str());
        let left_out: BTreeSet<&str> = left_out.collect();
        let takes = |by: &str, piece: &str| doc.position(by) >= since && !left_out.contains(piece);
        Some(standing(doc, &self.step, &with_pieces(doc, &copied, takes)))
    }

    /// The bodies it has made since there were so many, as they are now.
    fn own_since(&self, count: usize) -> Vec<Own> {
        let made = self.step.output.bodies[count..].iter();
        let made = made.filter_map(|id| self.step.bodies.iter().find(|b| b.id == *id));
        made.map(|b| Own { body: b.id.clone(), faces: names_in(&b.solid) }).collect()
    }

    /// Notes which bodies of a copy stand for which of the original's: those whose faces came from the same.
    /// `of` is what they all come from.
    fn pair(&mut self, nth: usize, of: &str, originals: &[Own], copies: &[Own]) {
        let suffix = format!("#{}.{}", self.feature, nth + 1);
        let mut fits: Vec<(usize, usize, usize)> = Vec::new();
        for (j, copy) in copies.iter().enumerate() {
            let faces: Vec<String> =
                copy.faces.iter().map(|l| l.strip_suffix(&*suffix).unwrap_or(l).to_owned()).collect();
            fits.extend(originals.iter().enumerate().map(|(i, was)| (unlike(&was.faces, &faces), i, j)));
        }
        fits.sort_unstable();
        let images = self.images.entry(nth).or_default();
        let mut taken: BTreeSet<&String> = BTreeSet::new();
        let mut found: BTreeSet<&String> = BTreeSet::new();
        for (_, i, j) in fits {
            let (was, now) = (&originals[i].body, &copies[j].body);
            if !found.contains(was) && !taken.contains(now) {
                found.insert(was);
                taken.insert(now);
                images.insert(was.clone(), now.clone());
                self.copied.insert(now.clone(), (was.clone(), nth));
            }
        }
        for (k, more) in copies.iter().filter(|copy| !taken.contains(&copy.body)).enumerate() {
            self.copied.insert(more.body.clone(), (format!("{of}/{k}"), nth));
        }
    }

    /// Makes every copy of the material it had, however many there are now. One that was not there gets that of
    /// what it is a copy of, and what came to a body of its own only in the copy that of the component.
    fn make_copies(&mut self) {
        let doc = &mut self.model.doc;
        let mine: Vec<(String, String)> = doc
            .copies
            .iter()
            .filter(|(id, _)| made_by(&self.feature, id))
            .map(|(a, b)| (a.clone(), b.clone()))
            .collect();
        let had: BTreeMap<&str, String> =
            mine.iter().map(|(id, copy)| (copy.as_str(), doc.material_of(id).to_owned())).collect();
        let mut made = Vec::new();
        for (id, (source, nth)) in std::mem::take(&mut self.copied) {
            let body = source.split('/').next().unwrap_or_default();
            // What it is a copy of can be one itself.
            let known = doc.copies.get(body).filter(|copy| !copy.is_empty()).map_or(body, |copy| copy);
            let [i, j] = self.places[nth];
            let copy = format!("{known}{} {}@{i},{j}", &source[body.len()..], self.feature);
            let material = match had.get(copy.as_str()) {
                Some(material) => material,
                None if !self.fresh.contains(&id) && !doc.copies.contains_key(&id) => doc.material_of(&id),
                None if body.contains(':') => doc.material_of(body),
                None => doc.material_in(&self.component),
            };
            made.push((id, copy, material.to_owned()));
        }
        for (id, _) in &mine {
            doc.made_of.remove(id);
            doc.copies.insert(id.clone(), String::new());
        }
        for (id, copy, material) in made {
            doc.make_of(&id, &material);
            doc.copies.insert(id, copy);
        }
        // A text in which all is of steel does not say which were there once.
        let pieces: BTreeSet<&str> = doc.apart().flat_map(|split| split.off().map(|(piece, _)| piece)).collect();
        let there = |id: &str| pieces.contains(id) || self.step.bodies.iter().any(|b| b.id == id);
        let once = doc.bodies.keys().filter(|id| made_by(&self.feature, id) && !doc.copies.contains_key(*id));
        let once: Vec<String> = once.filter(|id| !there(id)).cloned().collect();
        doc.copies.extend(once.into_iter().map(|id| (id, String::new())));
    }

    /// The same for the pieces of a body that was copied along, which the copy has just cut apart.
    fn pair_pieces(&mut self, of: &str, nth: usize, since: usize) {
        for i in since..self.splits.len() {
            let doc = &self.model.doc;
            let made = |s: &Split| -> Vec<Own> {
                s.pieces.iter().map(|p| Own { body: p.body.clone(), faces: p.faces.clone() }).collect()
            };
            let Some(split) = doc.apart().find(|s| s.key == self.splits[i]) else { continue };
            let Some((was, _)) = self.images.get(&nth).and_then(|all| all.iter().find(|(_, now)| *now == split.body))
            else {
                continue;
            };
            let originals: Vec<Own> =
                doc.apart().filter(|s| s.by == of && s.body == was).flat_map(|s| made(&s)).collect();
            let there = |m: &Own| self.step.bodies.iter().any(|b| b.id == m.body);
            let copies: Vec<Own> = made(&split).into_iter().filter(there).collect();
            let was = was.clone();
            self.pair(nth, &was, &originals, &copies);
        }
    }

    /// Does it with the bodies of the component, or only some. Returns whether it met one.
    fn operate(&mut self, tool: &Arc<Solid>, operation: Operation, only: Option<BTreeSet<&String>>) -> Result<bool> {
        let mine = |b: &Body, c: &str| b.component == c && only.as_ref().is_none_or(|only| only.contains(&b.id));
        let mut hit = false;
        match operation {
            Operation::New => {
                for lump in lumps(tool) {
                    self.new_body(lump, None);
                }
            }
            Operation::Join => {
                let mut rest = tool.clone();
                let mut pieces = OnceCell::new();
                let mut into: Option<usize> = None;
                let mut i = 0;
                while i < self.step.bodies.len() {
                    let body = self.step.bodies[i].clone();
                    if mine(&body, &self.component) && body.solid.bounds().touches(&rest.bounds(), 1e-6) {
                        let whole = self.made(Job::Combined(body.solid.clone(), rest.clone(), Op::Union))?;
                        let before = 1 + pieces.get_or_init(|| lumps(&rest)).len();
                        if whole.lumps().len() < before {
                            (rest, pieces) = (whole.solid.clone(), whole.lumps().to_vec().into());
                            // The first body it met takes in the others.
                            if into.is_some() {
                                self.step.bodies.remove(i);
                                continue;
                            }
                            into = Some(i);
                        }
                    }
                    i += 1;
                }
                match into {
                    None => return self.operate(&rest, Operation::New, None),
                    Some(i) => {
                        hit = true;
                        let id = self.step.bodies[i].id.clone();
                        self.replace(&id, pieces.into_inner().unwrap_or_default());
                    }
                }
            }
            Operation::Cut | Operation::Intersect => {
                let op = if operation == Operation::Cut { Op::Difference } else { Op::Intersection };
                for body in self.step.bodies.clone() {
                    if !mine(&body, &self.component) {
                        continue;
                    }
                    let left = self.made(Job::Combined(body.solid.clone(), tool.clone(), op))?;
                    // Only a body that the tool meets takes part.
                    let (before, after) = (body.solid.facet_volume(), left.solid.facet_volume());
                    let met = match operation {
                        Operation::Intersect => after > 1e-12 * before,
                        _ => before - after > 1e-12 * before,
                    };
                    if met {
                        hit = true;
                        self.replace(&body.id, left.lumps().to_vec());
                    }
                }
            }
        }
        Ok(hit)
    }

    /// `like` is the body it is a piece or a copy of, of whose material it is.
    fn new_body(&mut self, solid: Lump, like: Option<&str>) -> String {
        let id = self.free_id();
        self.add_body(id.clone(), solid, like);
        id
    }

    fn free_id(&self) -> String {
        // The pieces this feature cut off before are bodies too, also while they are gone. What it cut them off
        // can be one it makes itself, and gets the same id again.
        let splits = || self.model.doc.apart().filter(|split| split.by == self.feature);
        let kept = |id: &str| splits().any(|split| split.off().any(|(piece, _)| piece == id));
        let taken = |id: &str| self.step.bodies.iter().any(|b| b.id == id) || kept(id) || self.spare.contains(id);
        (0..).map(|k| format!("{}:{k}", self.feature)).find(|id| !taken(id)).unwrap_or_default()
    }

    fn add_body(&mut self, id: String, solid: Lump, like: Option<&str>) {
        // The id of a copy that is gone is free for another body.
        let gone = self.model.doc.copies.get(&id).is_some_and(String::is_empty);
        if gone || !self.model.doc.bodies.contains_key(&id) {
            // From here on it is its own: what its source or its component is made of later is not asked.
            let doc = &mut self.model.doc;
            let material = like.map_or_else(|| doc.material_in(&self.component), |like| doc.material_of(like));
            let material = material.to_owned();
            doc.make_of(&id, &material);
            doc.copies.remove(&id);
            self.fresh.insert(id.clone());
        }
        if !self.model.doc.bodies.contains_key(&id) {
            let n = self.model.doc.count(&format!("body:{}", self.component));
            let own = self.step.bodies.iter().filter(|b| b.component == self.component).map(|b| &b.id);
            let name = self.model.doc.free_body_name(&format!("Body{n}"), &id, own);
            self.model.doc.bodies.insert(id.clone(), name);
        }
        self.step.output.bodies.push(id.clone());
        self.step.bodies.push(Arc::new(Body::new(id, &self.component, solid)));
    }

    /// Gives a body its new shape. In several lumps, the largest stays that body, and from then on
    /// every piece stays the body it was, however large it becomes.
    fn replace(&mut self, id: &str, mut lumps: Vec<Lump>) {
        let Some(i) = self.step.bodies.iter().position(|b| b.id == id) else { return };
        if lumps.is_empty() {
            self.step.bodies.remove(i);
            return;
        }
        if lumps.len() > 1 {
            lumps.sort_by(|a, b| b.solid.facet_volume().total_cmp(&a.solid.facet_volume()));
        }
        // A feature can cut the same body more than once: a pattern does it for every copy.
        let key = (0..).map(|n| Document::split_key(&self.feature, id, n)).find(|key| !self.splits.contains(key));
        let key = key.unwrap_or_default();
        self.splits.push(key.clone());
        let mut pieces = self.model.doc.splits.get(&key).cloned().unwrap_or_default();
        let bodies = if lumps.len() > 1 || !pieces.is_empty() {
            self.settle(id, &lumps, &mut pieces)
        } else {
            vec![Some(id.to_owned())]
        };
        let places: Vec<V3> = lumps.iter().map(|l| place_of(&l.solid)).collect();
        let faces: Vec<Vec<String>> = lumps.iter().map(|l| names_in(&l.solid)).collect();
        let known = pieces.len();
        for (k, (lump, body)) in lumps.into_iter().zip(bodies).enumerate() {
            let body = match body {
                Some(body) if body == id => {
                    self.step.bodies[i] = Arc::new(Body::new(body.clone(), &self.step.bodies[i].component, lump));
                    if !self.step.output.bodies.iter().any(|b| b == id) {
                        self.step.output.bodies.push(id.to_owned());
                    }
                    body
                }
                Some(body) => {
                    self.add_body(body.clone(), lump, Some(id));
                    body
                }
                None => self.new_body(lump, Some(id)),
            };
            if body != id {
                self.step.split_off.insert(body.clone());
            }
            if places.len() > 1 && !pieces.iter().any(|p| p.body == body) {
                // What it was part of until now is the piece that is most like it.
                let from = pieces[..known].iter().min_by_key(|p| unlike(&faces[k], &p.faces)).map(|p| p.body.clone());
                let from = from.filter(|from| from != id);
                if body != id {
                    self.list_too(from.as_deref().unwrap_or(id), &body);
                }
                pieces.push(Piece { body, faces: faces[k].clone(), among: among(&places, places[k]), from });
                self.model.doc.splits.insert(key.clone(), pieces.clone());
            }
        }
    }

    /// A piece cut off a body is still that body, so the lists of the features after this one that name it get
    /// the piece too, as in Fusion. It happens when the piece first appears: one that was there when a list
    /// was made is not new then, and stays left out.
    fn list_too(&mut self, from: &str, piece: &str) {
        let Some(at) = self.model.doc.position(&self.feature) else { return };
        for feature in &mut self.model.doc.timeline[at + 1..] {
            if let Some(Some(bodies)) = feature.what.participants_mut()
                && bodies.iter().any(|id| id == from)
                && !bodies.iter().any(|id| id == piece)
            {
                bodies.push(piece.to_owned());
            }
        }
    }

    /// Which body each lump is, by what the pieces were like when they were first made. The body that
    /// was cut is always one of them.
    fn settle(&self, id: &str, lumps: &[Lump], pieces: &mut [Piece]) -> Vec<Option<String>> {
        let places: Vec<V3> = lumps.iter().map(|l| place_of(&l.solid)).collect();
        let taken = |id: &str| self.step.bodies.iter().any(|b| b.id == id);
        let mut fits: Vec<(Miss, usize, usize)> = Vec::new();
        for (k, lump) in lumps.iter().enumerate() {
            let faces = names_in(&lump.solid);
            for (p, piece) in pieces.iter().enumerate().filter(|(_, piece)| piece.body == id || !taken(&piece.body)) {
                let far = astray(&places, places[k], Some(piece.among)).unwrap_or(0.0);
                fits.push(((unlike(&faces, &piece.faces), far), k, p));
            }
        }
        fits.sort_by(|a, b| by_miss(&a.0, &b.0));
        let mut out: Vec<Option<String>> = vec![None; lumps.len()];
        for (_, k, p) in fits {
            let body = &pieces[p].body;
            if out[k].is_none() && !out.iter().flatten().any(|b| b == body) {
                out[k] = Some(body.clone());
            }
        }
        if !out.iter().flatten().any(|b| b == id) {
            out[0] = Some(id.to_owned());
        }
        out
    }

    fn blends(&mut self, sets: &mut [EdgeSet], round: bool) -> Result<()> {
        // Edges on one body are blended together, so that corners come out right.
        let mut jobs: Vec<(Arc<Body>, Vec<Pick>)> = Vec::new();
        let word = if round { "fillet" } else { "chamfer" };
        let mut n = 0;
        for set in sets {
            let size = self.value(&set.size);
            if size <= 0.0 {
                return Err(ModelError::model(format!("A {word} needs a size above zero.")));
            }
            let how = match (&set.second, round) {
                (_, true) => Blend::Fillet(size),
                (Some(second), false) => Blend::ChamferTwo(size, self.value(second)),
                (None, false) => Blend::Chamfer(size),
            };
            let mut found: Vec<(Arc<Body>, Vec<u32>)> = Vec::new();
            for (body, e) in self.edges(&mut set.edges)? {
                match found.iter_mut().find(|(b, _)| b.id == body.id) {
                    Some((_, list)) => list.push(e as u32),
                    None => found.push((body, vec![e as u32])),
                }
            }
            if found.is_empty() {
                return Err(ModelError::model(format!("The {word} has no edges.")));
            }
            for (body, edges) in found {
                let edges = if set.chain { tangent_chain(body.brep(), &edges) } else { edges };
                let picks = edges.into_iter().map(|e| {
                    n += 1;
                    (e, how, self.label(&format!("{word}:{}", n - 1)))
                });
                match jobs.iter_mut().find(|(b, _)| b.id == body.id) {
                    Some((_, list)) => list.extend(picks),
                    None => jobs.push((body.clone(), picks.collect())),
                }
            }
        }
        for (body, picks) in jobs {
            let how = Blending::plan(&mut self.model.registry, body.brep(), &picks)?;
            let left = self.made(Job::Blended(body.solid.clone(), how))?;
            self.step.output.tools.push(Tool::again(Again::blended(body.brep(), &picks)));
            self.replace(&body.id, left.lumps().to_vec());
        }
        Ok(())
    }

    fn shell(&mut self, s: &mut Shell) -> Result<()> {
        let thickness = self.value(&s.thickness);
        let mut jobs: Vec<(Arc<Body>, Vec<usize>)> = Vec::new();
        for (body, f) in self.faces(&mut s.faces)? {
            match jobs.iter_mut().find(|(b, _)| b.id == body.id) {
                Some((_, list)) => list.push(f),
                None => jobs.push((body, vec![f])),
            }
        }
        for id in &s.bodies {
            if !jobs.iter().any(|(b, _)| b.id == *id) {
                jobs.push((self.body(id)?, Vec::new()));
            }
        }
        if jobs.is_empty() {
            return Err(ModelError::model("There is nothing to hollow out."));
        }
        for (body, open) in jobs {
            self.step.output.tools.push(Tool::again(Again::hollowed(&body, &open, thickness)));
            let left = self.made(Job::Hollowed(body.solid.clone(), open, thickness))?;
            self.replace(&body.id, left.lumps().to_vec());
        }
        Ok(())
    }

    fn body(&self, id: &str) -> Result<Arc<Body>> {
        self.step.bodies.iter().find(|b| b.id == id).cloned().ok_or_else(|| {
            let gone = || ModelError::new("LOST_REFERENCE", format!("The body '{id}' is not there."));
            self.parted(id).unwrap_or_else(gone)
        })
    }

    /// What is wrong with naming a body that was several copies in an older document.
    fn parted(&self, id: &str) -> Option<ModelError> {
        let name = self.model.doc.parted(id)?;
        let why = format!(
            "'{name}' was several copies that touch each other, or a piece of them. They are bodies of their own \
             now, as in Fusion. Make the feature again with those it is for."
        );
        Some(ModelError::new("LOST_REFERENCE", why))
    }

    fn combine(&mut self, c: &Combine) -> Result<()> {
        self.combined(&c.target, &c.tools, c.operation, c.keep)?;
        let Combine { target, tools, operation, keep } = c.clone();
        self.step.output.tools.push(Tool::again(Again::Combined { target, tools, operation, keep }));
        Ok(())
    }

    fn combined(&mut self, target: &str, tools: &[String], operation: Operation, keep: bool) -> Result<()> {
        let mut solid = self.body(target)?.solid.clone();
        let op = match operation {
            Operation::Join => Op::Union,
            Operation::Cut => Op::Difference,
            Operation::Intersect => Op::Intersection,
            Operation::New => return Err(ModelError::model("Combining needs join, cut or intersect.")),
        };
        for id in tools {
            solid = self.made(Job::Combined(solid, self.body(id)?.solid.clone(), op))?.solid.clone();
        }
        if solid.is_empty() {
            return Err(ModelError::model("Combining those bodies leaves nothing."));
        }
        if !keep {
            self.step.bodies.retain(|b| !tools.contains(&b.id));
        }
        self.replace(target, lumps(&solid));
        Ok(())
    }

    /// Each of the moves is told with its place in the pattern.
    fn repeat(&mut self, what: &Repeated, moves: Vec<([i64; 2], Frame)>) -> Result<()> {
        let (places, moves): (_, Vec<Frame>) = moves.into_iter().unzip();
        self.places = places;
        self.copy(what, &moves)?;
        self.make_copies();
        Ok(())
    }

    fn copy(&mut self, what: &Repeated, moves: &[Frame]) -> Result<()> {
        match what {
            Repeated::Bodies(ids) => {
                for (nth, by) in moves.iter().enumerate() {
                    for id in ids {
                        let mut copy = self.body(id)?.solid.moved(by);
                        if self.left_out.contains(&nth) {
                            self.spare_id(nth);
                            continue;
                        }
                        let k = self.step.bodies.len() + self.spare.len();
                        for face in &mut copy.faces {
                            face.label = format!("{}#{}.{k}", face.label, self.feature).into();
                        }
                        self.copy_threads(id, by, &format!("#{}.{k}", self.feature))?;
                        let copy = self.new_body(Lump::new(Arc::new(copy)), Some(id));
                        self.copied.insert(copy, (id.clone(), nth));
                    }
                }
                Ok(())
            }
            Repeated::Occurrences(ids) => self.copy_parts(ids, moves),
            Repeated::Features(ids) => {
                let mut ids: Vec<&String> = ids.iter().collect();
                // In the order they were made in, for a copy to find the copy of the body it keeps to, whatever
                // order they were picked in. That of an older document stays.
                let doc = &self.model.doc;
                let matters = |f: &Feature| f.what.participants().is_some() || f.what.is_done_again();
                if ids.iter().any(|id| doc.feature(id).is_some_and(matters)) {
                    ids.sort_by_key(|id| doc.position(id));
                }
                let mut tools = Vec::new();
                for id in ids {
                    match self.model.doc.feature(id).map(|f| &f.what) {
                        Some(What::Extrude(e)) if e.is_bound() => {
                            return Err(ModelError::needs_fusion("Repeating an extrusion that goes up to something"));
                        }
                        Some(What::Revolve(r)) if r.to.is_some() => {
                            return Err(ModelError::needs_fusion("Repeating a revolution that goes up to something"));
                        }
                        _ => {}
                    }
                    let output = self.model.output(id).filter(|o| !o.tools.is_empty());
                    let output = output.ok_or_else(|| self.nothing_to_repeat(id))?;
                    for (k, by) in moves.iter().enumerate() {
                        if self.left_out.contains(&k) {
                            self.spares.push((tools.len(), output.tools.iter().map(|tool| tool.own.len()).sum(), k));
                            continue;
                        }
                        let mark = format!("#{}.{}", self.feature, k + 1);
                        self.step.output.threads.extend(output.threads.iter().map(|w| w.copied(by, &mark)));
                        tools.extend(output.tools.iter().map(|t| Tool {
                            shape: t.shape.moved(by, &mark),
                            copy: Some((id.clone(), k)),
                            ..t.clone()
                        }));
                    }
                }
                self.apply(tools)
            }
        }
    }

    /// The threads on a body come along with a copy of it, whose faces have this after their names.
    fn copy_threads(&mut self, id: &str, by: &Frame, mark: &str) -> Result<()> {
        let on = self.body(id)?;
        let is_on =
            |w: &&ThreadPlace| w.component == self.component && w.round(&on).iter().any(|(name, ..)| w.has(name));
        let threads = self.step.threads.iter().filter(is_on).map(|w| w.copied(by, mark));
        self.step.output.threads.extend(threads);
        Ok(())
    }

    /// Why there is nothing of a feature to repeat.
    fn nothing_to_repeat(&self, id: &str) -> ModelError {
        let doc = &self.model.doc;
        let lost = |why: String| ModelError::new("LOST_REFERENCE", why);
        let Some(feature) = doc.feature(id) else {
            return lost("A feature it repeats is no longer there.".into());
        };
        let name = doc.feature_name(feature);
        if feature.suppressed {
            lost(format!("'{name}' is suppressed, so there is nothing of it to repeat."))
        } else if self.model.issue(id).is_some() {
            lost(format!("'{name}' could not be worked out itself, so there is nothing of it to repeat."))
        } else if self.model.output(id).is_none() {
            lost(format!("'{name}' comes later, so there is nothing of it to repeat yet."))
        } else if matches!(&feature.what, What::Mirror(_) | What::Rectangular(_) | What::Circular(_) | What::Along(_)) {
            let own = if feature.what.repeated_parts().is_empty() { "bodies" } else { "components" };
            ModelError::needs_fusion(&format!(
                "Repeating '{name}', which repeats {own} and no features, does not add to them: repeat its {own}. It"
            ))
        } else if let What::Sheet(_) = &feature.what {
            ModelError::needs_fusion(&format!("Repeating '{name}', a feature of sheet metal,"))
        } else {
            ModelError::needs_fusion(&format!("Repeating '{name}', which adds and takes nothing by itself,"))
        }
    }

    /// The joints before this feature: those that hold, and those that only warned. Any other that could not be
    /// worked out ties nothing.
    fn joints(&self) -> [Vec<Joint>; 2] {
        let end = self.model.doc.position(&self.feature).unwrap_or(0);
        let [mut hold, mut warned] = [Vec::new(), Vec::new()];
        for (f, step) in self.model.doc.timeline[..end].iter().zip(&self.model.steps) {
            match (&f.what, &step.issue) {
                (What::Joint(j), None) if !f.suppressed => hold.push(j.clone()),
                (What::Joint(j), Some(issue)) if !f.suppressed && issue.warning => warned.push(j.clone()),
                _ => {}
            }
        }
        [hold, warned]
    }

    fn pinned(&self, occurrence: &str) -> bool {
        self.model.doc.pinned(occurrence, self.model.doc.position(&self.feature).unwrap_or(0))
    }

    /// Whether any of these occurrences is held where it is. Grounded to its parent it is for every joint,
    /// and pinned only for those that come later.
    fn held(&self, group: &[String], links: &[Joint]) -> bool {
        let grounded = |id: &str| match self.model.doc.feature(id).map(|f| &f.what) {
            Some(What::Occurrence(o)) => o.grounded,
            _ => false,
        };
        group.iter().any(|id| grounded(id) || self.pinned(id))
            || links.iter().any(|j| {
                let ends = [&j.one.occurrence, &j.two.occurrence];
                ends.iter().any(|e| e.is_none()) && ends.iter().any(|e| e.as_ref().is_some_and(|id| group.contains(id)))
            })
    }

    /// A joint's frame on one side: in its component, and where that component is.
    fn joint_end(&mut self, end: &mut JointEnd) -> Result<(Frame, Frame)> {
        let (component, place) = match &end.occurrence {
            None => (self.component.clone(), Frame::WORLD),
            Some(id) => match self.model.doc.feature(id).map(|f| &f.what) {
                Some(What::Occurrence(o)) => {
                    (o.places.clone(), self.step.places.get(id).copied().unwrap_or(Frame::WORLD))
                }
                _ => return Err(ModelError::new("LOST_REFERENCE", format!("The occurrence '{id}' is not there."))),
            },
        };
        let bodies = self.step.bodies.iter().filter(|b| b.component == component);
        let lost =
            |what: &str| ModelError::new("LOST_REFERENCE", format!("The {what} a joint is on is no longer there."));
        let (o, n) = match &mut end.on {
            Spot::Face(r) => {
                let (body, f) = find_face(bodies.clone(), r).ok_or_else(|| lost("face"))?;
                renew_face(r, face_ref(bodies, body.brep(), f, &Frame::WORLD));
                let older = face_spot(body.brep(), f, false)?;
                if end.centred {
                    let spot = face_spot(body.brep(), f, true);
                    self.elsewhere |= !spot.as_ref().is_ok_and(|(o, _)| o.dist(older.0) < 1e-6);
                    spot?
                } else {
                    older
                }
            }
            Spot::Edge(r) => {
                let (body, e) = find_edge(bodies.clone(), r).ok_or_else(|| lost("edge"))?;
                whole_edge(body.brep(), e, &r.between)?;
                renew_edge(r, edge_ref(bodies, body.brep(), e, &Frame::WORLD));
                edge_spot(body.brep(), e)
                    .ok_or_else(|| ModelError::needs_fusion("A joint on an edge that is not round"))?
            }
            Spot::Point(r) => {
                let o = self.joint_point(&component, r)?;
                return Ok((Frame { o, ..Frame::WORLD }, place));
            }
        };
        Ok((joint_frame(o, n), place))
    }

    fn joint(&mut self, j: &mut Joint) -> Result<()> {
        let Some(first) = &j.one.occurrence else {
            return Err(ModelError::model(
                "The first part of a joint is the one that moves, and the root's own bodies cannot. Give the two sides \
                 the other way round.",
            ));
        };
        // One that warned ties its parts too, once they can move. The part that is to move goes there first.
        let [mut links, mut warned] = self.joints();
        let of = |group: &[String], j: &Joint| {
            [&j.one, &j.two].iter().any(|end| end.occurrence.as_ref().is_some_and(|id| group.contains(id)))
        };
        let first = first.clone();
        while let Some(i) = warned.iter().position(|w| of(&tied(&first, &links), w)) {
            let mut earlier = warned.remove(i);
            if self.bring(&mut earlier, &links)? {
                links.push(earlier);
            }
        }
        if let Some(second) = &j.two.occurrence
            && self.held(&tied(&first, &links), &links)
            && !self.held(&tied(second, &links), &links)
            && warned.iter().any(|w| of(&tied(second, &links), w))
        {
            return Err(ModelError::needs_fusion(
                "A joint that moves a part which an earlier one, with a warning, is on",
            ));
        }
        if !self.bring(j, &links)? {
            let message = "Both parts are held where they are, so the joint moves neither. Set `isGroundToParent` of \
                           one to false, or suppress the joint that holds it. If one is pinned, set its `isGrounded` \
                           to false and make this joint again.";
            self.step.issue = Some(ModelError { warning: true, ..ModelError::model(message) });
        } else if let (Some(count), Some(tie)) = (self.model.doc.position(&self.feature), self.step.output.tie)
            && let Some(places) = self.model.driven(&first, count + 1, tie)
            && places.iter().any(|(id, at)| self.step.places.get(id).is_none_or(|is| !is.near(at, 1e-9)))
        {
            self.step.places.extend(places);
            self.otherwise = true;
        }
        Ok(())
    }

    /// Brings the parts of a joint together, each with all that is tied to it. False if neither can move.
    fn bring(&mut self, j: &mut Joint, links: &[Joint]) -> Result<bool> {
        let (one, place_one) = self.joint_end(&mut j.one)?;
        let (two, place_two) = self.joint_end(&mut j.two)?;
        let steps = |motion| joint_steps(motion, V3::Z * self.value(&j.offset), self.value(&j.angle), j.flip);
        let [rest, driven] = [j.motion.at_rest(), j.motion].map(steps);
        let wanted = place_two.then(&two).then(&driven).then(&one.inverse());
        let [rest, driven] = [rest, driven].map(|steps| two.then(&steps).then(&one.inverse()));
        self.step.output.tie = Some([two, rest, driven]);
        self.step.output.frame = Some(place_two.then(&two));

        let group = |end: &JointEnd| end.occurrence.as_ref().map(|id| tied(id, links));
        let (mut moving, second) = (group(&j.one).unwrap_or_default(), group(&j.two));
        let mut moves = wanted.then(&place_one.inverse());
        let there = moves.near(&Frame::WORLD, 1e-6);
        if j.two.occurrence.as_ref().is_some_and(|second| moving.contains(second)) {
            return if there { Ok(true) } else { Err(ModelError::needs_fusion("A joint that closes a loop of parts")) };
        }
        if self.held(&moving, links) {
            match second.filter(|others| !self.held(others, links)) {
                Some(others) => (moves, moving) = (moves.inverse(), others),
                None => return Ok(there),
            }
        }
        // The copies that a pattern has made of them by now stay where they are.
        for id in moving {
            if let Some(place) = self.step.places.get_mut(&id) {
                *place = moves.then(place);
            }
        }
        Ok(true)
    }
}

/// The radius of the cylinder a thread is shown as.
fn thread_radius(thread: &Thread, inside: bool) -> Result<f64> {
    let is = measures(&thread.of, &thread.designation, &thread.class, inside)?;
    Ok(if inside { is.minor } else { is.major } * 0.5)
}

/// A chamfer or fillet that a feature made keeps its size when a cylinder beside it gets another, and so
/// does the tip of a hole.
fn is_blend_or_tip(label: &mahito_kernel::Label) -> bool {
    let end = |rest: &str| ["chamfer:", "fillet:", "tip:"].iter().any(|kind| rest.starts_with(kind));
    label.split_once(':').is_some_and(|(_, rest)| end(rest))
}

/// From where to where a face goes along a line.
fn along(brep: &Brep, f: usize, o: V3, way: V3) -> (f64, f64) {
    let points = brep.faces[f].facets.iter().flat_map(|i| brep.solid.facets[*i as usize].loops.iter().flatten());
    let heights = points.map(|p| (brep.solid.points[*p as usize] - o).dot(way));
    heights.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), h| (low.min(h), high.max(h)))
}

/// Where a joint on a flat face sits, and the way it points: see [`JointEnd::centred`].
pub fn face_spot(brep: &Brep, f: usize, centred: bool) -> Result<(V3, V3)> {
    if !brep.surface(f).is_plane() {
        return Err(ModelError::needs_fusion("A joint on a face that is not flat"));
    }
    let o = if centred { middle(brep, f)? } else { older_middle(brep, f) };
    Ok((o, brep.normal(f, brep.faces[f].inside)))
}

/// The same for a round edge: its centre, and the axis the edge turns about.
pub fn edge_spot(brep: &Brep, e: usize) -> Option<(V3, V3)> {
    let edge = &brep.edges[e];
    match &edge.curve {
        EdgeCurve::Circle { frame, .. } if !edge.inside => Some((frame.o, frame.z)),
        _ => None,
    }
}

/// Where Mahito had a joint on a flat face before the fifth format: in the middle of the points its outer
/// boundary is known at, along axes of its own.
fn older_middle(brep: &Brep, f: usize) -> V3 {
    let face = &brep.faces[f];
    if let Some(outer) = face.loops.first() {
        if let [(e, _)] = outer[..]
            && let EdgeCurve::Circle { frame, .. } = &brep.edges[e as usize].curve
        {
            return frame.o;
        }
        let n = brep.normal(f, face.inside);
        let axes = Frame::from_normal(face.inside, n);
        let spots = outer.iter().flat_map(|(e, _)| &brep.edges[*e as usize].points).map(|p| axes.local(*p));
        return axes.point(Bounds::of(spots).centre());
    }
    face.centroid
}

/// For an axis along the side of a loft that nobody has looked at.
fn sideways() -> ModelError {
    let message = "Which way an axis along the side of this loft points is only known in Fusion. A sketch line says it \
                   here too.";
    ModelError::new("NEEDS_FUSION", message)
}

/// How often a pattern has something: a number that is not whole is rounded, a half upwards.
fn whole(n: f64, least: u32) -> Result<u32> {
    let n = n.round();
    if (f64::from(least)..=10_000.0).contains(&n) {
        Ok(n as u32)
    } else {
        Err(ModelError::model(format!("A pattern of {n} is not possible.")))
    }
}

/// An edge's shadow on a sketch plane, if it is one a sketch can hold.
pub fn project(plane: &Frame, brep: &Brep, e: usize) -> Option<Drawn> {
    let edge = &brep.edges[e];
    let curve = match &edge.curve {
        EdgeCurve::Line => {
            let (a, b) = (plane.flat(edge.points[0]), plane.flat(edge.points[edge.points.len() - 1]));
            (a.dist(b) > 1e-6).then_some(Curve::Line { a, b })?
        }
        EdgeCurve::Circle { frame, r, start, sweep } if !edge.inside && frame.z.cross(plane.z).len() < 1e-7 => {
            let c = plane.flat(frame.o);
            if edge.closed() {
                return Some(Curve::circle(c, *r).into());
            }
            let point = |a: f64| plane.flat(frame.point(v3(r * a.cos(), r * a.sin(), 0.0)));
            // Sketch arcs always turn left.
            let from = if frame.z.dot(plane.z) > 0.0 { *start } else { start + sweep };
            Curve::Arc { c, r: *r, start: (point(from) - c).angle(), sweep: *sweep }
        }
        EdgeCurve::Ellipse { frame, major, minor, start, sweep }
            if !edge.inside && frame.z.cross(plane.z).len() < 1e-7 =>
        {
            let long = plane.local_dir(frame.x) * *major;
            // It goes round to the left as well: as an arc towards its second axis, and whole away from that.
            let minor = if edge.closed() { -minor } else { *minor };
            let start = if frame.z.dot(plane.z) > 0.0 { *start } else { -(start + sweep) };
            let (c, major) = (plane.flat(frame.o), v2(long.x, long.y));
            return Some(Drawn::Oval(Oval { c, major, minor, start, sweep: *sweep }));
        }
        // What Fusion makes of a cut inside a free-form face is its own.
        EdgeCurve::Free if !edge.inside => {
            let mut spline = brep.exact(e).filter(|s| !s.is_rational())?;
            let high = plane.local(spline.points[0]).z;
            if spline.points.iter().any(|p| (plane.local(*p).z - high).abs() > 1e-7) {
                return None;
            }
            for p in &mut spline.points {
                let at = plane.flat(*p);
                *p = v3(at.x, at.y, 0.0);
            }
            spline.weights.fill(1.0);
            let (from, to) = spline.range();
            spline.knots.iter_mut().for_each(|k| *k = (*k - from) / (to - from));
            return Some(Drawn::Spline(spline));
        }
        _ => return None,
    };
    Some(curve.into())
}

/// The same of an edge that comes with a face, which lies on its left if the way round that is `forward`.
pub fn project_round(plane: &Frame, brep: &Brep, e: usize, forward: bool) -> Option<Drawn> {
    Some(Rounding::new(project(plane, brep, e)?, plane, &brep.edges[e], forward, None).drawn)
}

/// The ends of the axes of an ellipse, in the order a sketch has them.
fn vertices(oval: &Oval) -> [V2; 4] {
    let across = oval.across();
    [-oval.major, oval.major, across, -across].map(|d| oval.c + d)
}

/// What a point is to a curve.
pub enum Role {
    Centre,
    End(usize),
    /// An end of an axis.
    Tip(usize),
    /// A control point of a spline between its ends.
    Control(usize),
}

/// What a sketch has for a curve, with the points it asks for.
pub fn shape_of(drawn: &Drawn, mut at: impl FnMut(Role, V2) -> String) -> Shape {
    let ends = |at: &mut dyn FnMut(Role, V2) -> String| [0, 1].map(|i| at(Role::End(i), drawn.at(i as f64)));
    match drawn {
        Drawn::Plain(Curve::Line { .. }) => {
            let [start, end] = ends(&mut at);
            Shape::Line { start, end }
        }
        Drawn::Plain(curve @ Curve::Arc { c, r, .. }) if curve.is_circle() => {
            Shape::Circle { centre: at(Role::Centre, *c), radius: *r }
        }
        Drawn::Plain(Curve::Arc { c, .. }) => {
            let [start, end] = ends(&mut at);
            Shape::Arc { centre: at(Role::Centre, *c), start, end }
        }
        Drawn::Oval(o) if o.sweep.abs() > std::f64::consts::TAU - 1e-9 => {
            let (centre, mut tip) = (at(Role::Centre, o.c), 0);
            let ends = vertices(o).map(|p| {
                tip += 1;
                at(Role::Tip(tip - 1), p)
            });
            Shape::Ellipse { centre, ends, major: [o.major.x, o.major.y], minor: o.minor }
        }
        Drawn::Oval(o) => {
            let [start, end] = ends(&mut at);
            let centre = at(Role::Centre, o.c);
            Shape::EllipseArc { centre, start, end, major: [o.major.x, o.major.y], minor: o.minor }
        }
        Drawn::Spline(s) => {
            let last = s.points.len() - 1;
            let flat = |p: &V3| v2(p.x, p.y);
            let start = at(Role::End(0), flat(&s.points[0]));
            let inner = (1..last).map(|i| at(Role::Control(i), flat(&s.points[i]))).collect::<Vec<_>>();
            let closed = s.points[0].dist(s.points[last]) < 1e-6;
            let end = if closed { start.clone() } else { at(Role::End(1), flat(&s.points[last])) };
            let points = [vec![start], inner, vec![end]].concat();
            Shape::ControlSpline { points, degree: s.degree, knots: s.knots.clone() }
        }
    }
}

/// Turns lines and splines round that are drawn along their edges, as an edge can come to run the other way than it
/// did: those with a point in common have to meet in it, and if they do both ways, each end goes to the place that is
/// nearer to where it was. Curves that are round go by those, in `follow`.
fn keep_ends(s: &Sketch, curves: &mut [(String, Drawn)], before: &Frame, now: &Frame) {
    let ends: Vec<Option<[&String; 2]>> = curves.iter().map(|(id, _)| s.curve(id)?.shape.ends()).collect();
    let mut at: BTreeMap<&String, Vec<usize>> = BTreeMap::new();
    for (i, ends) in ends.iter().enumerate() {
        ends.iter().flatten().for_each(|p| at.entry(p).or_default().push(i));
    }
    let mut seen = vec![false; curves.len()];
    for first in 0..curves.len() {
        if ends[first].is_none() || std::mem::replace(&mut seen[first], true) {
            continue;
        }
        let mut group = vec![first];
        let mut next = 0;
        while let Some(i) = group.get(next).copied() {
            for other in ends[i].iter().flatten().flat_map(|p| &at[p]) {
                if !std::mem::replace(&mut seen[*other], true) {
                    group.push(*other);
                }
            }
            next += 1;
        }
        // Which of them turn round if the first does or does not, if all then meet, and how far their ends go.
        let ways = |turn: bool| -> Option<(Vec<bool>, f64)> {
            let mut places: BTreeMap<&String, V2> = BTreeMap::new();
            let mut turned = Vec::new();
            for i in &group {
                let ([p, q], [a, b]) = (ends[*i]?, [0.0, 1.0].map(|t| curves[*i].1.at(t)));
                let fits = |id: &String, at: V2| places.get(id).is_none_or(|place| place.dist(at) < 1e-6);
                let turn = if turned.is_empty() { turn } else { !(fits(p, a) && fits(q, b)) };
                let (a, b) = if turn { (b, a) } else { (a, b) };
                if !fits(p, a) || !fits(q, b) {
                    return None;
                }
                places.extend([(p, a), (q, b)]);
                turned.push(turn);
            }
            let far = places.iter().map(|(id, place)| (before.at(s.at(id)) - now.at(*place)).len()).sum();
            Some((turned, far))
        };
        let turned = match (ways(false), ways(true)) {
            (Some((_, far)), Some((turned, near))) if near < far - 1e-6 => turned,
            (Some((turned, _)), _) | (None, Some((turned, _))) => turned,
            (None, None) => continue,
        };
        for (i, _) in group.iter().zip(turned).filter(|(_, turn)| *turn) {
            match &mut curves[*i].1 {
                Drawn::Plain(Curve::Line { a, b }) => std::mem::swap(a, b),
                Drawn::Spline(s) => *s = s.reversed(),
                _ => {}
            }
        }
    }
}

/// An error if a curve or point of a sketch can be somewhere else in Fusion.
fn sure(s: &Sketch, id: &str) -> Result<()> {
    if s.is_unsure(id) { Err(ModelError::needs_fusion(REGROUPED)) } else { Ok(()) }
}

const FELL_APART: &str = "What goes by the outline of a face that has come apart like this";

/// A curve that came with a face, as it is drawn now.
struct Rounding {
    /// A line begins where its way round the face does. What is round turns as it always does, and a spline runs as
    /// its edge does.
    drawn: Drawn,
    /// Which of its ends is where that way begins.
    first: usize,
    /// Whether it has the face on its left, seen from the front of the sketch.
    ahead: Option<bool>,
}

impl Rounding {
    /// `forward` is the way round the face along the edge.
    fn new(
        mut drawn: Drawn,
        plane: &Frame,
        edge: &mahito_kernel::Edge,
        forward: bool,
        ahead: Option<bool>,
    ) -> Rounding {
        if let (Drawn::Plain(Curve::Line { a, b }), false) = (&mut drawn, forward) {
            std::mem::swap(a, b);
        }
        let begins = plane.flat(if forward { edge.points[0] } else { edge.points[edge.points.len() - 1] });
        let first = usize::from(drawn.at(1.0).dist(begins) < drawn.at(0.0).dist(begins));
        Rounding { drawn, first, ahead }
    }

    /// Has it run against its way round the face.
    fn turn_back(&mut self) {
        self.ahead = self.ahead.map(|ahead| !ahead);
        if let Drawn::Plain(Curve::Line { a, b }) = &mut self.drawn {
            std::mem::swap(a, b);
        } else {
            self.first = 1 - self.first;
        }
    }
}

/// Whether a face looks the way of a plane, unless it is not flat or stands on that.
fn is_ahead(brep: &Brep, f: usize, plane: &Frame) -> Option<bool> {
    let ahead = brep.surface(f).is_plane().then(|| brep.normal(f, brep.faces[f].inside).dot(plane.z))?;
    (ahead.abs() > 1e-9).then_some(ahead > 0.0)
}

/// On which side of an edge a face is, or another piece of it.
fn side_of((body, f): &(Arc<Body>, usize), on: &Body, e: usize) -> Option<usize> {
    let sides = on.brep().edges[e].faces.map(|side| side as usize);
    let own = sides.iter().position(|side| on.id == body.id && side == f);
    own.or_else(|| sides.iter().position(|side| on.brep().label(*side) == body.brep().label(*f)))
}

/// A curve of an outline that does not close by itself, with the points it has where it begins and ends.
struct Lap {
    id: String,
    /// The face that it came with.
    of: String,
    start: String,
    stop: String,
    from: V2,
    to: V2,
}

fn meets(p: V2, q: V2) -> bool {
    p.dist(q) < 1e-6
}

fn ends_of(s: &Sketch, id: &str) -> Option<[String; 2]> {
    Some(s.curve(id)?.shape.ends()?.map(String::clone))
}

/// Finds out in which of its points each curve of an outline began. A line says so, and what is round goes by what it
/// meets.
fn laps(s: &Sketch, round: &[(String, Rounding)]) -> Vec<Lap> {
    let lap = |(id, now): &(String, Rounding)| {
        let (c, [start, stop]) = (s.curve(id)?, ends_of(s, id)?);
        let [from, to] = [now.first, 1 - now.first].map(|end| now.drawn.at(end as f64));
        (!meets(from, to)).then(|| {
            let of = c.face.as_ref().map(|face| face.face.clone()).unwrap_or_default();
            // Which of its ends came first when it was drawn.
            let turned = c.ahead.zip(now.ahead).is_some_and(|(was, is)| was != is);
            let back = !matches!(c.shape, Shape::Line { .. }) && (now.first == 1) != turned;
            (Lap { id: id.clone(), of, start, stop, from, to }, back)
        })
    };
    let is_line = |(lap, _): &(Lap, bool)| s.curve(&lap.id).is_some_and(|c| matches!(c.shape, Shape::Line { .. }));
    let (lines, mut rest): (Vec<_>, Vec<_>) = round.iter().filter_map(lap).partition(is_line);
    let mut told: Vec<Lap> = lines.into_iter().map(|(lap, _)| lap).collect();
    while !rest.is_empty() {
        let fits = |start: &String, stop: &String| told.iter().any(|lap| lap.stop == *start || lap.start == *stop);
        let known = |lap: &Lap| match (fits(&lap.start, &lap.stop), fits(&lap.stop, &lap.start)) {
            (true, _) => Some(false),
            (_, true) => Some(true),
            _ => None,
        };
        let next = rest.iter().enumerate().find_map(|(k, (lap, _))| Some((k, known(lap)?)));
        let (k, back) = next.unwrap_or((0, rest[0].1));
        let (mut lap, _) = rest.remove(k);
        if back {
            std::mem::swap(&mut lap.start, &mut lap.stop);
        }
        told.push(lap);
    }
    let order: BTreeMap<&String, usize> = round.iter().enumerate().map(|(i, (id, _))| (id, i)).collect();
    told.sort_by_key(|lap| order.get(&lap.id));
    told
}

/// The curves of which the next one of their outline is not there. They keep the point they have at that end.
fn last(laps: &[Lap]) -> BTreeSet<&String> {
    let begins: BTreeSet<_> = laps.iter().map(|lap| (&lap.of, Sketch::first_name(&lap.start))).collect();
    let ends = |lap: &&Lap| {
        let stop = Sketch::first_name(&lap.stop);
        stop.is_some() && !begins.contains(&(&lap.of, stop))
    };
    laps.iter().filter(ends).map(|lap| &lap.id).collect()
}

/// The curves that have to run against the way round their face, as they did when they came. They are those of an
/// outline that has turned round and would come apart if it ran round its face: one point would have to be in two
/// places, as when it shares a corner with another outline, or a line is missing.
fn torn(s: &Sketch, round: &[(String, Rounding)], alone: &[(String, Drawn)]) -> BTreeSet<String> {
    let laps = laps(s, round);
    let name = |id: &String| Sketch::first_name(id).unwrap_or(id).to_owned();
    let mut places: BTreeMap<String, Vec<V2>> = BTreeMap::new();
    laps.iter().for_each(|lap| places.entry(name(&lap.start)).or_default().push(lap.from));
    let alone: Vec<(&String, [String; 2], &Drawn)> =
        alone.iter().filter_map(|(id, drawn)| Some((id, ends_of(s, id)?.map(|p| name(&p)), drawn))).collect();
    let curves = laps.iter().map(|lap| (&lap.id, vec![lap.of.clone(), name(&lap.start), name(&lap.stop)]));
    let curves: Vec<_> = curves.chain(alone.iter().map(|(id, points, _)| (*id, points.to_vec()))).collect();
    // Those with a point or their face in common go as one. Each says which one before it that is with.
    let mut with: Vec<usize> = (0..curves.len()).collect();
    let first = |with: &[usize], mut i: usize| {
        while with[i] != i {
            i = with[i];
        }
        i
    };
    let mut seen: BTreeMap<&String, usize> = BTreeMap::new();
    for (i, (_, points)) in curves.iter().enumerate() {
        for point in points {
            let [a, b] = [*seen.entry(point).or_insert(i), i].map(|i| first(&with, i));
            with[a.max(b)] = a.min(b);
        }
    }
    // A line that is projected by itself runs either way.
    for (_, own, drawn) in &alone {
        let at = [drawn.at(0.0), drawn.at(1.0)];
        let fits = |[a, b]: [V2; 2]| {
            let is = |id: &String, at: V2| places.get(id).into_iter().flatten().all(|place| meets(*place, at));
            is(&own[0], a) && is(&own[1], b)
        };
        let ends = if fits(at) { at } else { [at[1], at[0]] };
        own.iter().zip(ends).for_each(|(id, at)| places.entry(id.clone()).or_default().push(at));
    }
    let apart = |id: &String| places.get(id).is_some_and(|own| own.iter().any(|other| !meets(own[0], *other)));
    let last = last(&laps);
    let open = |(i, (id, points)): (usize, &(&String, Vec<String>))| {
        (last.contains(id) || points.iter().any(apart)).then(|| first(&with, i))
    };
    let open: BTreeSet<usize> = curves.iter().enumerate().filter_map(open).collect();
    let torn = curves.iter().enumerate().filter(|(i, _)| open.contains(&first(&with, *i)));
    let torn: BTreeSet<&String> = torn.map(|(_, (id, _))| *id).collect();
    // They came in the order in which they were round their face then.
    let mut same: BTreeMap<&String, i32> = BTreeMap::new();
    for (i, lap) in laps.iter().enumerate() {
        if let Some(next) = laps[i + 1..].iter().find(|next| next.of == lap.of) {
            *same.entry(&lap.of).or_default() +=
                i32::from(meets(lap.to, next.from)) - i32::from(meets(lap.from, next.to));
        }
    }
    laps.iter()
        .filter(|lap| torn.contains(&lap.id) && same.get(&lap.of).is_some_and(|same| *same < 0))
        .map(|lap| lap.id.clone())
        .collect()
}

/// Gives the curves that came with a face the points at their ends, before `follow` draws them. A point goes with the
/// curve that begins in it. So when the face looks the other way and the way round it turns, the point goes to the
/// other end of that curve, with all that was drawn from it. `alone` are those projected from an edge, which go by
/// these. What had one point in common and is apart now has one each until it meets again, whose names say which it was.
fn go_round(s: &mut Sketch, laps: &[Lap], round: &[(String, Rounding)], alone: &mut [(String, Drawn)]) {
    let mut places: BTreeMap<String, Vec<(String, V2)>> = BTreeMap::new();
    let mut point = |s: &mut Sketch, had: &str, curve: &str, at: V2| {
        let first = Sketch::first_name(had).unwrap_or(had);
        let own = places.entry(first.to_owned()).or_default();
        if let Some((id, _)) = own.iter().find(|(_, place)| meets(*place, at)) {
            return id.clone();
        }
        let id = if own.is_empty() { first.to_owned() } else { s.own_point(&format!("{first}{curve}")) };
        own.push((id.clone(), at));
        id
    };
    let starts: Vec<String> = laps.iter().map(|lap| point(s, &lap.start, &lap.id, lap.from)).collect();
    let last = last(laps);
    let first: BTreeMap<&String, usize> = round.iter().map(|(id, now)| (id, now.first)).collect();
    for (lap, start) in laps.iter().zip(&starts) {
        let next = laps.iter().zip(&starts).find(|(next, _)| meets(next.from, lap.to) && next.of == lap.of);
        let stop = match next {
            _ if last.contains(&lap.id) => point(s, &lap.stop, &lap.id, lap.to),
            Some((_, id)) => id.clone(),
            None => s.own_point(&format!("{}e", lap.id)),
        };
        let first = first.get(&lap.id).copied().unwrap_or(0);
        s.set_ends(&lap.id, if first == 0 { [start.clone(), stop] } else { [stop, start.clone()] });
    }
    for (id, drawn) in alone {
        let Some(mut ends) = ends_of(s, id) else { continue };
        let at = [drawn.at(0.0), drawn.at(1.0)];
        let fits = |ends: [&String; 2]| {
            let known = |(had, at): &(&String, V2)| {
                laps.iter()
                    .zip(&starts)
                    .any(|(lap, start)| Sketch::first_name(start) == Sketch::first_name(had) && meets(lap.from, *at))
            };
            ends.into_iter().zip(at).filter(known).count()
        };
        if fits([&ends[1], &ends[0]]) > fits([&ends[0], &ends[1]]) {
            ends.reverse();
        }
        let ends = [0, 1].map(|end| point(s, &ends[end], id, at[end]));
        s.set_ends(id, ends);
    }
}

/// What is measured from a line of an outline stays where it is when the face turns over, and so is on the other side
/// of the line if that runs the other way then. When the face only turns in its plane, it goes along.
fn turn_measures(s: &mut Sketch, turned: &BTreeSet<String>, laps: &[Lap]) {
    let back = |lap: &&Lap| (s.at(&lap.stop) - s.at(&lap.start)).dot(lap.to - lap.from) < 0.0;
    let turned: BTreeSet<String> =
        laps.iter().filter(|lap| turned.contains(&lap.id)).filter(back).map(|l| l.id.clone()).collect();
    s.turn_measures(|id| turned.contains(id));
}

/// Draws curves of a sketch anew as their edges are now, which can be of another kind: a circle where the
/// cut at a slant that left an ellipse is level. They keep their names, and the points that both kinds have.
fn follow<'a>(s: &mut Sketch, curves: impl Iterator<Item = &'a (String, Drawn)>) {
    let curves: Vec<(&String, Shape, &Drawn)> =
        curves.filter_map(|(id, drawn)| Some((id, s.curve(id)?.shape.clone(), drawn))).collect();
    let is_kept = |shape: &Shape| matches!(shape, Shape::Line { .. } | Shape::ControlSpline { .. });
    let stays = |drawn: &Drawn| matches!(drawn, Drawn::Plain(Curve::Line { .. }) | Drawn::Spline(_));
    // Where those that stay what they are take their ends.
    let mut taken: Vec<(String, V2)> = Vec::new();
    for (_, was, drawn) in curves.iter().filter(|(_, was, drawn)| is_kept(was) == stays(drawn)) {
        let ends = was.ends().into_iter().flatten().zip([0.0, 1.0]);
        if is_kept(was) {
            taken.extend(ends.map(|(id, t)| (id.clone(), drawn.at(t))));
        }
    }
    let mut new = Vec::new();
    for (id, was, drawn) in &curves {
        let mut ends = was.ends().map(|ends| ends.map(String::as_str));
        if let Some([a, b]) = &mut ends {
            let miss = |id: &str, t: f64| taken.iter().find(|(p, _)| p == id).map_or(0.0, |(_, p)| p.dist(drawn.at(t)));
            let better = miss(a, 0.0) + miss(b, 1.0) - miss(a, 1.0) - miss(b, 0.0);
            // Some run to the left and some to the right, and an end stays the end it was.
            let left = match was {
                Shape::EllipseArc { minor, .. } => *minor > 0.0,
                _ => true,
            };
            let runs_left = !matches!(drawn, Drawn::Oval(o) if o.minor < 0.0);
            if better > JOIN || (better > -JOIN && left != runs_left) {
                std::mem::swap(a, b);
            }
        }
        let inner = match (was, drawn) {
            (Shape::ControlSpline { points, .. }, Drawn::Spline(s)) if points.len() == s.points.len() => &points[..],
            _ => &[],
        };
        let (centre, tips) = match was {
            Shape::Circle { centre, .. } | Shape::Arc { centre, .. } | Shape::EllipseArc { centre, .. } => {
                (Some(centre), None)
            }
            Shape::Ellipse { centre, ends, .. } => (Some(centre), Some(ends)),
            _ => (None, None),
        };
        let shape = shape_of(drawn, |role, at| {
            let known = match role {
                Role::Centre => centre.map(String::as_str),
                // One that was closed had one point for both.
                Role::End(i) => ends.filter(|ends| i == 0 || ends[0] != ends[1]).map(|ends| ends[i]),
                Role::Control(i) => inner.get(i).map(String::as_str),
                Role::Tip(i) => tips.map(|tips| tips[i].as_str()),
            };
            if let Some(p) = known.and_then(|id| s.points.iter_mut().find(|p| p.id == id)) {
                p.at = [at.x, at.y];
                return p.id.clone();
            }
            let id = s.add_point(at);
            if matches!(role, Role::End(_)) {
                new.push(id.clone());
            }
            id
        });
        if let Some(c) = s.curves.iter_mut().find(|c| c.id == **id) {
            c.shape = shape;
        }
    }
    // A new end is one with that of the curve it meets.
    for id in new {
        let at = s.at(&id);
        let others = s.curves.iter().filter(|c| c.projected.is_some()).filter_map(|c| c.shape.ends()).flatten();
        let met = others.filter(|p| **p != id).find(|p| s.at(p).dist(at) < 1e-6).cloned();
        if let Some(met) = met {
            s.merge(&met, &id);
        }
    }
    let was = curves.iter().flat_map(|(_, was, _)| was.points()).cloned().collect::<Vec<_>>();
    for id in was {
        let on = |on: &Vec<String>| on.contains(&id);
        let used = s.curves.iter().any(|c| c.shape.points().contains(&&id))
            || s.constraints.iter().any(|k| on(&k.on))
            || s.dimensions.iter().any(|d| on(&d.on));
        if !used {
            s.points.retain(|p| p.id != id || p.id == "p0");
        }
    }
}

/// Draws the edges of a flat face into a sketch on it, as Fusion does for a new sketch.
pub fn draw_face(sketch: &mut Sketch, plane: &Frame, bodies: &[Arc<Body>], brep: &Brep, f: usize) {
    let mut joints: Vec<(V2, String)> = Vec::new();
    let face = face_ref(bodies.iter(), brep, f, &Frame::WORLD);
    for (e, forward) in brep.faces[f].loops.iter().flatten() {
        let Some(drawn) = project_round(plane, brep, *e as usize, *forward) else { continue };
        let shape = shape_of(&drawn, |role, p| {
            let known = joints.iter().find(|(q, _)| matches!(role, Role::End(_)) && q.dist(p) < 1e-6);
            if let Some((_, id)) = known {
                return id.clone();
            }
            let id = sketch.add_point(p);
            if matches!(role, Role::End(_)) {
                joints.push((p, id.clone()));
            }
            id
        });
        let id = sketch.fresh("c");
        let projected = Some(edge_ref(bodies.iter(), brep, *e as usize, &Frame::WORLD));
        sketch.curves.push(Entity {
            id,
            shape,
            construction: false,
            fixed: false,
            turned: false,
            projected,
            face: Some(face.clone()),
            ahead: None,
            stands_in: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use mahito_kernel::surface::Flat;
    use mahito_kernel::{Cap, Nurbs, NurbsCurve, Patch, sew};

    use super::*;

    /// A round loft that bulges, with a rod through it along x and so through its seam, the half of it
    /// that lies across the seam, and a square one that turns with a rod through it.
    fn lofts(high: f64, wide: f64, rod: f64) -> Vec<Arc<Body>> {
        let ring = |z: f64, r: f64| {
            let arc = NurbsCurve::arc(&Frame::translation(v3(0.0, 0.0, z)), r, 0.0, std::f64::consts::TAU);
            vec![arc]
        };
        let square = |z: f64, turn: f64| -> Vec<NurbsCurve> {
            let at = |i: usize| {
                let (sin, cos) = (turn + std::f64::consts::PI * (0.25 + 0.5 * i as f64)).sin_cos();
                v3(wide * cos, wide * sin, z)
            };
            (0..4).map(|i| NurbsCurve::line(at(i), at(i + 1))).collect()
        };
        let round = [ring(0.0, wide), ring(high * 0.3, wide * 1.6), ring(high * 0.6, wide * 0.4), ring(high, wide)];
        let bodies = [(3, round.to_vec()), (3, round.to_vec()), (1, vec![square(0.0, 0.0), square(high, 0.5)])];
        let made = bodies.into_iter().enumerate().map(|(k, (degree, rows))| {
            let knots = [vec![0.0; degree + 1], vec![1.0; degree + 1]].concat();
            let side = |i: usize| {
                let curves: Vec<NurbsCurve> = rows.iter().map(|row| row[i].clone()).collect();
                let surface = Nurbs::over(&curves, degree, knots.clone()).unwrap();
                Patch { surface: surface.into(), label: format!("f{k}:side:{i}").into() }
            };
            let sides: Vec<Patch> = (0..rows[0].len()).map(side).collect();
            let cap = |z: f64, end: &str, rank: i32| Cap {
                plane: Flat::through(v3(0.0, 0.0, z), V3::Z),
                label: format!("f{k}:{end}").into(),
                rank,
                up: V3::ZERO,
            };
            let mut registry = Registry::default();
            let solid = sew(&mut registry, &sides, &[cap(0.0, "start", -1), cap(high, "end", 1)]).unwrap();
            let round = Profile::new(vec![vec![(Curve::circle(v2(0.0, rod), 0.3), "hole".into())]]);
            let ends = Ends {
                start: "s".into(),
                end: "e".into(),
                ranks: [-1, 1],
                ways: Ways::RANKS,
                up: V3::ZERO,
                laid: [None; 3],
            };
            let along = Frame::new(V3::ZERO, V3::X, V3::Y);
            let mut tool = prism(&mut registry, &along, &round, -9.0, 9.0, 0.0, &ends).unwrap();
            if k == 1 {
                let square = [(-9.0, -9.0), (9.0, -9.0), (9.0, 9.0), (-9.0, 9.0)].map(|(x, y)| v2(x, y));
                let sides = (0..4).map(|i| (Curve::Line { a: square[i], b: square[(i + 1) % 4] }, "half".into()));
                let wide = Profile::new(vec![sides.collect()]);
                tool = prism(&mut registry, &along, &wide, -9.0, 0.0, 0.0, &ends).unwrap();
            }
            let solid = mahito_kernel::combine(&solid, &tool, Op::Difference).unwrap();
            Arc::new(Body::new(format!("f{k}:0"), "root", Lump::new(Arc::new(solid))))
        });
        made.collect()
    }

    #[test]
    fn free_form_faces_and_edges_are_found_again() {
        let was = lofts(4.0, 1.5, 1.8);
        for now in [lofts(4.0, 1.5, 2.1), lofts(5.0, 1.8, 2.4), lofts(3.4, 1.1, 1.2)] {
            for (old, new) in was.iter().zip(&now) {
                let (a, b) = (old.brep(), new.brep());
                assert_eq!((a.faces.len(), a.edges.len()), (b.faces.len(), b.edges.len()));
                // In a body like it a thing is where it was, but for how much all of it has grown.
                let mut taken = Vec::new();
                for f in 0..a.faces.len() {
                    let r = face_ref(was.iter(), a, f, &Frame::WORLD);
                    let (body, found) = find_face(now.iter(), &r).unwrap();
                    assert_eq!((&body.id, b.label(found)), (&old.id, a.label(f)));
                    assert_eq!(b.surface(found).kind(), a.surface(f).kind());
                    assert!(a.faces[f].centroid.y * b.faces[found].centroid.y > -1e-9, "on the other side");
                    taken.push(found);
                }
                taken.sort_unstable();
                taken.dedup();
                assert_eq!(taken.len(), a.faces.len(), "each is another one");
                taken.clear();
                for e in 0..a.edges.len() {
                    let r = edge_ref(was.iter(), a, e, &Frame::WORLD);
                    let (body, found) = find_edge(now.iter(), &r).unwrap();
                    assert_eq!((&body.id, b.edges[found].kind()), (&old.id, a.edges[e].kind()));
                    let (p, q) = (a.edges[e].middle(), b.edges[found].middle());
                    assert!((p.x * q.x > -0.1) && (p.y * q.y > -0.1), "{p:?} is now {q:?}");
                    taken.push(found);
                }
                taken.sort_unstable();
                taken.dedup();
                assert_eq!(taken.len(), a.edges.len(), "each is another one");
            }
        }
    }
}
