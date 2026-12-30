//! A small stand-in for Fusion's `adsk` package: enough of its shape, and of its odd ways with
//! commands, events and undo, to run the add-in without Fusion.
//!
//! What it does is in this file and in [`WORLD`]. Its classes are Python's all the same, with
//! functions and properties as SWIG makes them, because those are what the add-in reads the API from.

use std::collections::{HashMap, VecDeque};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, PoisonError};

use pyo3::IntoPyObjectExt;
use pyo3::exceptions::{PyRuntimeError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyCFunction, PyDict, PyList, PyModule, PyTuple, PyType};

type Object<'py> = Bound<'py, PyAny>;
type Args<'a, 'py> = &'a Bound<'py, PyTuple>;

/// The features of a document: the name of each, and whether Fusion warns about it.
pub type Features = Vec<(String, bool)>;

#[derive(Default)]
pub struct Document {
    pub open: bool,
    pub features: Features,
    pub units: i64,
    past: Vec<Features>,
    future: Vec<Features>,
}

#[derive(Default)]
pub struct World {
    /// Every document there was. An object of the API's stands for one by its place here.
    pub documents: Vec<Document>,
    pub active: Option<usize>,
    pub active_command: String,
    /// A dialog is open, and the event loop does not turn.
    pub stuck: bool,
    /// What Fusion told the person about commands that failed.
    pub notes: Vec<String>,
    /// The features there were each time a picture was taken.
    pub seen: Vec<Features>,
    queue: VecDeque<String>,
    events: HashMap<String, Py<PyAny>>,
    pub definitions: HashMap<String, Py<PyAny>>,
}

static WORLD: Mutex<Option<World>> = Mutex::new(None);

/// The world for a moment. Python must not be called while it is held.
pub fn with<T>(work: impl FnOnce(&mut World) -> T) -> T {
    let mut world: MutexGuard<'_, Option<World>> = WORLD.lock().unwrap_or_else(PoisonError::into_inner);
    work(world.get_or_insert_default())
}

impl World {
    /// The places of the documents that are open, in order.
    pub fn open(&self) -> Vec<usize> {
        (0..self.documents.len()).filter(|at| self.documents[*at].open).collect()
    }

    pub fn add(&mut self) -> usize {
        self.documents.push(Document { open: true, ..Document::default() });
        self.active = Some(self.documents.len() - 1);
        self.documents.len() - 1
    }

    pub fn close(&mut self, at: usize) {
        self.documents[at].open = false;
        self.active = self.open().last().copied();
    }
}

/// A Fusion that was just started, with one empty document.
pub fn restart(_: Python<'_>) {
    let old = with(|world| {
        let old = std::mem::take(world);
        world.active_command = "SelectCommand".to_owned();
        world.add();
        old
    });
    drop(old); // which lets go of Python objects, and so not while the world is held
}

/// What Fusion's event loop does on the main thread.
pub fn pump(py: Python<'_>) {
    while let Some(name) = with(|world| if world.stuck { None } else { world.queue.pop_front() }) {
        let event = with(|world| world.events.get(&name).map(|event| event.clone_ref(py)));
        if let Some(event) = event {
            fire(event.bind(py), py.None().bind(py)).expect("an event handler must not raise");
        }
    }
}

fn fire(event: &Object<'_>, args: &Object<'_>) -> PyResult<()> {
    for handler in event.getattr("_handlers")?.extract::<Vec<Py<PyAny>>>()? {
        handler.call_method1(event.py(), "notify", (args,))?;
    }
    Ok(())
}

// --- making classes ----------------------------------------------------------------------------

