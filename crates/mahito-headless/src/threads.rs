//! Threads: the lists they are picked from, what tells which one is meant, and the thread of a tapped hole.

use mahito_model::doc::{End, Hole, Thread, Threaded, What};
use mahito_model::thread;
use mahito_script::{Class, Failure, Value};

use crate::brep::no_path;
use crate::{Args, Got, Obj, State, failure, needs_fusion};

/// Which thread is meant.
#[derive(Clone, Debug)]
pub(crate) enum Info {
    /// One that is being put together, and whether it is for a hole.
    Free(Thread, bool),
    /// That of a feature. Setting it changes the feature.
    Of(String),
}

impl State {
    fn thread_of(&self, id: &str) -> Got<(Thread, bool)> {
        match self.model.doc.feature(id).map(|f| &f.what) {
            Some(What::Hole(Hole { thread: Some(thread), .. })) => Ok((thread.clone(), true)),
            Some(What::Thread(t)) => Ok((t.thread.clone(), t.inside)),
            _ => Err(Failure::new("LOST_REFERENCE", "The thread is no longer in the design.")),
        }
    }

    /// The thread an argument tells, and whether it is for a hole.
    pub fn thread_arg(&self, args: &Args, i: usize) -> Got<(Thread, bool)> {
        let wanted = "a ThreadInfo, as adsk.fusion.ThreadInfo.create(...) makes";
        match self.obj(args, i, wanted)? {
            Obj::ThreadInfo(Info::Free(thread, inside)) => Ok((thread, inside)),
            Obj::ThreadInfo(Info::Of(id)) => {
                let (thread, inside) = self.thread_of(&id)?;
                Ok((Thread { reach: None, number: 0, ..thread }, inside))
            }
            _ => Err(args.wrong(i, wanted)),
        }
    }

    pub(crate) fn thread_static(&mut self, class: &Class, name: &str, args: &Args) -> Got<Option<Value>> {
        if name != "create" {
            return Ok(None);
        }
        if args.flag(0, false) {
            return Err(needs_fusion("A tapered thread"));
        }
        if class.name == "ThreadDataQuery" {
            return Ok(Some(self.put(Obj::ThreadQuery)));
        }
        self.new_thread(args, 1).map(Some)
    }

    /// A thread from the arguments (isInternal, type, designation, class, isRightHanded).
    pub(crate) fn new_thread(&mut self, args: &Args, at: usize) -> Got {
        let (thread, inside) = named(args, at)?;
        Ok(self.put(Obj::ThreadInfo(Info::Free(thread, inside))))
    }

