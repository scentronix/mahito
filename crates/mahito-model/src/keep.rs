//! A worked-out model as bytes, so that it need not be worked out again.
//!
//! Kept are the document, what every feature came to, and the bodies at the end. The bodies after every
//! feature would be many times as large, so only those 1, 3, 7, 15 … features before the end are kept,
//! and from there the others are worked out again: at most about twice what a change does itself.

use std::sync::Arc;

use mahito_kernel::{Frame, Keep, Registry, Solid, keep};

use crate::doc::{Document, Operation};
use crate::eval::{
    Body, Course, Lump, Model, ModelError, Origin, Output, Own, Recipe, Step, ThreadPlace, Tool, Unrolled, values,
};

keep!(struct Output { frame, older, bodies, tools, courses, threads, unrolled, tie, unseen });
keep!(struct Course { goes, there, runs, turns });
keep!(struct ThreadPlace { component, thread, faces, inside, radius, at, way, from, to });
keep!(struct Unrolled { body, folded, bends, still, k });
keep!(struct Tool { shape, operation, bodies, first, own, copy });
keep!(struct Own { body, faces });
keep!(enum Recipe {
    0 Prism { plane, profile, from, to, taper, ends },
    1 Turned { axis, profile, start, sweep, ends, up, order },
    2 Swept { plane, profile, path, at, ends },
    3 Lofted { patches, caps },
    4 Again { what },
    5 Between { plane, run, up, profile, taper, base, top, ends },
    6 Upto { whole, stop, how },
    7 Opening { plane, slabs, slope, ends },
    8 Without { whole, less },
});
keep!(enum Operation { 0 New {}, 1 Join {}, 2 Cut {}, 3 Intersect {} });

/// What a feature came to, for each in the timeline.
struct Came {
    output: Output,
    lines: usize,
    issue: Option<Issue>,
}

/// Why it could not be worked out, with the code as its place in [`CODES`].
struct Issue {
    code: usize,
    message: String,
    feature: Option<String>,
    warning: bool,
}

/// A body, once for all the states that have it.
struct Whole {
    id: String,
    component: String,
    solid: Arc<Solid>,
}

/// What there was after one of the features, with the bodies by their place in the list of them.
struct State {
    step: usize,
    places: Vec<(String, Frame)>,
    split_off: Vec<String>,
    threads: Vec<ThreadPlace>,
    bodies: Vec<usize>,
}

keep!(struct Came { output, lines, issue });
keep!(struct Issue { code, message, feature, warning });
keep!(struct Whole { id, component, solid });
keep!(struct State { step, places, split_off, threads, bodies });

/// What a feature can fail with. A model with an issue that is not in here is not kept.
const CODES: [&str; 4] = ["MODEL_ERROR", "NEEDS_FUSION", "LOST_REFERENCE", "BAD_EXPRESSION"];

impl Model {
    /// All that [`Model::unpacked`] needs besides the text of the document this was worked out from.
    /// None if the model was changed since, see [`Model::afresh`], or if it has no features.
    pub fn packed(&self) -> Option<Vec<u8>> {
        let origin = self.origin.as_ref()?;
        if self.steps.is_empty() || self.unchanged != self.steps.len() || self.doc != origin.after {
            return None;
        }
        let mut out = Vec::new();
        serde_json::to_string(&origin.after).ok()?.put(&mut out);
        origin.parted.put(&mut out);
        origin.registry.put(&mut out);
        origin.once.put(&mut out);
        // Every field is named, here and below, so that a new one does not compile until it is kept.
        for Step { bodies: _, places: _, split_off: _, threads: _, output, issue, lines, bare: _, made: _ } in
            &self.steps
        {
            let issue = match issue {
                // Only its message is read of an issue that was kept.
                Some(ModelError { code, message, feature, warning, way: _ }) => {
                    let code = CODES.iter().position(|c| c == code)?;
                    Some(Issue { code, message: message.clone(), feature: feature.clone(), warning: *warning })
                }
                None => None,
            };
            Came { output: output.clone(), lines: *lines, issue }.put(&mut out);
        }
        let mut bodies: Vec<Arc<Body>> = Vec::new();
        let mut states = Vec::new();
        for i in self.held() {
            let Step { bodies: own, places, split_off, threads, .. } = self.whole(i)?;
            let place = |body: &Arc<Body>| {
                bodies.iter().position(|b| Arc::ptr_eq(b, body)).unwrap_or_else(|| {
                    bodies.push(body.clone());
                    bodies.len() - 1
                })
            };
            let bodies = own.iter().map(place).collect();
            let places = places.iter().map(|(id, at)| (id.clone(), *at)).collect();
            let split_off = split_off.iter().cloned().collect();
            states.push(State { step: i, places, split_off, threads: threads.clone(), bodies });
        }
        let whole = |body: &Arc<Body>| {
            let Body { id, component, solid, brep: _ } = &**body;
            Whole { id: id.clone(), component: component.clone(), solid: solid.clone() }
        };
        bodies.iter().map(whole).collect::<Vec<_>>().put(&mut out);
        states.put(&mut out);
        Some(out)
    }

