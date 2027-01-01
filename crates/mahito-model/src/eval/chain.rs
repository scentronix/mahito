//! Where the parts of a chain of joints stand in Fusion once the joints are driven.

use super::*;

/// A joint that holds, and its two parts by their numbers in the chain.
struct Tie {
    /// Where it is in the timeline.
    i: usize,
    parts: [usize; 2],
    motion: Motion,
    /// Where the joint is on the second.
    on: Frame,
    /// Where the first stands to the second, at rest and as it is driven.
    rest: Frame,
    driven: Frame,
    carries: bool,
}

impl Tie {
    fn is_driven(&self) -> bool {
        !self.rest.near(&self.driven, 1e-9)
    }

    /// How its first part turns and moves for one further, as seen from the root.
    fn moves(&self, places: &[Frame]) -> [f64; 6] {
        let at = places[self.parts[1]].then(&self.on);
        let (turn, go) = match self.motion {
            Motion::Rigid => (V3::ZERO, V3::ZERO),
            Motion::Slider { axis, .. } => (V3::ZERO, axis.of(&at)),
            Motion::Revolute { axis, .. } => (axis.of(&at), at.o.cross(axis.of(&at))),
        };
        [turn.x, turn.y, turn.z, go.x, go.y, go.z]
    }
}

/// Parts that joints tie together. `None` is the body of the component they are all in, which never moves.
struct Chain<'a> {
    parts: Vec<Option<(&'a str, &'a Occurrence)>>,
    ties: Vec<Tie>,
    /// The parts of it that are on a joint that only warned.
    warned: Vec<usize>,
}

/// What driving a joint further does.
pub enum Drive {
    /// One of its sides moves, and this part, which is on the other, stays. None if that is the component's own body.
    /// `held` if something holds that side, and it does not just stay as the second of the joint.
    Moves { still: Option<String>, held: bool },
    /// Both sides are held, and a part between them moves. These joints give way, by as much (1) or as much back (-1).
    Gives { still: Option<String>, joints: Vec<(String, f64)> },
    /// Both sides are held and nothing between them can move, or a joint that only warned is on the chain. Its value stays.
    Nothing,
    /// The joint is in a loop, where no part is on one side of it only, or it ties nothing now.
    Unknown,
}

/// Where driving its joints takes a chain.
pub(crate) struct Driven<'a> {
    /// None if something in it is grounded, which decides where all are.
    pub places: Option<BTreeMap<&'a str, Frame>>,
    /// Why nobody knows whether Fusion does the same: for a `loop`, for a part that moves and has a joint with a
    /// `warning`, or for parts that are `held`.
    pub doubt: Option<&'static str>,
    pub parts: Vec<&'a str>,
}

