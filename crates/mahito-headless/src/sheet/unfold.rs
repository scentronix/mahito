//! Unfold and refold: what they are made from, before and after they are added.

use mahito_model::doc::{FaceRef, What};
use mahito_model::eval::bends;
use mahito_model::sheet::{Refold, Sheet, Unfold};
use mahito_script::{Failure, Value};

use super::Of;
use crate::{Args, Got, List, Obj, Site, State, needs_fusion};

const FACE: &str = "a flat face of a sheet metal body";
const BENDS: &str = "an array of the round faces of bends, as body.getBendFaces() has them";
const UNFOLD: &str = "an UnfoldFeature of the same component";

/// Whether a list holds unfolds or refolds.
pub(super) fn is_list(list: &List) -> bool {
    matches!(list, List::Features(_, Some("fusion.UnfoldFeatures" | "fusion.RefoldFeatures")))
}

impl State {
    /// What `createInput` of the two collections makes.
    pub(super) fn begin_fold(&mut self, component: &str, refold: bool, args: &Args) -> Got<Sheet> {
        if !refold {
            let still = self.sheet_faces(args, 0, component, FACE)?;
            let [still] = <[FaceRef; 1]>::try_from(still).map_err(|_| args.wrong(0, FACE))?;
            return Ok(Sheet::Unfold(Unfold { still, bends: Some(Vec::new()) }));
        }
        match self.obj(args, 0, UNFOLD)? {
            Obj::Feature(unfold) if self.component_of(&unfold) == component && self.is_unfold(&unfold) => {
                Ok(Sheet::Refold(Refold { unfold }))
            }
            _ => Err(args.wrong(0, UNFOLD)),
        }
    }

    fn is_unfold(&self, id: &str) -> bool {
        matches!(self.model.doc.feature(id).map(|f| &f.what), Some(What::Sheet(Sheet::Unfold(_))))
    }

    /// Faces of sheet metal in a component.
    fn sheet_faces(&mut self, args: &Args, i: usize, component: &str, wanted: &str) -> Got<Vec<FaceRef>> {
        let mut out = Vec::new();
        for obj in self.objs(args, i, wanted)? {
            let Obj::Face(site, f) = obj else { return Err(args.wrong(i, wanted)) };
            let (site, f) = self.current_face(&site, f)?;
            if self.home(&site.body) != component || !self.is_sheet(&site.body)? {
                return Err(args.wrong(i, wanted));
            }
            out.push(self.face_of(&site, f));
        }
        Ok(out)
    }

