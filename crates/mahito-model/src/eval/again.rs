//! Fillets, chamfers, shells and combines in patterns and mirrors. They have no solid of their own to put
//! elsewhere: they work on what other features made, so a copy does them again on the copies of those.

use mahito_kernel::blend::Pick;
use mahito_kernel::{Blend, Blending, Frame, Label, V3, keep};

use super::*;

#[derive(Clone, Debug)]
pub(crate) enum Again {
    /// Fillets and chamfers.
    Blended {
        rims: Vec<Rim>,
    },
    /// A shell of this body, with these faces left open: their labels, and a point on each.
    Hollowed {
        body: String,
        open: Vec<(String, V3)>,
        thickness: f64,
    },
    Combined {
        target: String,
        tools: Vec<String>,
        operation: Operation,
        keep: bool,
    },
}

/// An edge that was blended, as it was before.
#[derive(Clone, Debug)]
pub(crate) struct Rim {
    /// The labels of its two faces, in the order of the sizes on them.
    between: [String; 2],
    middle: V3,
    round: bool,
    size: f64,
    second: Option<f64>,
    label: Label,
}

impl Rim {
    fn blend(&self) -> Blend {
        match (self.round, self.second) {
            (true, _) => Blend::Fillet(self.size),
            (false, None) => Blend::Chamfer(self.size),
            (false, Some(second)) => Blend::ChamferTwo(self.size, second),
        }
    }
}

keep!(enum Again {
    0 Blended { rims },
    1 Hollowed { body, open, thickness },
    2 Combined { target, tools, operation, keep },
});
keep!(struct Rim { between, middle, round, size, second, label });

impl Again {
    /// The blends of some edges of a body.
    pub(super) fn blended(brep: &Brep, picks: &[Pick]) -> Again {
        let rim = |(e, blend, label): &Pick| {
            let (round, size, second) = match *blend {
                Blend::Fillet(size) => (true, size, None),
                Blend::Chamfer(size) => (false, size, None),
                Blend::ChamferTwo(size, second) => (false, size, Some(second)),
            };
            let (between, edge) = (edge_names(brep, *e as usize), &brep.edges[*e as usize]);
            Rim { between, middle: edge.middle(), round, size, second, label: label.clone() }
        };
        Again::Blended { rims: picks.iter().map(rim).collect() }
    }

    pub(super) fn hollowed(body: &Body, open: &[usize], thickness: f64) -> Again {
        let brep = body.brep();
        let open = open.iter().map(|f| (brep.label(*f).to_string(), brep.faces[*f].inside)).collect();
        Again::Hollowed { body: body.id.clone(), open, thickness }
    }

    /// The same where the copy is. What it is done to there is only known once that is made.
    pub(super) fn moved(&self, by: &Frame) -> Again {
        let mut out = self.clone();
        match &mut out {
            Again::Blended { rims } => rims.iter_mut().for_each(|rim| rim.middle = by.point(rim.middle)),
            Again::Hollowed { open, .. } => open.iter_mut().for_each(|(_, on)| *on = by.point(*on)),
            Again::Combined { .. } => {}
        }
        out
    }
}

/// The feature that put a face where it is: the last to repeat it, or else the one that made it.
fn put_there_by(label: &str) -> &str {
    let is_feature = |id: &str| id.strip_prefix('f').is_some_and(|n| n.parse::<u32>().is_ok());
    let copied = label.rsplit('#').find_map(|mark| mark.split_once('.').filter(|(id, _)| is_feature(id)));
    copied.map_or(made_in(label), |(id, _)| id)
}

impl Tool {
    pub(super) fn again(what: Again) -> Tool {
        let (operation, shape) = (Operation::New, Recipe::Again { what });
        Tool { shape, operation, bodies: None, first: false, own: Vec::new(), copy: None }
    }

    pub(super) fn is_again(&self) -> bool {
        matches!(self.shape, Recipe::Again { .. })
    }
}