impl Model {
    /// The chain of a part once there are so many features, or all chains. `own` is the tie of the last of those
    /// features, while that is being worked out.
    fn chains(&self, count: usize, own: Option<[Frame; 3]>, of: Option<&str>) -> Vec<Chain<'_>> {
        let (mut parts, mut joints) = (BTreeMap::new(), Vec::new());
        let mut on: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, f) in self.doc.timeline[..count].iter().enumerate().filter(|(_, f)| !f.suppressed) {
            let joint = match &f.what {
                What::Occurrence(o) => {
                    parts.insert(f.id.as_str(), o);
                    continue;
                }
                What::Joint(j) => j,
                _ => continue,
            };
            let step = self.steps.get(i);
            let tie = match own.filter(|_| i + 1 == count) {
                Some(own) => Some(own),
                None => step.and_then(|step| step.output.tie),
            };
            let issue = step.filter(|_| own.is_none() || i + 1 < count).and_then(|step| step.issue.as_ref());
            if tie.is_none() && issue.is_none_or(|issue| !issue.warning) {
                continue;
            }
            for id in [&joint.one, &joint.two].into_iter().filter_map(|end| end.occurrence.as_deref()) {
                on.entry(id).or_default().push(joints.len());
            }
            joints.push((i, joint, tie.filter(|_| issue.is_none())));
        }
        let mut chains = Vec::new();
        let mut seen = BTreeSet::new();
        for start in of.into_iter().chain(on.keys().copied().filter(|_| of.is_none())) {
            let Some((start, o)) = parts.get_key_value(start).filter(|(id, _)| seen.insert(**id)) else { continue };
            let mut chain = Chain { parts: vec![Some((*start, *o))], ties: Vec::new(), warned: Vec::new() };
            let (mut numbers, mut met) = (BTreeMap::from([(Some(*start), 0)]), BTreeSet::new());
            let mut next = 0;
            while let Some(part) = chain.parts.get(next) {
                next += 1;
                let Some((id, _)) = part else { continue };
                for &n in on.get(id).into_iter().flatten() {
                    let (i, joint, tie) = joints[n];
                    let Some([on, rest, driven]) = tie else {
                        chain.warned.push(next - 1);
                        continue;
                    };
                    if !met.insert(n) {
                        continue;
                    }
                    let parts = [&joint.one, &joint.two].map(|end| {
                        let id = end.occurrence.as_deref();
                        *numbers.entry(id).or_insert_with(|| {
                            let part = id.and_then(|id| parts.get_key_value(id)).map(|(id, o)| (*id, *o));
                            seen.extend(part.map(|(id, _)| id));
                            chain.parts.push(part);
                            chain.parts.len() - 1
                        })
                    });
                    chain.ties.push(Tie { i, parts, motion: joint.motion, on, rest, driven, carries: joint.carries });
                }
            }
            chain.ties.sort_by_key(|tie| tie.i);
            chains.push(chain);
        }
        chains
    }

    /// Where the parts that joints tie to an occurrence stand once there are so many features, if driving the joints
    /// takes along the one that the others went to. `own` as in [`Self::chains`].
    pub(crate) fn driven(&self, id: &str, count: usize, own: [Frame; 3]) -> Option<BTreeMap<String, Frame>> {
        // Most have none of these.
        let moves = |f: &Feature| matches!(&f.what, What::Joint(j) if j.carries && j.motion != j.motion.at_rest());
        if !self.doc.timeline[..count].iter().any(moves) {
            return None;
        }
        let chain = self.chains(count, Some(own), Some(id)).pop()?;
        let places = chain.driven(&self.doc, false)?.places?;
        Some(places.into_iter().map(|(id, at)| (id.to_owned(), at)).collect())
    }

    /// The chains whose joints are driven, with where Fusion would have them.
    pub(crate) fn driven_there(&self) -> Vec<Driven<'_>> {
        let chains = self.chains(self.doc.timeline.len(), None, None);
        chains.iter().filter_map(|chain| chain.driven(&self.doc, true)).collect()
    }

    /// What driving a joint does in Fusion. An error if that is for Fusion's solver to say.
    pub fn drive(&self, joint: &str) -> Result<Drive> {
        let Some(i) = self.doc.position(joint) else { return Ok(Drive::Unknown) };
        let What::Joint(Joint { one, .. }) = &self.doc.timeline[i].what else { return Ok(Drive::Unknown) };
        let Some(chain) = self.chains(self.marker(), None, one.occurrence.as_deref()).pop() else {
            return Ok(Drive::Unknown);
        };
        let Some(tree) = chain.tree(&self.doc, self.marker()) else { return Ok(Drive::Unknown) };
        let n = chain.ties.iter().position(|tie| tie.i == i).filter(|n| !tree.looped[*n]);
        let Some((n, (_, held))) = n.and_then(|n| Some((n, chain.sides(&tree, n)?))) else {
            return Ok(Drive::Unknown);
        };
        let name = |p: usize| chain.parts[p].map(|(id, _)| id.to_owned());
        if held != [true; 2] {
            return Ok(Drive::Moves {
                still: name(chain.ties[n].parts[usize::from(!held[0])]),
                held: held != [false; 2],
            });
        }
        // With a joint that only warned on it Fusion moves nothing there.
        if !chain.warned.is_empty() {
            return Ok(Drive::Nothing);
        }
        let places: Vec<Frame> =
            chain.parts.iter().map(|part| part.map_or(Frame::WORLD, |(id, _)| self.place(id))).collect();
        match chain.give(&tree, n, &places) {
            Give::None => Ok(Drive::Nothing),
            Give::These(still, ties) => {
                let joint = |(n, by): (usize, f64)| (self.doc.timeline[chain.ties[n].i].id.clone(), by);
                Ok(Drive::Gives { still: name(still), joints: ties.into_iter().map(joint).collect() })
            }
            Give::Several => Err(ModelError::needs_fusion(
                "Driving a joint between parts that are held, where more than one of the other joints can give way,",
            )),
        }
    }

    /// Has an occurrence be there, by where its chain starts. Nothing changes if something in that is grounded.
    pub fn keep_at(&mut self, occurrence: &str, there: &Frame) -> Result<()> {
        let by = there.then(&self.place(occurrence).inverse());
        if by.near(&Frame::WORLD, 1e-9) {
            return Ok(());
        }
        let Some(chain) = self.chains(self.marker(), None, Some(occurrence)).pop() else { return Ok(()) };
        if chain.parts.iter().any(|part| part.is_none_or(|(_, o)| o.grounded)) {
            return Ok(());
        }
        let Some((root, _)) = chain.tree(&self.doc, 0).and_then(|tree| chain.parts[tree.root]) else { return Ok(()) };
        let root = root.to_owned();
        self.change(self.doc.position(&root).unwrap_or(0), |doc| {
            if let Some(What::Occurrence(o)) = doc.feature_mut(&root).map(|f| &mut f.what) {
                o.move_to(&by.then(&Frame::from_matrix(&o.transform)));
            }
            Ok(())
        })
    }
}