    /// Sets a property of an input.
    pub(super) fn set_fold(&mut self, unfold: &mut Unfold, component: &str, prop: &str, args: &Args) -> Got<bool> {
        match prop {
            "stationaryFace" => {
                let still = self.sheet_faces(args, 0, component, FACE)?;
                let [still] = <[FaceRef; 1]>::try_from(still).map_err(|_| args.wrong(0, FACE))?;
                unfold.still = still;
            }
            "bendFaces" => unfold.bends = Some(self.sheet_faces(args, 0, component, BENDS)?),
            "isUnfoldAllBends" => match (args.flag(0, false), &unfold.bends) {
                (true, _) => unfold.bends = None,
                (false, None) => unfold.bends = Some(Vec::new()),
                _ => {}
            },
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// What an unfold or a refold says of itself.
    pub(super) fn get_fold(&mut self, of: &Of, sheet: &Sheet, prop: &str) -> Got<Option<Value>> {
        let home = self.sheet_home(of);
        Ok(Some(match (prop, sheet) {
            ("unfoldFeature", Sheet::Refold(r)) => self.put(Obj::Feature(r.unfold.clone())),
            ("isUnfoldAllBends", Sheet::Unfold(u)) => u.bends.is_none().into(),
            ("refoldFeature", Sheet::Unfold(_)) => {
                let Of::Feature(id) = of else { return Ok(None) };
                match self.refold_of(id) {
                    Some(refold) => self.put(Obj::Feature(refold)),
                    None => Value::Null,
                }
            }
            ("stationaryFace", Sheet::Unfold(u)) => {
                if let Of::Feature(id) = of
                    && self.model.doc.position(id).is_some_and(|at| at < self.model.marker())
                {
                    return Err(Failure::new(
                        "FUSION_ERROR",
                        "The stationary face is told only right before the unfold.",
                    )
                    .hint("`feature.timelineObject.rollTo(true)` goes there."));
                }
                self.face_obj(&u.still, &home).map_or(Value::Null, |face| self.put(face))
            }
            ("bendFaces", Sheet::Unfold(u)) => {
                let picked = u.bends.clone().unwrap_or_default();
                if let Of::Feature(id) = of
                    && !picked.is_empty()
                    && self.refold_of(id).is_none()
                {
                    return Err(needs_fusion("Reading which bends are unfolded, before they are refolded,"));
                }
                let (mut faces, mut on) = (Vec::new(), None);
                for r in &picked {
                    let Some(Obj::Face(site, f)) = self.face_obj(r, &home) else { continue };
                    // A feature tells both sides of each bend, whichever was picked.
                    let whole = bends(&site.brep).into_iter().find(|sides| sides.iter().flatten().any(|i| *i == f));
                    let whole = whole.filter(|_| !of.is_input()).map_or(vec![f], |sides| sides.concat());
                    whole.into_iter().for_each(|i| {
                        if !faces.contains(&i) {
                            faces.push(i)
                        }
                    });
                    on = Some(site);
                }
                let faces = on.iter().flat_map(|site| faces.iter().map(|&i| Obj::Face(site.clone(), i))).collect();
                self.put_all(faces)
            }
            _ => return Ok(None),
        }))
    }

    fn refold_of(&self, unfold: &str) -> Option<String> {
        let mine = |what: &What| matches!(what, What::Sheet(Sheet::Refold(r)) if r.unfold == unfold);
        self.model.doc.timeline.iter().find(|f| mine(&f.what)).map(|f| f.id.clone())
    }

    /// `BRepBody.getBendFaces`: whether it is sheet metal, and the inner and the outer side of every bend.
    pub(crate) fn bend_faces(&mut self, site: &Site) -> Got<Value> {
        if !self.is_sheet(&site.body)? {
            let none = [self.put_all(Vec::new()), self.put_all(Vec::new())];
            let [inner, outer] = none;
            return Ok(Value::List(vec![false.into(), inner, outer]));
        }
        let mut sides = [Vec::new(), Vec::new()];
        for bend in bends(&site.brep) {
            for (all, faces) in sides.iter_mut().zip(bend) {
                let [face] = faces[..] else {
                    return Err(needs_fusion("Listing the faces of a bend that a cut has divided"));
                };
                all.push(Obj::Face(site.clone(), face));
            }
        }
        let [inner, outer] = sides.map(|faces| self.put_all(faces));
        Ok(Value::List(vec![true.into(), inner, outer]))
    }

    /// Checks what an input says, and gives it to the document.
    pub(super) fn add_fold(&mut self, component: &str, refold: bool, args: &Args) -> Got<Value> {
        let wanted = "what createInput of the same collection made";
        let sheet = match self.obj(args, 0, wanted)? {
            Obj::SheetInput(input) => input.sheet.clone(),
            _ => None,
        };
        let sheet = match sheet {
            Some(Sheet::Unfold(u)) if !refold => {
                if u.bends.as_ref().is_some_and(Vec::is_empty) {
                    return Err(Failure::new("MODEL_ERROR", "The unfold has no bends yet.").hint(
                        "`const [, inner] = body.getBendFaces(); input.bendFaces = inner`, or `input.isUnfoldAllBends = \
                         true`.",
                    ));
                }
                Sheet::Unfold(u)
            }
            Some(Sheet::Refold(r)) if refold => Sheet::Refold(r),
            _ => return Err(args.wrong(0, wanted)),
        };
        let id = self.add_sheet(component, sheet)?;
        Ok(self.put(Obj::Feature(id)))
    }
}
