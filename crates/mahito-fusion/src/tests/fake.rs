//! A small stand-in for Fusion's `adsk` package: enough of its shape, and of its odd ways with
//! commands, events and undo, to run the add-in without Fusion.
//!
//! What it does is in this file and in [`WORLD`]. Its classes are Python's all the same, with
//! functions and properties as SWIG makes them, because those are what the add-in reads the API from.

use std::collections::{BTreeMap, HashMap, VecDeque};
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
/// What was switched on or off on the screen, such as `lid:1 isLightBulbOn`.
pub type Switches = BTreeMap<String, bool>;

/// What a command that fails puts back, and an undo too.
type Design = (Features, Option<Cam>);

/// The attributes of a document: the value of each, by its group and its name.
type Attributes = BTreeMap<(String, String), String>;

#[derive(Default)]
pub struct Document {
    pub open: bool,
    /// They stay as they are when a step is undone.
    pub attributes: Attributes,
    /// How often its attributes were written, which is all that marks it as changed here.
    pub writes: usize,
    pub read_only: bool,
    pub features: Features,
    /// There is none until the Manufacture workspace was opened.
    pub cam: Option<Cam>,
    pub units: i64,
    pub switches: Switches,
    /// How often the lid is placed, besides the first time.
    pub more_lids: usize,
    /// The bodies that overlap, such as `block` and `lid:1/plate`, and by how much, if Fusion can tell.
    pub overlaps: Vec<([&'static str; 2], Option<f64>)>,
    past: Vec<Design>,
    future: Vec<Design>,
}

/// The manufacturing data of a document.
#[derive(Clone, Default, PartialEq)]
pub struct Cam {
    pub setups: Vec<String>,
    pub operations: Vec<Operation>,
    pub programs: Vec<String>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Operation {
    pub name: String,
    setup: usize,
    /// What computing its toolpath will come to, if that is an error.
    pub error: &'static str,
    /// Whether it has a toolpath, and whether that fits the design as it is now.
    pub toolpath: Option<bool>,
    pub suppressed: bool,
    /// How often the event loop has to turn before its toolpath is there.
    pub takes: usize,
    /// How many of those turns are left. It has none while it does not compute.
    left: usize,
}

impl Cam {
    pub fn add_setup(&mut self, name: &str) -> usize {
        self.setups.push(free(name, |name| self.setups.contains(name), |n| format!("{name}{n}"), 1));
        self.setups.len() - 1
    }

    pub fn add_operation(&mut self, setup: usize, name: &str) -> &mut Operation {
        let name = free(name, |name| self.has(name), |n| format!("{name} ({n})"), 2);
        self.operations.push(Operation { name, setup, takes: 3, ..Operation::default() });
        self.operations.last_mut().unwrap()
    }

    fn has(&self, name: &str) -> bool {
        self.operations.iter().any(|operation| operation.name == name)
    }

    /// The operations of a setup, or all of them.
    fn within(&self, setup: Option<usize>) -> Vec<usize> {
        (0..self.operations.len()).filter(|at| setup.is_none_or(|setup| self.operations[*at].setup == setup)).collect()
    }
}

/// The name something gets in the end: Fusion gives no two setups of a document the same, and no
/// two operations.
fn free(name: &str, taken: impl Fn(&String) -> bool, other: impl Fn(usize) -> String, first: usize) -> String {
    std::iter::once(name.to_owned()).chain((first..).map(other)).find(|name| !taken(name)).unwrap()
}

#[derive(Default)]
pub struct World {
    /// Every document there was. An object of the API's stands for one by its place here.
    pub documents: Vec<Document>,
    pub active: Option<usize>,
    pub active_command: String,
    /// The id of the workspace that is open.
    pub workspace: String,
    /// A dialog is open, and the event loop does not turn.
    pub stuck: bool,
    /// What Fusion told the person about commands that failed.
    pub notes: Vec<String>,
    /// The features there were each time a picture was taken.
    pub seen: Vec<Features>,
    /// What is selected, of any document.
    pub selected: Vec<Py<PyAny>>,
    /// The operations whose toolpaths were in each picture.
    pub toolpaths: Vec<Vec<String>>,
    /// A design of another make than the stand-in's own, for the first document.
    pub design: Option<Py<PyAny>>,
    /// The side the camera looks from.
    pub camera: i64,
    /// Taking a picture raises.
    pub blind: bool,
    /// What an archive keeps of the document it was made of, by its file.
    archives: HashMap<String, Attributes>,
    /// And the bodies that could be seen then.
    pub shown: Vec<Vec<&'static str>>,
    pub queue: VecDeque<String>,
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

    /// Opens a document again as it was saved. If it is still open, this one is a copy of it.
    pub fn open_again(&mut self, at: usize) -> usize {
        let attributes = self.documents[at].attributes.clone();
        let opened = self.add();
        self.documents[opened].attributes = attributes;
        opened
    }
}

/// A Fusion that was just started, with one empty document.
pub fn restart(_: Python<'_>) {
    let old = with(|world| {
        let old = std::mem::take(world);
        world.active_command = "SelectCommand".to_owned();
        world.workspace = "FusionSolidEnvironment".to_owned();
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

/// What `adsk.doEvents` lets go on: the toolpaths, one after the other.
pub fn compute() {
    with(|world| {
        let operations = world.documents.iter_mut().filter_map(|document| document.cam.as_mut());
        if let Some(next) = operations.flat_map(|cam| &mut cam.operations).find(|operation| operation.left > 0) {
            next.left -= 1;
            if next.left == 0 {
                next.toolpath = next.error.is_empty().then_some(true);
            }
        }
    });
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

    /// A property that is only kept, for something else to look at.
    fn keeps(self, name: &'static str) -> Self {
        let own = move |args: Args<'_, '_>| args.get_item(0)?.getattr(format!("_{name}")).map(Bound::unbind);
        let set = move |args: Args<'_, '_>| {
            args.get_item(0)?.setattr(format!("_{name}"), args.get_item(1)?)?;
            Ok(args.py().None())
        };
        self.property(name, "object", own, Some(set))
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
    let events = function(py, "doEvents", "", "", |args| {
        compute();
        Ok(args.py().None())
    });
    package.add("doEvents", events).unwrap();
    known.set_item("adsk", &package).unwrap();
    for (name, fill) in [("core", core as fn(&Bound<'_, PyModule>)), ("fusion", fusion), ("cam", cam)] {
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
        .get("workspaces", "'Workspaces'", |args| object(args.py(), "core.Workspaces", (0, 0)))
        .get("activeWorkspace", "'Workspace'", |args| workspace(args.py(), &with(|world| world.workspace.clone())))
        .get("activeSelections", "'Selections'", |args| object(args.py(), "core.Selections", (0, 0)))
        .method("messageBox", "self, text: str", "", |_| panic!("a message box would block Fusion"))
        .done();

    Class::new(core, "Selections", "core.Base")
        .holds(|_| with(|world| world.selected.len()), |py, _, i| object(py, "core.Selection", (i, 0)))
        .method("add", "self, entity: 'Base' -> bool", "", |args| {
            let entity = args.get_item(1)?.unbind();
            with(|world| world.selected.push(entity));
            give(args.py(), true)
        })
        .method("clear", "self -> bool", "", |args| {
            let old = with(|world| std::mem::take(&mut world.selected));
            drop(old);
            give(args.py(), true)
        })
        .done();
    Class::new(core, "Selection", "core.Base")
        .get("entity", "'Base'", |args| Ok(with(|world| world.selected[at(args).0].clone_ref(args.py()))))
        .done();
    Class::new(core, "Workspaces", "core.Base")
        .method("itemById", "self, id: str", "", |args| workspace(args.py(), &args.get_item(1)?.extract::<String>()?))
        .done();
    Class::new(core, "Workspace", "core.Base")
        .get("id", "str", move |args| own(args, "_id"))
        .method("activate", "self", "", move |args| {
            let id: String = own(args, "_id")?.extract(args.py())?;
            with(|world| {
                if let (MANUFACTURE, Some(at)) = (id.as_str(), world.active) {
                    world.documents[at].cam.get_or_insert_default();
                }
                world.workspace = id;
            });
            give(args.py(), true)
        })
        .done();
    Class::new(core, "ObjectCollection", "core.Base")
        .fixed("create", " -> 'ObjectCollection'", "", |args| collected(args.py(), Vec::new()))
        .get("count", "int", move |args| give(args.py(), own(args, "_items")?.bind(args.py()).len()?))
        .method("item", "self, index: int", "", move |args| {
            own(args, "_items")?.call_method1(args.py(), "__getitem__", (args.get_item(1)?,))
        })
        .method("add", "self, item: 'Base'", "", move |args| {
            own(args, "_items")?.call_method1(args.py(), "append", (args.get_item(1)?,))
        })
        .done();

    // Documents.
    Class::new(core, "DocumentTypes", "").set("FusionDesignDocumentType", 0).done();
    Class::new(core, "Document", "core.Base")
        .get("name", "str", |args| give(args.py(), "Untitled"))
        .get("isSaved", "bool", |args| give(args.py(), false))
        .get("isModified", "bool", |args| give(args.py(), with(|world| world.documents[at(args).0].writes > 0)))
        .get("attributes", "'Attributes'", |args| object(args.py(), "core.Attributes", at(args)))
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
    /// Changes the attributes of the document an object belongs to.
    fn mark<T>(args: Args<'_, '_>, work: impl FnOnce(&mut Attributes) -> T) -> PyResult<T> {
        with(|world| {
            let document = &mut world.documents[at(args).0];
            if document.read_only {
                return Err(no("the document is read-only"));
            }
            document.writes += 1;
            Ok(work(&mut document.attributes))
        })
    }
    fn attribute(args: Args<'_, '_>, key: (String, String)) -> PyResult<Py<PyAny>> {
        let made = object(args.py(), "core.Attribute", at(args))?;
        made.setattr(args.py(), "_key", key)?;
        Ok(made)
    }
    let key = move |args: Args<'_, '_>| own(args, "_key")?.extract::<(String, String)>(args.py());
    Class::new(core, "Attribute", "core.Base")
        .get("value", "str", move |args| {
            let key = key(args)?;
            give(args.py(), with(|world| world.documents[at(args).0].attributes[&key].clone()))
        })
        .method("deleteMe", "self", "", move |args| {
            let key = key(args)?;
            give(args.py(), mark(args, |all| all.remove(&key))?.is_some())
        })
        .done();
    Class::new(core, "Attributes", "core.Base")
        .method("add", "self, groupName: str, name: str, value: str", "", |args| {
            let key = (args.get_item(1)?.extract()?, args.get_item(2)?.extract()?);
            let value = args.get_item(3)?.extract()?;
            mark(args, |all| all.insert(key.clone(), value))?;
            attribute(args, key)
        })
        .method("itemByName", "self, groupName: str, name: str", "", |args| {
            let key = (args.get_item(1)?.extract()?, args.get_item(2)?.extract()?);
            match with(|world| world.documents[at(args).0].attributes.contains_key(&key)) {
                true => attribute(args, key),
                false => Ok(args.py().None()),
            }
        })
        .done();
    Class::new(core, "Products", "core.Base")
        .method("itemByProductType", "self, productType: str", "", |args| {
            match args.get_item(1)?.extract::<String>()?.as_str() {
                "DesignProductType" => match with(|world| world.design.as_ref().map(|d| d.clone_ref(args.py()))) {
                    Some(design) if at(args).0 == 0 => Ok(design),
                    _ => object(args.py(), "fusion.Design", at(args)),
                },
                "CAMProductType" if with(|world| world.documents[at(args).0].cam.is_some()) => {
                    object(args.py(), "cam.CAM", at(args))
                }
                _ => Err(no("object does not exist")),
            }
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
            let toolpaths = toolpaths(args)?;
            if with(|world| world.blind) {
                return Err(no("there is nothing to draw on"));
            }
            with(|world| {
                world.toolpaths.push(toolpaths);
                let features = world.active.map(|at| world.documents[at].features.clone());
                world.seen.push(features.unwrap_or_default());
                let shown = world.active.map(|at| shown(&world.documents[at].switches));
                world.shown.push(shown.unwrap_or_default());
            });
            std::fs::write(args.get_item(1)?.extract::<String>()?, b"\x89PNG fake")?;
            give(args.py(), true)
        })
        .property(
            "camera",
            "'Camera'",
            |args| {
                let made = object(args.py(), "core.Camera", (0, 0))?;
                made.setattr(args.py(), "_viewOrientation", with(|world| world.camera))?;
                Ok(made)
            },
            Some(|args: Args<'_, '_>| {
                let side = args.get_item(1)?.getattr("_viewOrientation")?.extract()?;
                with(|world| world.camera = side);
                Ok(args.py().None())
            }),
        )
        .done();
    Class::new(core, "Camera", "core.Base")
        .property("isSmoothTransition", "bool", |args| give(args.py(), true), Some(nothing))
        .property("isFitView", "bool", |args| give(args.py(), true), Some(nothing))
        .keeps("viewOrientation")
        .done();
    Class::new(core, "ViewOrientations", "").set("TopViewOrientation", 3).set("IsoTopRightViewOrientation", 7).done();
    Class::new(core, "ImportManager", "core.Base")
        .method("createFusionArchiveImportOptions", "self, filename: str -> str", "", |args| {
            args.get_item(1).map(Bound::unbind)
        })
        .method("importToNewDocument", "self, importOptions -> 'Document'", "", |args| {
            let file: String = args.get_item(1)?.extract()?;
            assert!(std::path::Path::new(&file).is_file());
            let opened = with(|world| {
                let opened = world.add();
                world.documents[opened].attributes = world.archives.get(&file).cloned().unwrap_or_default();
                opened
            });
            object(args.py(), "core.FusionDocument", (opened, 0))
        })
        .done();
    Class::new(core, "HttpRequest", "core.Base")
        .fixed("create", "url: str, method: int", "", |_| panic!("a script must not get here"))
        .done();

    // Everything is 1 apart here, or its surfaces are.
    Class::new(core, "MeasureManager", "core.Base")
        .method("measureMinimumDistance", "self, one: 'Base', two: 'Base' -> 'MeasureResults'", "", |args| {
            object(args.py(), "core.MeasureResults", (0, 0))
        })
        .done();
    let corner = |args: Args<'_, '_>| {
        args.py().import("adsk.core")?.getattr("Point3D")?.call_method1("create", (0.0, 0.0, 0.0)).map(Bound::unbind)
    };
    Class::new(core, "MeasureResults", "core.Base")
        .get("value", "float", |args| give(args.py(), 1.0))
        .get("positionOne", "'Point3D'", corner)
        .get("positionTwo", "'Point3D'", corner)
        .done();

    Class::new(core, "Application", "core.Base")
        .get("measureManager", "'MeasureManager'", |args| object(args.py(), "core.MeasureManager", (0, 0)))
        .fixed("get", " -> 'Application'", "", |args| object(args.py(), "core.Application", (0, 0)))
        .get("version", "str", |args| give(args.py(), "9.9.9"))
        .get("userInterface", "'UserInterface'", |args| object(args.py(), "core.UserInterface", (0, 0)))
        .get("activeViewport", "'Viewport'", |args| object(args.py(), "core.Viewport", viewport()))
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

const MANUFACTURE: &str = "CAMEnvironment";

/// Each workspace has a viewport of its own. This tells that of the Manufacture workspace from the other.
fn viewport() -> (usize, usize) {
    (usize::from(with(|world| world.workspace == MANUFACTURE)), 0)
}

/// The names of the operations whose toolpaths can be seen in a viewport: those that are selected, and
/// only in the one of the Manufacture workspace, while that is open.
fn toolpaths(args: Args<'_, '_>) -> PyResult<Vec<String>> {
    let (py, own) = (args.py(), at(args));
    let selected = with(|world| match own == (1, 0) && world.workspace == MANUFACTURE {
        true => world.selected.iter().map(|entity| entity.clone_ref(py)).collect(),
        false => Vec::new(),
    });
    let kind = py.import("adsk.cam")?.getattr("Operation")?;
    let mut out = Vec::new();
    for entity in &selected {
        if entity.bind(py).is_instance(&kind)? {
            out.push(entity.getattr(py, "name")?.extract(py)?);
        }
    }
    Ok(out)
}

fn workspace(py: Python<'_>, id: &str) -> PyResult<Py<PyAny>> {
    let made = object(py, "core.Workspace", (0, 0))?;
    made.setattr(py, "_id", id)?;
    Ok(made)
}

fn collected(py: Python<'_>, items: Vec<Py<PyAny>>) -> PyResult<Py<PyAny>> {
    let made = object(py, "core.ObjectCollection", (0, 0))?;
    made.setattr(py, "_items", PyList::new(py, items)?)?;
    Ok(made)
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
            let Document { features, cam, past, future, .. } = &mut world.documents[document];
            let (take, give) = if name == "UndoCommand" { (past, future) } else { (future, past) };
            let (other, made) = take.pop()?;
            give.push((std::mem::replace(features, other), std::mem::replace(cam, made)));
            Some(())
        });
        return moved.ok_or_else(|| no("the command is not enabled"));
    }
    let design = || with(|world| (world.documents[document].features.clone(), world.documents[document].cam.clone()));
    let (definition, before) = (with(|world| world.definitions.get(name).map(|found| found.clone_ref(py))), design());
    let definition = definition.ok_or_else(|| no("there is no such command"))?;
    let args = |command: Option<&Py<PyAny>>| {
        let args = py.import("types")?.getattr("SimpleNamespace")?.call0()?;
        args.setattr("command", command)?;
        args.setattr("executeFailed", false)?;
        args.setattr("executeFailedMessage", "")?;
        PyResult::Ok(args)
    };
    let switches = with(|world| world.documents[document].switches.clone());
    let command = with_event(py, "core.Command")?;
    fire(definition.getattr(py, "commandCreated")?.bind(py), &args(Some(&command))?)?;
    let args = args(None)?;
    fire(command.getattr(py, "execute")?.bind(py), &args)?;
    if args.getattr("executeFailed")?.is_truthy()? {
        let why: String = args.getattr("executeFailedMessage")?.extract()?;
        with(|world| {
            (world.documents[document].features, world.documents[document].cam) = before;
            world.documents[document].switches = switches;
            world.notes.push(why.clone());
        });
        return Err(no(&why));
    }
    if design() != before {
        with(|world| {
            world.documents[document].past.push(before);
            world.documents[document].future.clear();
        });
    }
    Ok(())
}

/// The design has a body called block, and one component, lid, with three bodies. A body stands for
/// `100 * lid + 10 * component + i`, with 0 for the lid where it is as in its own component.
const BODIES: [&[&str]; 2] = [&["block"], &["plate", "knob", "knob"]];

/// The bodies that show on the screen. While an occurrence is isolated, only what is in it does.
fn shown(switches: &Switches) -> Vec<&'static str> {
    let on = |what: &str| switches.get(what).copied().unwrap_or(true);
    let lit = |component: &str, i: usize| {
        let names = BODIES[i].iter().copied().filter(|name| on(&format!("{name} isLightBulbOn")));
        if on(&format!("{component} isBodiesFolderLightBulbOn")) { names.collect() } else { Vec::new() }
    };
    let isolated = switches.get("lid:1 isIsolated") == Some(&true);
    let mut out = if isolated { Vec::new() } else { lit("(Unsaved)", 0) };
    if on("lid:1 isLightBulbOn") {
        out.extend(lit("lid", 1));
    }
    out
}

/// What two bodies have in common, by the names they have in the assembly.
fn overlap(document: usize, bodies: [usize; 2]) -> PyResult<Option<f64>> {
    let [one, two] = bodies.map(|n| {
        let name = BODIES[n / 10 % 10][n % 10];
        if n < 100 { name.to_owned() } else { format!("lid:{}/{name}", n / 100) }
    });
    let is = |pair: &[&str; 2]| *pair == [one.as_str(), two.as_str()] || *pair == [two.as_str(), one.as_str()];
    match with(|world| world.documents[document].overlaps.iter().find(|(pair, _)| is(pair)).map(|found| found.1)) {
        Some(None) => Err(no("the interference cannot be computed")),
        found => Ok(found.flatten()),
    }
}

/// `design.analyzeInterference`. Of an occurrence it leaves out the bodies whose own light bulb is
/// off, but not a body it was given. What it finds are the bodies in their own components.
fn interference(args: Args<'_, '_>) -> PyResult<Py<PyAny>> {
    let (py, document) = (args.py(), at(args).0);
    let mut bodies = Vec::new();
    for given in args.get_item(1)?.getattr("_entities")?.getattr("_items")?.try_iter()? {
        let given = given?;
        let n = given.getattr("_at")?.extract::<(usize, usize)>()?.1;
        if given.get_type().name()? == "Occurrence" {
            let lit = |name: &str| {
                let switch = format!("{name} isLightBulbOn");
                with(|world| world.documents[document].switches.get(&switch).copied()).unwrap_or(true)
            };
            bodies.extend((0..BODIES[1].len()).filter(|i| lit(BODIES[1][*i])).map(|i| (n + 1) * 100 + 10 + i));
        } else {
            bodies.push(n);
        }
    }
    let mut found = Vec::new();
    for (i, one) in bodies.iter().enumerate() {
        for two in &bodies[i + 1..] {
            let Some(volume) = overlap(document, [*one, *two])? else { continue };
            let result = object(py, "fusion.InterferenceResult", (document, found.len()))?;
            for (name, n) in [("_one", one), ("_two", two)] {
                result.setattr(py, name, object(py, "fusion.BRepBody", (document, n % 100))?)?;
            }
            let common = object(py, "fusion.BRepBody", (document, 0))?;
            common.setattr(py, "_volume", volume)?;
            result.setattr(py, "_common", common)?;
            found.push(result);
        }
    }
    collected(py, found)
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
    fn switch<'py>(class: Class<'py>, name: &'static str) -> Class<'py> {
        let key = move |args: Args<'_, '_>| {
            let me = args.get_item(0)?.getattr("name")?.extract::<String>()?;
            PyResult::Ok((at(args).0, format!("{me} {name}")))
        };
        let get = move |args: Args<'_, '_>| {
            let (document, key) = key(args)?;
            give(
                args.py(),
                with(|world| world.documents[document].switches.get(&key).copied()).unwrap_or(name != "isIsolated"),
            )
        };
        let set = move |args: Args<'_, '_>| {
            let ((document, key), on) = (key(args)?, args.get_item(1)?.extract()?);
            with(|world| world.documents[document].switches.insert(key, on));
            Ok(args.py().None())
        };
        class.property(name, "bool", get, Some(set))
    }
    let body = Class::new(fusion, "BRepBody", "core.Base")
        .get("name", "str", |args| give(args.py(), BODIES[at(args).1 / 10 % 10][at(args).1 % 10]))
        .get("isSolid", "bool", |args| give(args.py(), true))
        .get("volume", "float", |args| args.get_item(0)?.getattr("_volume").map(Bound::unbind))
        .get("parentComponent", "'Component'", |args| {
            object(args.py(), "fusion.Component", (at(args).0, at(args).1 / 10 % 10))
        })
        .get("assemblyContext", "'Occurrence'", |args| match at(args) {
            (_, 0..100) => Ok(args.py().None()),
            (document, n) => object(args.py(), "fusion.Occurrence", (document, n / 100 - 1)),
        });
    switch(body, "isLightBulbOn").done();
    Class::new(fusion, "BRepBodies", "core.Base")
        .holds(
            |(_, place)| BODIES[place % 10].len(),
            |py, (document, place), i| object(py, "fusion.BRepBody", (document, place * 10 + i)),
        )
        .done();
    let occurrence = Class::new(fusion, "Occurrence", "core.Base")
        .get("name", "str", |args| give(args.py(), format!("lid:{}", at(args).1 + 1)))
        .get("fullPathName", "str", |args| give(args.py(), format!("lid:{}", at(args).1 + 1)))
        .get("component", "'Component'", |args| object(args.py(), "fusion.Component", (at(args).0, 1)))
        .get("assemblyContext", "'Occurrence'", |args| Ok(args.py().None()))
        .get("bRepBodies", "'BRepBodies'", |args| {
            object(args.py(), "fusion.BRepBodies", (at(args).0, (at(args).1 + 1) * 10 + 1))
        })
        .get("childOccurrences", "'OccurrenceList'", |args| {
            object(args.py(), "fusion.OccurrenceList", (at(args).0, 1))
        });
    switch(switch(occurrence, "isLightBulbOn"), "isIsolated").done();
    Class::new(fusion, "OccurrenceList", "core.Base")
        .holds(
            |(document, component)| {
                if component == 0 { 1 + with(|world| world.documents[document].more_lids) } else { 0 }
            },
            |py, (document, _), i| object(py, "fusion.Occurrence", (document, i)),
        )
        .done();
    let component = Class::new(fusion, "Component", "core.Base")
        .get("name", "str", |args| give(args.py(), ["(Unsaved)", "lid"][at(args).1]))
        .get("bRepBodies", "'BRepBodies'", |args| object(args.py(), "fusion.BRepBodies", at(args)))
        .get("occurrences", "'OccurrenceList'", |args| object(args.py(), "fusion.OccurrenceList", at(args)))
        .get("allOccurrences", "'OccurrenceList'", |args| object(args.py(), "fusion.OccurrenceList", at(args)));
    switch(switch(component, "isBodiesFolderLightBulbOn"), "isSketchFolderLightBulbOn")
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
            let file: String = args.get_item(1)?.getattr("filename")?.extract()?;
            std::fs::write(&file, "archive")?;
            with(|world| world.archives.insert(file, world.documents[at(args).0].attributes.clone()));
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
    let own = |args: Args<'_, '_>, name: &str| args.get_item(0)?.getattr(name).map(Bound::unbind);
    Class::new(fusion, "InterferenceInput", "core.Base").keeps("areCoincidentFacesIncluded").done();
    Class::new(fusion, "InterferenceResult", "core.Base")
        .get("entityOne", "'core.Base'", move |args| own(args, "_one"))
        .get("entityTwo", "'core.Base'", move |args| own(args, "_two"))
        .get("interferenceBody", "'BRepBody'", move |args| own(args, "_common"))
        .done();
    Class::new(fusion, "Design", "core.Base")
        .method(
            "createInterferenceInput",
            "self, entities: 'core.ObjectCollection' -> 'InterferenceInput'",
            "",
            |args| {
                let made = object(args.py(), "fusion.InterferenceInput", at(args))?;
                made.setattr(args.py(), "_entities", args.get_item(1)?)?;
                Ok(made)
            },
        )
        .method("analyzeInterference", "self, input: 'InterferenceInput' -> 'InterferenceResults'", "", interference)
        .get("designType", "int", |args| give(args.py(), 1))
        .get("rootComponent", "'Component'", |args| object(args.py(), "fusion.Component", at(args)))
        .get("exportManager", "'ExportManager'", |args| object(args.py(), "fusion.ExportManager", at(args)))
        .get("fusionUnitsManager", "'FusionUnitsManager'", |args| {
            object(args.py(), "fusion.FusionUnitsManager", at(args))
        })
        .get("allComponents", "'Components'", |args| object(args.py(), "fusion.Components", at(args)))
        .get("timeline", "'Sketches'", |args| object(args.py(), "fusion.Sketches", at(args)))
        .done();
    // SWIG adds this one afterwards, as a lambda.
    for name in ["Design", "Occurrence", "BRepBody"] {
        let cast = function(py, "<lambda>", "arg", "", move |args| {
            let given = args.get_item(0)?;
            let class = args.py().import("adsk.fusion")?.getattr(name)?;
            Ok(if given.is_instance(&class)? { given.unbind() } else { args.py().None() })
        });
        fusion.getattr(name).unwrap().setattr("cast", cast).unwrap();
    }
}

// --- manufacturing -----------------------------------------------------------------------------

/// The posts of Fusion's library: the name of each, who made it, and what it is for.
const POSTS: [(&str, &str, i32); 3] = [("FANUC", "Fanuc", 1), ("FANUC Turning", "Fanuc", 2), ("Grbl", "Grbl", 1)];

fn cam(cam: &Bound<'_, PyModule>) {
    /// Something of the manufacturing data an object belongs to.
    fn data<T>(args: Args<'_, '_>, work: impl FnOnce(&mut Cam) -> T) -> T {
        with(|world| work(world.documents[at(args).0].cam.as_mut().expect("the document has manufacturing data")))
    }
    fn operation<T>(args: Args<'_, '_>, work: impl FnOnce(&mut Operation) -> T) -> T {
        data(args, |cam| work(&mut cam.operations[at(args).1]))
    }
    fn operations(args: Args<'_, '_>, setup: Option<usize>) -> PyResult<Py<PyAny>> {
        let (py, document) = (args.py(), at(args).0);
        let found = data(args, |cam| cam.within(setup)).into_iter();
        collected(py, found.map(|i| object(py, "cam.Operation", (document, i))).collect::<PyResult<_>>()?)
    }
    Class::new(cam, "Setup", "core.Base")
        .get("name", "str", |args| give(args.py(), data(args, |cam| cam.setups[at(args).1].clone())))
        .get("allOperations", "'ObjectCollection'", |args| operations(args, Some(at(args).1)))
        .done();
    Class::new(cam, "Setups", "core.Base")
        .holds(
            |(document, _)| with(|world| world.documents[document].cam.as_ref().map_or(0, |cam| cam.setups.len())),
            |py, (document, _), i| object(py, "cam.Setup", (document, i)),
        )
        .done();
    Class::new(cam, "Operation", "core.Base")
        .property(
            "name",
            "str",
            |args| give(args.py(), operation(args, |own| own.name.clone())),
            Some(|args: Args<'_, '_>| {
                let name: String = args.get_item(1)?.extract()?;
                let name = data(args, |cam| free(&name, |name| cam.has(name), |n| format!("{name}{n}"), 1));
                operation(args, |own| own.name = name);
                Ok(args.py().None())
            }),
        )
        .get("parentSetup", "'Setup'", |args| {
            object(args.py(), "cam.Setup", (at(args).0, operation(args, |own| own.setup)))
        })
        .get("isSuppressed", "bool", |args| give(args.py(), operation(args, |own| own.suppressed)))
        .get("hasToolpath", "bool", |args| give(args.py(), operation(args, |own| own.toolpath.is_some())))
        .get("isToolpathValid", "bool", |args| give(args.py(), operation(args, |own| own.toolpath == Some(true))))
        .get("isGenerating", "bool", |args| give(args.py(), operation(args, |own| own.left > 0)))
        .get("operationState", "int", |args| {
            let state = |own: &mut Operation| own.toolpath.map_or(3, |valid| if valid { 0 } else { 1 });
            give(args.py(), operation(args, state))
        })
        .get("hasError", "bool", |args| give(args.py(), operation(args, |own| !own.error.is_empty())))
        .get("error", "str", |args| give(args.py(), operation(args, |own| own.error)))
        .done();

    // It says that it is done when the first of its operations is.
    Class::new(cam, "GenerateToolpathFuture", "core.Base")
        .get("isGenerationCompleted", "bool", |args| give(args.py(), operation(args, |own| own.left == 0)))
        .done();
    Class::new(cam, "MachiningTime", "core.Base")
        .get("machiningTime", "float", |args| give(args.py(), 90.04))
        .get("feedDistance", "float", |args| give(args.py(), 120.0))
        .get("rapidDistance", "float", |args| give(args.py(), 30.0))
        .get("toolChangeCount", "int", |args| give(args.py(), 1))
        .done();
    Class::new(cam, "CAM", "core.Base")
        .get("setups", "'Setups'", |args| object(args.py(), "cam.Setups", at(args)))
        .get("allOperations", "'ObjectCollection'", |args| operations(args, None))
        .get("ncPrograms", "'NCPrograms'", |args| object(args.py(), "cam.NCPrograms", at(args)))
        .method("generateToolpath", "self, operations: 'Base'", "", |args| {
            let mut places = Vec::new();
            for item in args.get_item(1)?.getattr("_items")?.try_iter()? {
                places.push(item?.getattr("_at")?.extract::<(usize, usize)>()?);
            }
            data(args, |cam| {
                for (_, i) in &places {
                    cam.operations[*i].left = cam.operations[*i].takes;
                }
            });
            object(args.py(), "cam.GenerateToolpathFuture", places[0])
        })
        .method("getMachiningTime", "self, operations, feedScale, rapidFeed, toolChangeTime", "", |args| {
            object(args.py(), "cam.MachiningTime", (0, 0))
        })
        .done();

    // Posting.
    Class::new(cam, "LibraryLocations", "").set("LocalLibraryLocation", 0).set("Fusion360LibraryLocation", 2).done();
    Class::new(cam, "PostCapabilities", "").set("Milling", 1).set("Turning", 2).done();
    let post = |args: Args<'_, '_>| POSTS[at(args).0];
    Class::new(cam, "PostConfiguration", "core.Base")
        .get("description", "str", move |args| give(args.py(), post(args).0))
        .get("vendor", "str", move |args| give(args.py(), post(args).1))
        .get("extension", "str", |args| give(args.py(), "nc"))
        .get("capability", "int", move |args| give(args.py(), post(args).2))
        .done();
    Class::new(cam, "PostConfigurationQuery", "core.Base")
        .method("execute", "self", "", |args| {
            let py = args.py();
            let found = (0..POSTS.len()).map(|i| object(py, "cam.PostConfiguration", (i, 0)));
            give(py, found.collect::<PyResult<Vec<_>>>()?)
        })
        .done();
    Class::new(cam, "PostLibrary", "core.Base")
        .method("createQuery", "self, location: int", "", |args| match args.get_item(1)?.extract()? {
            2 => object(args.py(), "cam.PostConfigurationQuery", (0, 0)),
            _ => Err(no("this account has no such library")),
        })
        .done();
    Class::new(cam, "CAMLibraryManager", "core.Base")
        .get("postLibrary", "'PostLibrary'", |args| object(args.py(), "cam.PostLibrary", (0, 0)))
        .done();
    Class::new(cam, "CAMManager", "core.Base")
        .fixed("get", " -> 'CAMManager'", "", |args| object(args.py(), "cam.CAMManager", (0, 0)))
        .get("libraryManager", "'CAMLibraryManager'", |args| object(args.py(), "cam.CAMLibraryManager", (0, 0)))
        .done();
    // A parameter and its value are of one class here.
    Class::new(cam, "CAMParameter", "core.Base").keeps("value").done();
    Class::new(cam, "CAMParameters", "core.Base")
        .method("itemByName", "self, name: str", "", |args| {
            args.get_item(0)?.getattr("_all")?.call_method1("get", (args.get_item(1)?,)).map(Bound::unbind)
        })
        .done();
    Class::new(cam, "NCProgramInput", "core.Base").keeps("displayName").keeps("operations").keeps("parameters").done();
    Class::new(cam, "NCProgramPostProcessOptions", "core.Base")
        .fixed("create", "", "", |args| object(args.py(), "cam.NCProgramPostProcessOptions", (0, 0)))
        .done();
    Class::new(cam, "NCPrograms", "core.Base")
        .holds(
            |(document, _)| with(|world| world.documents[document].cam.as_ref().map_or(0, |cam| cam.programs.len())),
            |py, (document, _), i| object(py, "cam.NCProgram", (document, i)),
        )
        .method("createInput", "self", "", |args| {
            let (py, all) = (args.py(), PyDict::new(args.py()));
            for name in ["name", "filename", "output_folder", "openInEditor"] {
                let parameter = object(py, "cam.CAMParameter", (0, 0))?;
                parameter.setattr(py, "_value", object(py, "cam.CAMParameter", (0, 0))?)?;
                all.set_item(format!("nc_program_{name}"), parameter)?;
            }
            let (parameters, input) =
                (object(py, "cam.CAMParameters", (0, 0))?, object(py, "cam.NCProgramInput", (0, 0))?);
            parameters.setattr(py, "_all", all)?;
            input.setattr(py, "_parameters", parameters)?;
            Ok(input)
        })
        .method("add", "self, input: 'NCProgramInput'", "", |args| {
            let (py, input) = (args.py(), args.get_item(1)?);
            let name: String = input.getattr("displayName")?.extract()?;
            let i = data(args, |cam| {
                cam.programs.push(name);
                cam.programs.len() - 1
            });
            let made = object(py, "cam.NCProgram", (at(args).0, i))?;
            made.setattr(py, "_input", input)?;
            Ok(made)
        })
        .done();
    Class::new(cam, "NCProgram", "core.Base")
        .get("name", "str", |args| give(args.py(), data(args, |cam| cam.programs[at(args).1].clone())))
        .keeps("postConfiguration")
        .method("postProcess", "self, options: 'NCProgramPostProcessOptions' -> bool", "", |args| {
            let (me, input) = (args.get_item(0)?, args.get_item(0)?.getattr("_input")?);
            let set = |name: &str| -> PyResult<String> {
                let found = input.getattr("parameters")?.call_method1("itemByName", (format!("nc_program_{name}"),))?;
                found.getattr("value")?.getattr("value")?.extract()
            };
            let mut lines =
                vec![format!("O{}", set("name")?), me.getattr("postConfiguration")?.getattr("description")?.extract()?];
            for setup in input.getattr("operations")?.try_iter()? {
                let setup = setup?.getattr("_at")?.extract::<(usize, usize)>()?.1;
                lines.extend(data(args, |cam| {
                    cam.within(Some(setup)).iter().map(|i| cam.operations[*i].name.clone()).collect::<Vec<_>>()
                }));
            }
            let file = std::path::Path::new(&set("output_folder")?).join(format!("{}.nc", set("filename")?));
            std::fs::write(file, lines.join("\n"))?;
            give(args.py(), true)
        })
        .done();
}