/// Which joints give way when one is driven whose two sides are held.
enum Give {
    None,
    /// A part that stays, and for each joint by how much it moves for one of the other.
    These(usize, Vec<(usize, f64)>),
    /// More than one joint can, or one by another amount than the other moves, or one of a loop, or one of a part that
    /// hangs on what moves. Only a solver can tell.
    Several,
}

/// How the parts of a chain hang on one of them.
struct Tree {
    root: usize,
    /// The ties of each part, but for those that close a loop.
    near: Vec<Vec<usize>>,
    /// The tie of each part to the one before it, and that one.
    before: Vec<Option<(usize, usize)>>,
    /// All parts, from the root on.
    order: Vec<usize>,
    closes: bool,
    /// Whether each tie is in a loop.
    looped: Vec<bool>,
    /// Whether driving leaves each part where it is.
    held: Vec<bool>,
    /// How many of those are at each part and beyond it.
    beyond: Vec<usize>,
}

impl<'a> Chain<'a> {
    /// Before any joint is driven one part stays where it was put. The first of a joint goes to the second, unless it is
    /// pinned by then. What closes a loop was there already. Driving heeds the pins that are on once there are `count`
    /// features, whenever they were set.
    fn tree(&self, doc: &Document, count: usize) -> Option<Tree> {
        let pinned = |parts: &[usize], i: usize| parts.iter().any(|p| self.pinned(doc, *p, i));
        let mut groups: Vec<Option<(usize, Vec<usize>)>> = (0..self.parts.len()).map(|p| Some((p, vec![p]))).collect();
        let mut of: Vec<usize> = (0..self.parts.len()).collect();
        let mut near: Vec<Vec<usize>> = vec![Vec::new(); self.parts.len()];
        let mut closing = Vec::new();
        for (n, tie) in self.ties.iter().enumerate() {
            let [one, two] = tie.parts.map(|p| of[p]);
            if one == two {
                closing.push(n);
                continue;
            }
            let (first, mut second) = (groups[one].take()?, groups[two].take()?);
            if pinned(&first.1, tie.i) && !pinned(&second.1, tie.i) {
                second.0 = first.0;
            }
            first.1.iter().for_each(|p| of[*p] = two);
            second.1.extend(first.1);
            groups[two] = Some(second);
            tie.parts.iter().for_each(|p| near[*p].push(n));
        }
        let (root, _) = groups.into_iter().flatten().next()?;

        let mut before: Vec<Option<(usize, usize)>> = vec![None; self.parts.len()];
        let mut order = vec![root];
        for at in 0.. {
            let Some(&p) = order.get(at) else { break };
            for &n in &near[p] {
                let other = self.ties[n].parts[usize::from(self.ties[n].parts[0] == p)];
                if other != root && before[other].is_none() {
                    before[other] = Some((n, p));
                    order.push(other);
                }
            }
        }
        // With what closes a loop all is in it that leads from one of its parts to the other.
        let mut looped = vec![false; self.ties.len()];
        for &n in &closing {
            let to_root = |p: usize| {
                std::iter::successors(before[p], |(_, next)| before[*next]).map(|(n, _)| n).collect::<Vec<_>>()
            };
            let [one, two] = self.ties[n].parts.map(to_root);
            looped[n] = true;
            one.iter().filter(|n| !two.contains(n)).chain(two.iter().filter(|n| !one.contains(n))).for_each(|n| {
                looped[*n] = true;
            });
        }
        let grounded = |p: usize| self.parts[p].is_none_or(|(_, o)| o.grounded);
        let held: Vec<bool> = (0..self.parts.len()).map(|p| grounded(p) || self.pinned(doc, p, count)).collect();
        let mut beyond: Vec<usize> = held.iter().map(|held| usize::from(*held)).collect();
        for &p in order.iter().rev() {
            if let Some((_, next)) = before[p] {
                beyond[next] += beyond[p];
            }
        }
        Some(Tree { root, near, before, order, closes: !closing.is_empty(), looped, held, beyond })
    }