impl Work<'_> {
    /// Does the first of these again, and those after it that belong to the same feature if they can go in
    /// one. Returns how many it did.
    pub(super) fn again(&mut self, tools: &mut [Tool]) -> Result<usize> {
        let Some((of, nth)) = tools[0].copy.clone() else { return Ok(1) };
        let Recipe::Again { what } = &mut tools[0].shape else { return Ok(1) };
        match what {
            Again::Blended { .. } => {
                let same = |tool: &Tool| {
                    let blends = matches!(tool.shape, Recipe::Again { what: Again::Blended { .. } });
                    blends && tool.copy.as_ref().is_some_and(|(other, _)| *other == of)
                };
                let many = tools.iter().take_while(|tool| same(tool)).count();
                self.blend_again(&of, &mut tools[..many])?;
                return Ok(many);
            }
            Again::Hollowed { body, open, thickness } => {
                *body = self.image(&of, nth, body)?;
                let on = self.body(body)?;
                let mut faces = Vec::new();
                let brep = on.brep();
                for (label, at) in open {
                    let copied = |f: &usize| self.original(brep.label(*f)) == Some((nth, label.clone()));
                    let f = brep.face_at(*at, 1e-6).filter(copied);
                    let f = f.ok_or_else(|| self.not_as_there(&of, "face"))?;
                    (*label, *at) = (brep.label(f).to_string(), brep.faces[f].inside);
                    faces.push(f);
                }
                let left = self.made(Job::Hollowed(on.solid.clone(), faces, *thickness))?;
                self.replace(body, left.lumps().to_vec());
            }
            Again::Combined { target, tools, operation, keep } => {
                for tool in &mut *tools {
                    *tool = self.image(&of, nth, tool)?;
                }
                if let Some(image) = self.images.get(&nth).and_then(|images| images.get(target)) {
                    target.clone_from(image);
                }
                let since = self.splits.len();
                self.combined(target, tools, *operation, *keep)?;
                self.pair_pieces(&of, nth, since);
            }
        }
        Ok(1)
    }

    /// For the label of a face of a copy the how manieth that is, and the label in the original. What was
    /// done to the copy since can have added to the end of it.
    fn original(&self, label: &str) -> Option<(usize, String)> {
        let mark = format!("#{}.", self.feature);
        let (_, rest) = label.split_once(&mark)?;
        let digits = &rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())];
        let nth = digits.parse::<usize>().ok()?.checked_sub(1)?;
        Some((nth, label.replace(&format!("{mark}{digits}"), "")))
    }

    /// The body that a copy has for one that the original worked on.
    fn image(&self, of: &str, nth: usize, body: &str) -> Result<String> {
        let image = self.images.get(&nth).and_then(|images| images.get(body));
        image.cloned().ok_or_else(|| self.wants(of, made_in(body), "body"))
    }

    /// Why a feature cannot be repeated: without the one that made what it was done to, or where that is not there.
    fn wants(&self, of: &str, maker: &str, what: &str) -> ModelError {
        if self.repeats(maker) {
            return self.not_as_there(of, what);
        }
        ModelError::model(format!(
            "'{}' is done to something that is not repeated with it. Repeat '{}' too, in the same feature.",
            self.name(of),
            self.name(maker)
        ))
    }

    /// Whether the pattern or mirror that is worked on repeats this feature.
    fn repeats(&self, id: &str) -> bool {
        self.model.doc.feature(&self.feature).is_some_and(|f| f.what.repeated().iter().any(|other| other == id))
    }

    fn name(&self, id: &str) -> String {
        let doc = &self.model.doc;
        doc.feature(id).map_or("the feature it is from".into(), |f| doc.feature_name(f))
    }

    fn not_as_there(&self, of: &str, what: &str) -> ModelError {
        let name = self.name(of);
        ModelError::needs_fusion(&format!("Repeating '{name}' where a copy has no such {what} as the original"))
    }

    fn blend_again(&mut self, of: &str, tools: &mut [Tool]) -> Result<()> {
        // Every edge there is, by its faces.
        let bodies: Vec<Arc<Body>> = self.own().cloned().collect();
        let mut copied: BTreeMap<(usize, String), &str> = BTreeMap::new();
        let mut edges: BTreeMap<[&str; 2], Vec<(usize, usize)>> = BTreeMap::new();
        for (b, body) in bodies.iter().enumerate() {
            let brep = body.brep();
            let labels = (0..brep.faces.len()).map(|f| &**brep.label(f));
            copied.extend(labels.filter_map(|label| Some((self.original(label)?, label))));
            for (e, edge) in brep.edges.iter().enumerate() {
                let mut names = edge.faces.map(|f| &**brep.label(f as usize));
                names.sort_unstable();
                edges.entry(names).or_default().push((b, e));
            }
        }
        let mut jobs: BTreeMap<usize, Vec<Pick>> = BTreeMap::new();
        for tool in tools {
            let nth = tool.copy.as_ref().map_or(0, |(_, nth)| *nth);
            let Recipe::Again { what: Again::Blended { rims } } = &mut tool.shape else { continue };
            for rim in rims {
                // A face that is not repeated is the same one for every copy.
                let there = rim.between.each_ref().map(|name| copied.get(&(nth, name.clone())));
                if there == [None; 2] {
                    let makers = rim.between.each_ref().map(|name| put_there_by(name));
                    let doc = &self.model.doc;
                    let last = if doc.position(makers[0]) < doc.position(makers[1]) { makers[1] } else { makers[0] };
                    return Err(self.wants(of, last, "edge"));
                }
                for (name, copy) in rim.between.iter_mut().zip(there) {
                    if let Some(copy) = copy {
                        *name = (*copy).to_owned();
                    }
                }
                let mut names = rim.between.each_ref().map(String::as_str);
                names.sort_unstable();
                let found = edges.get(&names).map_or(&[][..], Vec::as_slice);
                // Fusion looks for the edge that goes through the same place, and does all of it, however long it is.
                let here = |(b, e): &&(usize, usize)| {
                    let edge = &bodies[*b].brep().edges[*e];
                    let plain = matches!(edge.curve, EdgeCurve::Line | EdgeCurve::Circle { .. });
                    let near = if plain { 1e-6 } else { 1e-3 };
                    let ends = [edge.points[0], edge.points[edge.points.len() - 1]];
                    let inside = edge.closed() || ends.iter().all(|end| end.dist(rim.middle) > near);
                    inside && edge.distance(rim.middle) < near
                };
                let Some(&(b, e)) = found.iter().find(here) else {
                    if !found.is_empty() {
                        return Err(ModelError::needs_fusion(&format!(
                            "Repeating '{}' where the edge of a copy does not reach the middle of the original's",
                            self.name(of)
                        )));
                    }
                    // What is not repeated may not come as far as here.
                    let far = |i: &usize| {
                        let breps = bodies.iter().map(|body| body.brep());
                        let mut faces = breps.flat_map(|brep| (0..brep.faces.len()).map(move |f| (brep, f)));
                        !faces.any(|(brep, f)| {
                            let box_of = |i: &u32| brep.solid.facet_bounds(&brep.solid.facets[*i as usize]);
                            let corners = brep.faces[f].facets.iter().map(box_of).flat_map(|b| [b.min, b.max]);
                            let (all, at) = (Bounds::of(corners), rim.middle);
                            let gap = (all.min - at).max(at - all.max);
                            **brep.label(f) == *rim.between[*i] && gap.x.max(gap.y).max(gap.z) < 1e-6
                        })
                    };
                    let maker = (0..2).find(|i| there[*i].is_none() && far(i)).map(|i| put_there_by(&rim.between[i]));
                    return Err(match maker.filter(|maker| !self.repeats(maker)) {
                        Some(maker) => ModelError::model(format!(
                            "'{}' is done to an edge with '{maker}', which is not there where a copy comes. Repeat \
                             '{maker}' too, in the same feature, or have the copies come where it is.",
                            self.name(of),
                            maker = self.name(maker),
                        )),
                        None => self.not_as_there(of, "edge"),
                    });
                };
                let now = edge_names(bodies[b].brep(), e);
                if let Some(second) = rim.second.filter(|_| now != rim.between) {
                    (rim.size, rim.second) = (second, Some(rim.size));
                }
                rim.between = now;
                rim.middle = bodies[b].brep().edges[e].middle();
                rim.label = format!("{}#{}.{}", rim.label, self.feature, nth + 1).into();
                jobs.entry(b).or_default().push((e as u32, rim.blend(), rim.label.clone()));
            }
        }
        for (b, picks) in jobs {
            let how = Blending::plan(&mut self.model.registry, bodies[b].brep(), &picks)?;
            let left = self.made(Job::Blended(bodies[b].solid.clone(), how))?;
            self.replace(&bodies[b].id, left.lumps().to_vec());
        }
        Ok(())
    }
}