/// A Python function: `takes` is what stands between its parentheses, with what it returns.
fn function<'py>(
    py: Python<'py>,
    name: &str,
    takes: &str,
    doc: &str,
    work: impl Fn(Args<'_, '_>) -> PyResult<Py<PyAny>> + Send + Sync + 'static,
) -> Object<'py> {
    let (params, returns) = takes.split_once(" -> ").unwrap_or((takes, "None"));
    let names = params.split(", ").map(|param| param.split(':').next().unwrap_or_default());
    let names = names.collect::<Vec<_>>().join(", ");
    let scope = PyDict::new(py);
    let inside = PyCFunction::new_closure(py, None, None, move |args, _| work(args)).unwrap();
    scope.set_item("_work", inside).unwrap();
    let code = format!("def made({params}) -> {returns}:\n {doc:?}\n return _work({names})");
    py.run(&CString::new(code).unwrap(), Some(&scope), None).unwrap();
    let made = scope.get_item("made").unwrap().unwrap();
    made.setattr("__name__", name).unwrap();
    made
}

fn give<'py, T: IntoPyObjectExt<'py>>(py: Python<'py>, value: T) -> PyResult<Py<PyAny>> {
    value.into_py_any(py)
}

/// What an object stands for: a document's place, and that of something in it.
fn at(args: Args<'_, '_>) -> (usize, usize) {
    args.get_item(0).and_then(|me| me.getattr("_at")?.extract()).expect("an object of the stand-in's")
}

/// An object of a class of the API, such as `core.Document`.
fn object(py: Python<'_>, class: &str, at: (usize, usize)) -> PyResult<Py<PyAny>> {
    let (module, name) = class.split_once('.').expect("a class with its module");
    let made = py.import(format!("adsk.{module}"))?.getattr(name)?.call0()?;
    made.setattr("_at", at)?;
    Ok(made.unbind())
}

fn no(why: &str) -> PyErr {
    PyRuntimeError::new_err(format!("3 : {why}"))
}

struct Class<'py> {
    module: Bound<'py, PyModule>,
    name: &'static str,
    base: Object<'py>,
    members: Bound<'py, PyDict>,
}

impl<'py> Class<'py> {
    fn new(module: &Bound<'py, PyModule>, name: &'static str, base: &str) -> Class<'py> {
        let py = module.py();
        let base = match base.split_once('.') {
            Some((from, base)) => py.import(format!("adsk.{from}")).unwrap().getattr(base).unwrap(),
            None => py.get_type::<PyAny>().into_any(),
        };
        let members = PyDict::new(py);
        members.set_item("__module__", module.name().unwrap()).unwrap();
        Class { module: module.clone(), name, base, members }
    }

    fn set(self, name: &str, value: impl IntoPyObjectExt<'py>) -> Self {
        self.members.set_item(name, value.into_bound_py_any(self.module.py()).unwrap()).unwrap();
        self
    }

    fn method(
        self,
        name: &str,
        takes: &str,
        doc: &str,
        work: impl Fn(Args<'_, '_>) -> PyResult<Py<PyAny>> + Send + Sync + 'static,
    ) -> Self {
        let made = function(self.module.py(), name, takes, doc, work);
        self.set(name, made)
    }

    fn fixed(
        self,
        name: &str,
        takes: &str,
        doc: &str,
        work: impl Fn(Args<'_, '_>) -> PyResult<Py<PyAny>> + Send + Sync + 'static,
    ) -> Self {
        let py = self.module.py();
        let made = function(py, name, takes, doc, work);
        let made = py.import("builtins").unwrap().getattr("staticmethod").unwrap().call1((made,)).unwrap();
        self.set(name, made)
    }

    fn get(
        self,
        name: &str,
        kind: &str,
        get: impl Fn(Args<'_, '_>) -> PyResult<Py<PyAny>> + Send + Sync + 'static,
    ) -> Self {
        self.property(name, kind, get, None::<fn(Args<'_, '_>) -> PyResult<Py<PyAny>>>)
    }

    fn property(
        self,
        name: &str,
        kind: &str,
        get: impl Fn(Args<'_, '_>) -> PyResult<Py<PyAny>> + Send + Sync + 'static,
        set: Option<impl Fn(Args<'_, '_>) -> PyResult<Py<PyAny>> + Send + Sync + 'static>,
    ) -> Self {
        let py = self.module.py();
        let get = function(py, name, &format!("self -> {kind}"), "", get);
        let set = set.map(|set| function(py, name, "self, value", "", set));
        let made = py.import("builtins").unwrap().getattr("property").unwrap().call1((get, set)).unwrap();
        self.set(name, made)
    }

    /// One of Fusion's collections.
    fn holds(
        self,
        count: impl Fn((usize, usize)) -> usize + Send + Sync + Copy + 'static,
        item: impl Fn(Python<'_>, (usize, usize), usize) -> PyResult<Py<PyAny>> + Send + Sync + Copy + 'static,
    ) -> Self {
        self.get("count", "int", move |args| give(args.py(), count(at(args))))
            .method("item", "self, index: int", "", move |args| item(args.py(), at(args), args.get_item(1)?.extract()?))
            .method("itemByName", "self, name: str", "", move |args| {
                let py = args.py();
                for i in 0..count(at(args)) {
                    let found = item(py, at(args), i)?;
                    if found.getattr(py, "name")?.bind(py).eq(args.get_item(1)?)? {
                        return Ok(found);
                    }
                }
                Ok(py.None())
            })
    }

    fn done(self) {
        let py = self.module.py();
        let bases = PyTuple::new(py, [self.base]).unwrap();
        let made = py.get_type::<PyType>().call1((self.name, bases, self.members)).unwrap();
        self.module.add(self.name, made).unwrap();
    }
}