    /// Whether a part is pinned once there are so many features.
    fn pinned(&self, doc: &Document, p: usize, count: usize) -> bool {
        self.parts[p].is_some_and(|(id, o)| !o.pins.is_empty() && doc.pinned(id, count))
    }

    /// The part of a tie that is further from the root, and whether each of its sides is held.
    fn sides(&self, tree: &Tree, n: usize) -> Option<(usize, [bool; 2])> {
        let [one, two] = self.ties[n].parts;
        let far = [one, two].into_iter().find(|p| tree.before[*p].is_some_and(|(by, _)| by == n))?;
        let (beyond, rest) = (tree.beyond[far] > 0, tree.beyond[far] < tree.beyond[tree.root]);
        Some((far, if far == one { [beyond, rest] } else { [rest, beyond] }))
    }

    /// Which joints give way for one between two parts that are held. What is held does not move, so along the joints
    /// from one of those parts to another all motions come to nothing.
    fn give(&self, tree: &Tree, driven: usize, places: &[Frame]) -> Give {
        let held = |p: usize| tree.held[p];
        // All that the driven joint can move, up to the first parts that are held, and the joints that move each.
        let mut met: Vec<(usize, Vec<(usize, f64)>)> = vec![(self.ties[driven].parts[1], Vec::new())];
        for at in 0.. {
            let Some((p, by)) = met.get(at).cloned() else { break };
            for &n in tree.near[p].iter().filter(|n| !held(p) || at == 0 && **n == driven) {
                let [one, two] = self.ties[n].parts;
                let (next, way) = if one == p { (two, -1.0) } else { (one, 1.0) };
                if met.iter().all(|(q, _)| *q != next) {
                    let own = (self.ties[n].motion != Motion::Rigid).then_some((n, way));
                    met.push((next, by.iter().copied().chain(own).collect()));
                }
            }
        }
        met.retain(|(p, _)| held(*p));
        let [(still, first), others @ ..] = &met[..] else { return Give::None };
        // The driven one comes last, so that the others say what can be said of it.
        let mut ties: Vec<usize> = met.iter().flat_map(|(_, by)| by.iter().map(|(n, _)| *n)).collect();
        ties.sort_by_key(|n| (*n == driven, *n));
        ties.dedup();
        let motions: Vec<[f64; 6]> = ties.iter().map(|n| self.ties[*n].moves(places)).collect();
        // A row for each way in which another part would move to the first, and a column for each joint.
        let mut rows = Vec::new();
        for (_, by) in others {
            for axis in 0..6 {
                let of = |by: &[(usize, f64)], n| by.iter().find(|(m, _)| *m == n).map_or(0.0, |(_, way)| *way);
                let to = |(n, motion): (&usize, &[f64; 6])| (of(by, *n) - of(first, *n)) * motion[axis];
                rows.push(ties.iter().zip(&motions).map(to).collect::<Vec<_>>());
            }
        }
        let last = ties.len() - 1;
        let (mut pivots, mut free) = (Vec::new(), 0);
        for column in 0..=last {
            let done = pivots.len();
            let best = (done..rows.len()).max_by(|a, b| rows[*a][column].abs().total_cmp(&rows[*b][column].abs()));
            let Some(best) = best.filter(|best| rows[*best][column].abs() > 1e-7) else {
                free += 1;
                continue;
            };
            rows.swap(done, best);
            let by = rows[done][column];
            rows[done].iter_mut().for_each(|v| *v /= by);
            let row = rows[done].clone();
            for (_, other) in rows.iter_mut().enumerate().filter(|(i, _)| *i != done) {
                let by = other[column];
                other.iter_mut().zip(&row).for_each(|(v, own)| *v -= by * own);
            }
            pivots.push(column);
        }
        if pivots.contains(&last) {
            return Give::None;
        }
        let mut out = Vec::new();
        for (row, column) in rows.iter().zip(&pivots) {
            let by = -row[last];
            if by.abs() < 1e-7 {
                continue;
            }
            // Only joints that move along the same line, or about it, give way however far this one is driven.
            let same = |way: f64| motions[*column].iter().zip(&motions[last]).all(|(a, b)| (a * way - b).abs() < 1e-7);
            if (by.abs() - 1.0).abs() > 1e-7 || !(same(1.0) || same(-1.0)) {
                return Give::Several;
            }
            out.push((ties[*column], by.signum()));
        }
        // What closes a loop was not asked. It can only hold more, so that nothing moves was true all the same.
        let loops = ties.iter().any(|n| tree.looped[*n]);
        if free > 1 || loops || self.may_lag(tree, driven, &out) { Give::Several } else { Give::These(*still, out) }
    }