    /// The steps to keep with their bodies, from the last one back.
    fn held(&self) -> Vec<usize> {
        let mut held: Vec<usize> = self.steps.len().checked_sub(1).into_iter().collect();
        let once = self.origin.as_ref().is_some_and(|origin| origin.once);
        while let (true, Some(&last)) = (once, held.last()) {
            // Those that lack them now are not worked out for this.
            let (from, whole) = (self.steps.len() - 1, |i: &usize| self.whole(*i).is_some());
            let Some(wanted) = from.checked_sub(2 * (from - last) + 1) else { break };
            let Some(i) = (wanted..last).find(whole).or_else(|| (0..wanted).rev().find(whole)) else { break };
            held.push(i);
        }
        held
    }

    /// The model that the document with this text works out to. None if the bytes do not read, which
    /// they only have to for the same text and the same build of Mahito.
    pub fn unpacked(text: &str, mut from: &[u8]) -> Option<Model> {
        let from = &mut from;
        let mut before = Document::from_json(text).ok()?;
        let after: Document = serde_json::from_str(&String::take(from)?).ok()?;
        // Whoever goes by the one goes through the other with it.
        if after.timeline.len() != before.timeline.len() {
            return None;
        }
        let parted: Vec<String> = Vec::take(from)?;
        parted.iter().for_each(|pattern| before.part(pattern));
        let registry = Registry::take(from)?;
        let once = bool::take(from)?;
        let mut steps = Vec::with_capacity(after.timeline.len());
        for _ in &after.timeline {
            let Came { output, lines, issue } = Came::take(from)?;
            let issue = match issue {
                Some(Issue { code, message, feature, warning }) => {
                    Some(ModelError { code: CODES.get(code)?, message, feature, warning, way: None })
                }
                None => None,
            };
            let (bodies, places, split_off, threads, made) = Default::default();
            steps.push(Step { bodies, places, split_off, threads, output, issue, lines, bare: true, made });
        }
        let whole = |Whole { id, component, solid }| Arc::new(Body::new(id, &component, Lump::new(solid)));
        let all: Vec<Arc<Body>> = Vec::take(from)?.into_iter().map(whole).collect();
        for State { step, places, split_off, threads, bodies } in Vec::take(from)? {
            let step = steps.get_mut(step)?;
            step.places = places.into_iter().collect();
            step.split_off = split_off.into_iter().collect();
            step.threads = threads;
            step.bodies = bodies.iter().map(|&i| all.get(i).cloned()).collect::<Option<_>>()?;
            step.bare = false;
        }
        if steps.last()?.bare || !from.is_empty() {
            return None;
        }
        let values = values(&after).ok()?;
        let origin = Origin { before, parted, after, registry, values, once };
        let mut model = Model::unsettled(origin.after.clone());
        (model.unchanged, model.steps) = (steps.len(), steps);
        model.resume(origin);
        Some(model)
    }
}