// --- the classes -------------------------------------------------------------------------------

/// Puts the package where `import adsk` finds it.
pub fn install(py: Python<'_>) {
    let known = py.import("sys").unwrap().getattr("modules").unwrap();
    let package = PyModule::new(py, "adsk").unwrap();
    package.add("__path__", PyList::empty(py)).unwrap();
    package.add("doEvents", function(py, "doEvents", "", "", |args| Ok(args.py().None()))).unwrap();
    known.set_item("adsk", &package).unwrap();
    for (name, fill) in [("core", core as fn(&Bound<'_, PyModule>)), ("fusion", fusion)] {
        let module = PyModule::new(py, &format!("adsk.{name}")).unwrap();
        known.set_item(format!("adsk.{name}"), &module).unwrap();
        package.add(name, &module).unwrap();
        fill(&module);
    }
}

fn core(core: &Bound<'_, PyModule>) {
    let nothing = |args: Args<'_, '_>| Ok(args.py().None());
    Class::new(core, "Base", "")
        .fixed("classType", "", "", |args| give(args.py(), "adsk::core::Base"))
        .get("objectType", "str", |args| {
            let class = args.get_item(0)?.get_type();
            let module: String = class.getattr("__module__")?.extract()?;
            give(args.py(), format!("{}::{}", module.replace('.', "::"), class.name()?))
        })
        .get("isValid", "bool", |args| give(args.py(), true))
        // Fusion makes a new object each time it is asked for one.
        .method("__eq__", "self, other", "", |args| {
            let (me, other) = (args.get_item(0)?, args.get_item(1)?);
            let same = me.get_type().is(other.get_type())
                && me.getattr("_at").and_then(|at| at.eq(other.getattr("_at")?)).unwrap_or(me.is(&other));
            give(args.py(), same)
        })
        .method("__hash__", "self", "", |args| give(args.py(), 0))
        .done();

    let place = |args: Args<'_, '_>, i: usize| args.get_item(0)?.getattr("_xyz")?.get_item(i).map(Bound::unbind);
    Class::new(core, "Point3D", "core.Base")
        .fixed("create", "x: float, y: float, z: float -> 'Point3D'", "Creates a point.", |args| {
            let made = object(args.py(), "core.Point3D", (0, 0))?;
            made.setattr(args.py(), "_xyz", args.extract::<(f64, f64, f64)>()?)?;
            Ok(made)
        })
        .get("x", "float", move |args| place(args, 0))
        .get("y", "float", move |args| place(args, 1))
        .get("z", "float", move |args| place(args, 2))
        .done();

    // Events and commands.
    for name in ["CustomEventHandler", "CommandCreatedEventHandler", "CommandEventHandler"] {
        Class::new(core, name, "").done();
    }
    Class::new(core, "Event", "core.Base")
        .method("add", "self, handler", "", |args| {
            args.get_item(0)?.getattr("_handlers")?.call_method1("append", (args.get_item(1)?,))?;
            give(args.py(), true)
        })
        .done();
    let own = |args: Args<'_, '_>, name: &str| args.get_item(0)?.getattr(name).map(Bound::unbind);
    Class::new(core, "Command", "core.Base").get("execute", "'Event'", move |args| own(args, "_event")).done();
    Class::new(core, "CommandDefinition", "core.Base")
        .get("commandCreated", "'Event'", move |args| own(args, "_event"))
        .method("deleteMe", "self", "", move |args| {
            let id: String = own(args, "_id")?.extract(args.py())?;
            let gone = with(|world| world.definitions.remove(&id));
            give(args.py(), gone.is_some())
        })
        .done();
    Class::new(core, "CommandDefinitions", "core.Base")
        .method("itemById", "self, id: str", "", |args| {
            let (py, id) = (args.py(), args.get_item(1)?.extract::<String>()?);
            give(py, with(|world| world.definitions.get(&id).map(|found| found.clone_ref(py))))
        })
        .method("addButtonDefinition", "self, id: str, name: str, tooltip: str", "", |args| {
            let (py, id) = (args.py(), args.get_item(1)?.extract::<String>()?);
            let made = with_event(py, "core.CommandDefinition")?;
            made.setattr(py, "_id", &id)?;
            let old = with(|world| world.definitions.insert(id, made.clone_ref(py)));
            assert!(old.is_none(), "Fusion takes no second definition of the same name");
            Ok(made)
        })
        .done();
    Class::new(core, "UserInterface", "core.Base")
        .get("activeCommand", "str", |args| give(args.py(), with(|world| world.active_command.clone())))
        .get("commandDefinitions", "'CommandDefinitions'", |args| object(args.py(), "core.CommandDefinitions", (0, 0)))
        .method("messageBox", "self, text: str", "", |_| panic!("a message box would block Fusion"))
        .done();

    // Documents.
    Class::new(core, "DocumentTypes", "").set("FusionDesignDocumentType", 0).done();
    Class::new(core, "Document", "core.Base")
        .get("name", "str", |args| give(args.py(), "Untitled"))
        .get("isSaved", "bool", |args| give(args.py(), false))
        .get("isModified", "bool", |args| give(args.py(), false))
        .get("isValid", "bool", |args| give(args.py(), with(|world| world.documents[at(args).0].open)))
        .get("isActive", "bool", |args| give(args.py(), with(|world| world.active == Some(at(args).0))))
        .get("products", "'Products'", |args| object(args.py(), "core.Products", at(args)))
        .method("activate", "self", "", |args| {
            with(|world| world.active = Some(at(args).0));
            Ok(args.py().None())
        })
        .method("close", "self, saveChanges: bool", "", |args| {
            with(|world| world.close(at(args).0));
            Ok(args.py().None())
        })
        .done();
    Class::new(core, "FusionDocument", "core.Document").done();
    Class::new(core, "Products", "core.Base")
        .method("itemByProductType", "self, productType: str", "", |args| {
            if args.get_item(1)?.extract::<String>()? != "DesignProductType" {
                return Err(no("object does not exist"));
            }
            object(args.py(), "fusion.Design", at(args))
        })
        .done();
    Class::new(core, "Documents", "core.Base")
        .holds(
            |_| with(|world| world.open().len()),
            |py, _, i| object(py, "core.FusionDocument", (with(|world| world.open()[i]), 0)),
        )
        .method("add", "self, documentType: int -> 'Document'", "", |args| {
            object(args.py(), "core.FusionDocument", (with(World::add), 0))
        })
        .done();

    // Pictures and files.
    Class::new(core, "Viewport", "core.Base")
        .method("refresh", "self", "", nothing)
        .method("saveAsImageFile", "self, filename: str, width: int, height: int -> bool", "", |args| {
            with(|world| {
                let features = world.active.map(|at| world.documents[at].features.clone());
                world.seen.push(features.unwrap_or_default());
            });
            std::fs::write(args.get_item(1)?.extract::<String>()?, b"\x89PNG fake")?;
            give(args.py(), true)
        })
        .property("camera", "'Camera'", |args| object(args.py(), "core.Camera", (0, 0)), Some(nothing))
        .done();
    Class::new(core, "Camera", "core.Base")
        .property("isSmoothTransition", "bool", |args| give(args.py(), true), Some(nothing))
        .property("isFitView", "bool", |args| give(args.py(), true), Some(nothing))
        .property("viewOrientation", "int", |args| give(args.py(), 0), Some(nothing))
        .done();
    Class::new(core, "ViewOrientations", "").set("TopViewOrientation", 3).set("IsoTopRightViewOrientation", 7).done();
    Class::new(core, "ImportManager", "core.Base")
        .method("createFusionArchiveImportOptions", "self, filename: str -> str", "", |args| {
            args.get_item(1).map(Bound::unbind)
        })
        .method("importToNewDocument", "self, importOptions -> 'Document'", "", |args| {
            assert!(std::path::Path::new(&args.get_item(1)?.extract::<String>()?).is_file());
            object(args.py(), "core.FusionDocument", (with(World::add), 0))
        })
        .done();
    Class::new(core, "HttpRequest", "core.Base")
        .fixed("create", "url: str, method: int", "", |_| panic!("a script must not get here"))
        .done();

    Class::new(core, "Application", "core.Base")
        .fixed("get", " -> 'Application'", "", |args| object(args.py(), "core.Application", (0, 0)))
        .get("version", "str", |args| give(args.py(), "9.9.9"))
        .get("userInterface", "'UserInterface'", |args| object(args.py(), "core.UserInterface", (0, 0)))
        .get("activeViewport", "'Viewport'", |args| object(args.py(), "core.Viewport", (0, 0)))
        .get("importManager", "'ImportManager'", |args| object(args.py(), "core.ImportManager", (0, 0)))
        .get("documents", "'Documents'", |args| object(args.py(), "core.Documents", (0, 0)))
        .get("activeDocument", "'Document'", |args| match with(|world| world.active) {
            Some(at) => object(args.py(), "core.FusionDocument", (at, 0)),
            None => Ok(args.py().None()),
        })
        .method("registerCustomEvent", "self, id: str", "", |args| {
            let (py, id) = (args.py(), args.get_item(1)?.extract::<String>()?);
            let event = new_event(py)?;
            let old = with(|world| world.events.insert(id, event.clone_ref(py)));
            assert!(old.is_none(), "Fusion takes no second event of the same name");
            Ok(event)
        })
        .method("unregisterCustomEvent", "self, id: str", "", |args| {
            let id: String = args.get_item(1)?.extract()?;
            match with(|world| world.events.remove(&id)) {
                Some(_) => give(args.py(), true),
                None => Err(no("InternalValidationError : event")),
            }
        })
        .method("fireCustomEvent", "self, id: str, info: str -> bool", "", |args| {
            let id: String = args.get_item(1)?.extract()?;
            with(|world| world.queue.push_back(id));
            give(args.py(), true)
        })
        .method("executeTextCommand", "self, command: str -> str", "", |args| {
            let command: String = args.get_item(1)?.extract()?;
            start(args.py(), command.trim_start_matches("Commands.Start "))?;
            give(args.py(), "")
        })
        .done();
}

fn new_event(py: Python<'_>) -> PyResult<Py<PyAny>> {
    let event = object(py, "core.Event", (0, 0))?;
    event.setattr(py, "_handlers", PyList::empty(py))?;
    Ok(event)
}

fn with_event(py: Python<'_>, class: &str) -> PyResult<Py<PyAny>> {
    let made = object(py, class, (0, 0))?;
    made.setattr(py, "_event", new_event(py)?)?;
    Ok(made)
}

/// Runs a command to its end.
fn start(py: Python<'_>, name: &str) -> PyResult<()> {
    let document = with(|world| world.active).ok_or_else(|| no("no document"))?;
    if name == "UndoCommand" || name == "RedoCommand" {
        let moved = with(|world| {
            let Document { features, past, future, .. } = &mut world.documents[document];
            let (take, give) = if name == "UndoCommand" { (past, future) } else { (future, past) };
            take.pop().map(|other| give.push(std::mem::replace(features, other)))
        });
        return moved.ok_or_else(|| no("the command is not enabled"));
    }
    let features = || with(|world| world.documents[document].features.clone());
    let (definition, before) = (with(|world| world.definitions.get(name).map(|found| found.clone_ref(py))), features());
    let definition = definition.ok_or_else(|| no("there is no such command"))?;
    let args = |command: Option<&Py<PyAny>>| {
        let args = py.import("types")?.getattr("SimpleNamespace")?.call0()?;
        args.setattr("command", command)?;
        args.setattr("executeFailed", false)?;
        args.setattr("executeFailedMessage", "")?;
        PyResult::Ok(args)
    };
    let command = with_event(py, "core.Command")?;
    fire(definition.getattr(py, "commandCreated")?.bind(py), &args(Some(&command))?)?;
    let args = args(None)?;
    fire(command.getattr(py, "execute")?.bind(py), &args)?;
    if args.getattr("executeFailed")?.is_truthy()? {
        let why: String = args.getattr("executeFailedMessage")?.extract()?;
        with(|world| {
            world.documents[document].features = before;
            world.notes.push(why.clone());
        });
        return Err(no(&why));
    }
    if features() != before {
        with(|world| {
            world.documents[document].past.push(before);
            world.documents[document].future.clear();
        });
    }
    Ok(())
}

fn fusion(fusion: &Bound<'_, PyModule>) {
    let py = fusion.py();
    fusion.add("os", py.import("os").unwrap()).unwrap(); // as Autodesk's have what they import
    Class::new(fusion, "DistanceUnits", "").set("MillimeterDistanceUnits", 0).set("InchDistanceUnits", 3).done();

    // A feature that an undo took away is an object that raises.
    fn feature<T>(args: Args<'_, '_>, work: impl FnOnce(&mut (String, bool)) -> T) -> PyResult<T> {
        let (document, i) = at(args);
        with(|world| world.documents[document].features.get_mut(i).map(work)).ok_or_else(|| no("object is invalid"))
    }
    Class::new(fusion, "Sketch", "core.Base")
        .property(
            "name",
            "str",
            |args| give(args.py(), feature(args, |found| found.0.clone())?),
            Some(|args: Args<'_, '_>| {
                let name: String = args.get_item(1)?.extract()?;
                if name.is_empty() {
                    return Err(no("a name cannot be empty"));
                }
                feature(args, |found| found.0 = name)?;
                Ok(args.py().None())
            }),
        )
        .get("healthState", "int", |args| give(args.py(), i32::from(feature(args, |found| found.1)?)))
        .get("errorOrWarningMessage", "str", |args| {
            give(args.py(), if feature(args, |found| found.1)? { "the profile is open" } else { "" })
        })
        .method("importSVG", "self, fullFilename: str, x: float -> bool", "Imports a file.", |args| {
            give(args.py(), std::path::Path::new(&args.get_item(1)?.extract::<String>()?).exists())
        })
        .done();
    Class::new(fusion, "Sketches", "core.Base")
        .holds(
            |(document, _)| with(|world| world.documents[document].features.len()),
            |py, (document, _), i| object(py, "fusion.Sketch", (document, i)),
        )
        .method(
            "add",
            "self, *args -> 'Sketch'",
            "Creates a sketch.\nplanarEntity : The plane to draw on.\n\
             occurrenceForCreation : Where it is made.\nReturns the new sketch.",
            |args| {
                let Ok(plane) = args.get_item(1).and_then(|plane| plane.extract::<String>()) else {
                    return Err(PyTypeError::new_err("in method 'Sketches_add', argument 2 of type 'Base'"));
                };
                let document = at(args).0;
                let i = with(|world| {
                    let features = &mut world.documents[document].features;
                    features.push((format!("Sketch{}", features.len() + 1), plane == "warn"));
                    features.len() - 1
                });
                object(args.py(), "fusion.Sketch", (document, i))
            },
        )
        .done();
    // What Fusion returns where it has no collection: no `classType`, only a length and an index.
    Class::new(fusion, "JointVector", "")
        .method("__len__", "self", "", |args| give(args.py(), 2))
        .method("__getitem__", "self, index", "", |args| match args.get_item(1)?.extract::<usize>()? {
            i @ 0..2 => give(args.py(), i + 1),
            _ => Err(pyo3::exceptions::PyIndexError::new_err("index")),
        })
        .done();
    Class::new(fusion, "Component", "core.Base")
        .get("name", "str", |args| give(args.py(), "(Unsaved)"))
        .get("sketches", "'Sketches'", |args| object(args.py(), "fusion.Sketches", at(args)))
        .get("allJoints", "'JointVector'", |args| object(args.py(), "fusion.JointVector", (0, 0)))
        .done();
    Class::new(fusion, "Components", "core.Base")
        .holds(|_| 1, |py, (document, _), _| object(py, "fusion.Component", (document, 0)))
        .done();
    Class::new(fusion, "ExportOptions", "core.Base")
        .get("filename", "str", |args| args.get_item(0)?.getattr("_file").map(Bound::unbind))
        .done();
    Class::new(fusion, "ExportManager", "core.Base")
        .method(
            "createFusionArchiveExportOptions",
            "self, *args -> 'ExportOptions'",
            "Creates the options of an archive.\nfilename : The file to write.\ngeometry : What to write.",
            |args| {
                let made = object(args.py(), "fusion.ExportOptions", (0, 0))?;
                made.setattr(args.py(), "_file", args.get_item(1)?)?;
                Ok(made)
            },
        )
        .method("execute", "self, exportOptions: 'ExportOptions' -> bool", "", |args| {
            std::fs::write(args.get_item(1)?.getattr("filename")?.extract::<String>()?, "archive")?;
            give(args.py(), true)
        })
        .done();
    Class::new(fusion, "FusionUnitsManager", "core.Base")
        .property(
            "distanceDisplayUnits",
            "int",
            |args| give(args.py(), with(|world| world.documents[at(args).0].units)),
            Some(|args: Args<'_, '_>| {
                let units = args.get_item(1)?.extract()?;
                with(|world| world.documents[at(args).0].units = units);
                Ok(args.py().None())
            }),
        )
        .done();
    Class::new(fusion, "Design", "core.Base")
        .get("designType", "int", |args| give(args.py(), 1))
        .get("rootComponent", "'Component'", |args| object(args.py(), "fusion.Component", at(args)))
        .get("exportManager", "'ExportManager'", |args| object(args.py(), "fusion.ExportManager", (0, 0)))
        .get("fusionUnitsManager", "'FusionUnitsManager'", |args| {
            object(args.py(), "fusion.FusionUnitsManager", at(args))
        })
        .get("allComponents", "'Components'", |args| object(args.py(), "fusion.Components", at(args)))
        .get("timeline", "'Sketches'", |args| object(args.py(), "fusion.Sketches", at(args)))
        .done();
    // SWIG adds this one afterwards, as a lambda.
    let cast = function(py, "<lambda>", "arg", "", |args| {
        let given = args.get_item(0)?;
        let design = args.py().import("adsk.fusion")?.getattr("Design")?;
        Ok(if given.is_instance(&design)? { given.unbind() } else { args.py().None() })
    });
    fusion.getattr("Design").unwrap().setattr("cast", cast).unwrap();
}