    /// Whether something hangs on what moves between two parts that are held, by a joint that could give way as well. On
    /// the part that the driven joint is on it comes along, but further on Fusion has left it behind.
    fn may_lag(&self, tree: &Tree, driven: usize, gives: &[(usize, f64)]) -> bool {
        self.ties[driven].parts.into_iter().any(|end| {
            // All that moves with this side, each with the tie to the one before it and the number of that.
            let mut moves = vec![(end, None)];
            for at in 0.. {
                let Some(&(p, _)) = moves.get(at) else { break };
                for &n in tree.near[p].iter().filter(|n| **n != driven && gives.iter().all(|(m, _)| m != *n)) {
                    let next = self.ties[n].parts[usize::from(self.ties[n].parts[0] == p)];
                    if moves.iter().all(|(q, _)| *q != next) {
                        moves.push((next, Some((n, at))));
                    }
                }
            }
            if moves.iter().any(|(p, _)| tree.held[*p]) {
                return false; // This side stays.
            }
            let mut needed = vec![false; moves.len()];
            for at in (0..moves.len()).rev() {
                needed[at] |= gives.iter().any(|(n, _)| self.ties[*n].parts.contains(&moves[at].0));
                if let (true, Some((_, before))) = (needed[at], moves[at].1) {
                    needed[before] = true;
                }
            }
            (0..moves.len()).filter(|at| !needed[*at]).any(|at| {
                let (mut at, mut turns) = (at, false);
                while let (false, Some((n, before))) = (needed[at], moves[at].1) {
                    turns |= self.ties[n].motion != Motion::Rigid;
                    at = before;
                }
                turns && at != 0
            })
        })
    }