    pub(crate) fn get_thread(&mut self, obj: &Obj, prop: &str) -> Got<Option<Value>> {
        let (id, holes) = match obj {
            Obj::ThreadQuery => {
                return Ok(Some(match prop {
                    "allThreadTypes" => texts(thread::TYPES),
                    "defaultMetricThreadType" => thread::METRIC.into(),
                    "defaultInchThreadType" => thread::INCH.into(),
                    "isTapered" => false.into(),
                    _ => return Ok(None),
                }));
            }
            Obj::ThreadInfo(info) => {
                let (thread, inside) = match info {
                    Info::Free(thread, inside) => (thread.clone(), *inside),
                    Info::Of(id) => self.thread_of(id)?,
                };
                let is = known(&thread, inside)?;
                return Ok(Some(match prop {
                    "threadType" => thread.of.into(),
                    "threadDesignation" => thread.designation.into(),
                    "threadClass" => thread.class.into(),
                    "isInternal" => inside.into(),
                    "isRightHanded" => (!thread.left).into(),
                    "isTapered" => false.into(),
                    "threadSize" => is.size.into(),
                    "threadPitch" => is.pitch.into(),
                    "threadAngle" => 60.0.into(),
                    "majorDiameter" => is.major.into(),
                    "minorDiameter" => is.minor.into(),
                    "pitchDiameter" => is.pitch_diameter.into(),
                    _ => return Ok(None),
                }));
            }
            Obj::Feature(id) => (id, false),
            Obj::HoleThread(id) => (id, true),
            _ => return Ok(None),
        };
        let thread = self.thread_of(id)?.0;
        let made = match prop {
            "isModeled" => return Ok(Some(false.into())),
            "isFullLength" => return Ok(Some(thread.reach.is_none().into())),
            "isRightHanded" => return Ok(Some((!thread.left).into())),
            "threadLength" | "threadOffset" => {
                let part = thread.reach.map(|r| if prop == "threadLength" { r.length } else { r.offset });
                return Ok(Some(part.map_or(Value::Null, |q| self.put(Obj::ModelParameter(q.name)))));
            }
            // A tapped hole's always tells the low end.
            "threadLocation" => {
                let what = self.model.doc.feature(id).map(|f| &f.what);
                let high = matches!(what, Some(What::Thread(Threaded { end: End::High, .. })));
                return Ok(Some(if high { 0.0 } else { 1.0 }.into()));
            }
            "threadInfo" => Obj::ThreadInfo(Info::Of(id.clone())),
            "hole" if holes => Obj::Feature(id.clone()),
            "hole" => return Ok(Some(Value::Null)),
            "faces" | "inputCylindricalFaces" => {
                let class = if prop == "faces" { "fusion.BRepFaces" } else { "core.ObjectCollection" };
                let faces = self.threaded_faces(id)?;
                return Ok(Some(self.fixed(class, faces)));
            }
            "name" if holes => return Ok(self.name_of(obj).map(Value::from)),
            "timelineObject" if holes => return Ok(Some(Value::Null)),
            "bodies" if holes => return self.get_feature(0, &Obj::Feature(id.clone()), prop),
            _ if holes => return self.get_common(id, prop),
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    fn threaded_faces(&mut self, id: &str) -> Got<Vec<Obj>> {
        let component = self.component_of(id);
        match self.model.doc.feature(id).map(|f| f.what.clone()) {
            Some(What::Thread(t)) => Ok(t.faces.iter().filter_map(|r| self.face_obj(r, &component)).collect()),
            _ => self.faces_of(id, |rest| rest.starts_with("wall:")),
        }
    }

    /// The threads of a component: those that are features, and those of its tapped holes.
    pub(crate) fn threads(&self, component: &str) -> Vec<Obj> {
        let all = self.model.doc.timeline.iter().take(self.model.marker());
        all.filter(|f| f.component == component)
            .filter_map(|f| match &f.what {
                What::Thread(_) => Some(Obj::Feature(f.id.clone())),
                What::Hole(h) if h.thread.is_some() => Some(Obj::HoleThread(f.id.clone())),
                _ => None,
            })
            .collect()
    }

    /// The name of a tapped hole's thread: `Hole1-Thread3`.
    pub(crate) fn hole_thread_name(&self, id: &str) -> Option<String> {
        let feature = self.model.doc.feature(id)?;
        let What::Hole(Hole { thread: Some(thread), .. }) = &feature.what else { return None };
        Some(format!("{}-Thread{}", feature.name, thread.number))
    }

    pub(crate) fn set_thread(&mut self, handle: u32, obj: &Obj, prop: &str, args: &Args) -> Got<bool> {
        let Obj::ThreadInfo(info) = obj else {
            let message = "The thread of a tapped hole goes by its hole: name, suppress or delete that.";
            return Err(Failure::new("MODEL_ERROR", message));
        };
        let (mut thread, mut inside) = match info {
            Info::Free(thread, inside) => (thread.clone(), *inside),
            Info::Of(id) => self.thread_of(id)?,
        };
        match prop {
            "threadType" => thread.of = args.text(0)?.to_owned(),
            "threadDesignation" => thread.designation = args.text(0)?.to_owned(),
            "threadClass" => thread.class = args.text(0)?.to_owned(),
            "isRightHanded" => thread.left = !args.flag(0, true),
            "isInternal" => inside = args.flag(0, true),
            _ => return Ok(false),
        }
        self.redefine(handle, info, thread, inside)?;
        Ok(true)
    }

    fn redefine(&mut self, handle: u32, info: &Info, thread: Thread, inside: bool) -> Got<()> {
        known(&thread, inside).map_err(|e| e.hint("`redefine` sets the type, designation and class at once."))?;
        let Info::Of(id) = info else {
            self.replace(handle, Obj::ThreadInfo(Info::Free(thread, inside)));
            return Ok(());
        };
        self.change_of(id, |doc| {
            match doc.feature_mut(id).map(|f| &mut f.what) {
                Some(What::Hole(h)) => h.thread = Some(thread),
                Some(What::Thread(t)) => (t.thread, t.inside) = (thread, inside),
                _ => {}
            }
            Ok(())
        })
    }

    pub(crate) fn call_thread(&mut self, handle: u32, obj: &Obj, name: &str, args: &Args) -> Got<Option<Value>> {
        Ok(Some(match (obj, name) {
            (Obj::ThreadQuery, "allSizes") => texts(thread::sizes(args.text(0)?)),
            (Obj::ThreadQuery, "allDesignations") => texts(thread::designations(args.text(0)?, args.text(1)?)),
            (Obj::ThreadQuery, "allClasses") => {
                texts(thread::classes(args.text(1)?, args.text(2)?, args.flag(0, true)).iter().copied())
            }
            (Obj::ThreadInfo(info), "redefine") => {
                if args.flag(0, false) {
                    return Err(needs_fusion("A tapered thread"));
                }
                let (mut thread, inside) = named(args, 1)?;
                if let Info::Of(id) = info {
                    let was = self.thread_of(id)?.0;
                    (thread.reach, thread.number) = (was.reach, was.number);
                }
                self.redefine(handle, info, thread, inside)?;
                true.into()
            }
            (Obj::HoleThread(_), "deleteMe") => return self.set_thread(handle, obj, name, args).map(|_| None),
            _ => return Ok(None),
        }))
    }

    /// The faces a new thread goes on.
    pub(crate) fn round_faces(
        &mut self,
        args: &Args,
        i: usize,
        component: &str,
    ) -> Got<Vec<mahito_model::doc::FaceRef>> {
        let wanted = "a cylindrical face, or an ObjectCollection of them";
        let mut out = Vec::new();
        for obj in self.objs(args, i, wanted)? {
            let Obj::Face(site, f) = obj else { return Err(args.wrong(i, wanted)) };
            if self.home(&site.body) != component {
                return Err(needs_fusion("A thread on a face of another component"));
            }
            let (site, f) = self.current_face(&site, f)?;
            if !matches!(site.brep.surface(f), mahito_kernel::Surface::Cylinder { .. }) {
                return Err(args.wrong(i, wanted));
            }
            let face = self.face_of(&site, f);
            if !out.contains(&face) {
                out.push(face);
            }
        }
        if out.is_empty() { Err(args.wrong(i, wanted)) } else { Ok(out) }
    }

    /// The faces a feature left that are still there, by how their labels go on after its name.
    pub(crate) fn faces_of(&mut self, feature: &str, which: impl Fn(&str) -> bool) -> Got<Vec<Obj>> {
        let component = self.component_of(feature);
        let bodies: Vec<String> =
            self.model.bodies().iter().filter(|b| b.component == component).map(|b| b.id.clone()).collect();
        let mut out = Vec::new();
        for id in bodies {
            let site = self.site(&no_path(), &id)?;
            for f in 0..site.brep.faces.len() {
                // Labels are `feature:rest`, with a `#copy` behind when a later one repeated them.
                let label = site.brep.label(f);
                let copied = |(_, copy): (&str, &str)| copy.split('.').next() == Some(feature) && which(copy);
                if label.split_once(':').is_some_and(|(of, rest)| of == feature && which(rest))
                    || label.rsplit_once('#').is_some_and(copied)
                {
                    out.push(Obj::Face(site.clone(), f));
                }
            }
        }
        Ok(out)
    }
}

/// The thread told by the arguments from one on, if there is such a one.
fn named(args: &Args, at: usize) -> Got<(Thread, bool)> {
    let [of, designation, class] = [args.text(at + 1)?, args.text(at + 2)?, args.text(at + 3)?].map(str::to_owned);
    let (thread, inside) = (
        Thread { of, designation, class, left: !args.flag(at + 4, true), number: 0, reach: None },
        args.flag(at, true),
    );
    known(&thread, inside)?;
    Ok((thread, inside))
}

fn known(t: &Thread, inside: bool) -> Got<thread::Measures> {
    thread::measures(&t.of, &t.designation, &t.class, inside).map_err(failure)
}

fn texts<T: Into<String>>(list: impl IntoIterator<Item = T>) -> Value {
    Value::List(list.into_iter().map(|t| t.into().into()).collect())
}