    /// Where the parts stand once the joints are driven one after the other. Each moves all that hangs on its first part,
    /// or on its second if only the first is held. `there` asks that of every joint, as Fusion does. Otherwise only those
    /// that carry do so, and one of up to 0.1.4 leaves the part in its place that the others went to. None if no such
    /// joint is driven, and here also for a chain in which something is grounded, as that decides where all are.
    fn driven(&self, doc: &Document, there: bool) -> Option<Driven<'a>> {
        let moves = |tie: &Tie| tie.is_driven() && (there || tie.carries);
        let grounded = self.parts.iter().any(|part| part.is_none_or(|(_, o)| o.grounded));
        if !self.ties.iter().any(moves) || grounded && !there {
            return None;
        }
        let tree = self.tree(doc, usize::MAX)?;
        // Where a part stands to the one before it, and to the root, once the joints up to one are driven.
        let step = |p: usize, n: usize, count: usize| {
            let tie = &self.ties[n];
            let is = if n < count { &tie.driven } else { &tie.rest };
            if tie.parts[0] == p { *is } else { is.inverse() }
        };
        let stands = |mut p: usize, count: usize| {
            let mut at = Frame::WORLD;
            while let Some((n, next)) = tree.before[p] {
                at = step(p, n, count).then(&at);
                p = next;
            }
            at
        };
        // What is grounded stays where it is, and the root with it.
        let mut at = self.parts[tree.root].map_or(Frame::WORLD, |(_, o)| Frame::from_matrix(&o.transform));
        let (mut stuck, mut warned) = (Vec::new(), false);
        for (n, tie) in self.ties.iter().enumerate().filter(|(_, tie)| moves(tie)) {
            let Some((far, held)) = self.sides(&tree, n) else { continue };
            if held == [true; 2] && !tree.looped[n] {
                stuck.push(n);
            }
            let goes = if held[0] { tie.parts[1] } else { tie.parts[0] };
            let is_beyond =
                |p: usize| std::iter::successors(Some(p), |p| tree.before[*p].map(|(_, next)| next)).any(|p| p == far);
            warned |= held != [true; 2] && self.warned.iter().any(|p| is_beyond(*p) == (goes == far));
            if goes != far && !grounded && held != [true; 2] {
                at = at.then(&stands(far, n)).then(&stands(far, n + 1).inverse());
            }
        }
        // What is held stays as it was at rest. If a part between moved for that, Fusion moves it just so.
        let count = self.ties.len();
        let held: Vec<usize> = (0..self.parts.len()).filter(|p| tree.held[*p]).collect();
        let gave = !stuck.is_empty() && self.warned.is_empty() && {
            let apart = |p: usize, count| stands(held[0], count).inverse().then(&stands(p, count));
            let now: Vec<Frame> = (0..self.parts.len()).map(|p| stands(p, count)).collect();
            held.iter().all(|p| apart(*p, 0).near(&apart(*p, count), 1e-7))
                && stuck.iter().all(|n| matches!(self.give(&tree, *n, &now), Give::These(..)))
        };
        if gave && !grounded && self.ties.iter().all(|tie| moves(tie) || !tie.is_driven()) {
            let by = stands(held[0], 0).then(&stands(held[0], count).inverse());
            at = self.parts[tree.root].map_or(Frame::WORLD, |(_, o)| Frame::from_matrix(&o.transform)).then(&by);
        }
        let parts = self.parts.iter().flatten().map(|(id, _)| *id);
        let places = (!grounded).then(|| {
            let mut places = vec![at; self.parts.len()];
            for &p in &tree.order[1..] {
                let (n, next) = tree.before[p].unwrap_or((0, tree.root));
                places[p] = places[next].then(&step(p, n, self.ties.len()));
            }
            parts.clone().zip(places).collect()
        });
        // Nobody has looked at what Fusion does with a loop but where something grounded, and no pin, holds it.
        let pins = (0..self.parts.len()).any(|p| self.pinned(doc, p, usize::MAX));
        let turns = self.ties.iter().zip(&tree.looped).any(|(tie, looped)| *looped && moves(tie));
        let doubt = [
            ("loop", if grounded { pins && turns } else { tree.closes }),
            ("held", !stuck.is_empty() && !gave),
            ("warning", warned),
        ];
        let doubt = doubt.into_iter().find_map(|(why, is)| is.then_some(why));
        Some(Driven { doubt, places, parts: parts.collect() })
    }
}
