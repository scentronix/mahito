//! Fusion as a program scripts work on: the engine's requests, made of Fusion's Python API.
//!
//! Three kinds of Python object ever reach a script: an object of an `adsk.*` class, such a class,
//! and an `adsk.*` module. Everything else crosses as plain data or not at all, so there is no way
//! from a script to Python itself.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use mahito_script::{Class, Failure, Host, Kind, Method, Object, Prop, Value};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple, PyType};
use serde_json::json;

use crate::reflect::{self, Reflector};

type Got<T = Value> = Result<T, Failure>;

pub struct Fusion {
    roots: Vec<(String, Py<PyAny>)>,
    modules: Vec<(String, Py<PyAny>)>,
    reflector: Reflector,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// What scripts hold: the object and its class.
    objects: Vec<(Py<PyAny>, u32)>,
    classes: Vec<Arc<Class>>,
    /// Classes by the address of what they were read from, which `kept` keeps from being reused.
    known: HashMap<(usize, Kind), u32>,
    kept: Vec<Py<PyAny>>,
}

impl Fusion {
    pub fn new(py: Python<'_>, roots: &Bound<'_, PyDict>, modules: &Bound<'_, PyDict>) -> PyResult<Fusion> {
        let pairs = |dict: &Bound<'_, PyDict>| {
            dict.iter().map(|(name, value)| Ok((name.extract()?, value.unbind()))).collect::<PyResult<Vec<_>>>()
        };
        Ok(Fusion {
            roots: pairs(roots)?,
            modules: pairs(modules)?,
            reflector: Reflector::new(py)?,
            state: Mutex::default(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn at<'py>(&self, py: Python<'py>, handle: u32) -> Got<Bound<'py, PyAny>> {
        let state = self.state();
        let found = state.objects.get(handle as usize).map(|(object, _)| object.bind(py).clone());
        found.ok_or_else(|| Failure::new("TYPE_ERROR", "There is no such object."))
    }

    /// Hands an object, a class or a module out.
    fn register(&self, object: &Bound<'_, PyAny>, kind: Kind) -> PyResult<Object> {
        let shape = if kind == Kind::Instance { object.get_type().into_any() } else { object.clone() };
        let key = (shape.as_ptr() as usize, kind);
        let known = self.state().known.get(&key).copied();
        let class = match known {
            Some(class) => class,
            None => {
                let read = self.reflector.read(&shape, kind)?;
                let mut state = self.state();
                state.classes.push(Arc::new(read));
                let class = state.classes.len() as u32 - 1;
                state.known.insert(key, class);
                state.kept.push(shape.unbind());
                class
            }
        };
        let mut state = self.state();
        state.objects.push((object.clone().unbind(), class));
        Ok(Object { handle: state.objects.len() as u32 - 1, class })
    }

    /// A value of Python's, as a script gets it.
    fn read_value(&self, value: &Bound<'_, PyAny>) -> PyResult<Value> {
        if value.is_none() {
            return Ok(Value::Null);
        }
        if let Ok(b) = value.cast::<PyBool>() {
            return Ok(Value::Bool(b.is_true()));
        }
        if value.is_instance_of::<PyFloat>() || value.is_instance_of::<PyInt>() {
            return value.extract().map(Value::Num);
        }
        if value.is_instance_of::<PyString>() {
            return value.extract().map(Value::Str);
        }
        if let Ok(class) = value.cast::<PyType>() {
            if reflect::is_api(class) {
                return self.register(value, Kind::Class).map(Value::Object);
            }
        } else if reflect::is_api(&value.get_type()) && !is_vector(value) {
            return self.register(value, Kind::Instance).map(Value::Object);
        }
        if let Ok(bytes) = value.cast::<PyBytes>() {
            return Ok(Value::Bytes(bytes.as_bytes().to_vec()));
        }
        if let Ok(dict) = value.cast::<PyDict>() {
            let pairs = dict.iter().map(|(key, item)| Ok((key.str()?.extract()?, self.read_value(&item)?)));
            return pairs.collect::<PyResult<_>>().map(Value::Map);
        }
        if value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>() || is_vector(value) {
            return value.try_iter()?.map(|item| self.read_value(&item?)).collect::<PyResult<_>>().map(Value::List);
        }
        let kind = value.get_type().getattr("__name__")?;
        Err(pyo3::exceptions::PyTypeError::new_err(format!("scripts cannot hold the {kind} it returned")))
    }

    /// A value of a script's, as Python gets it.
    fn make_value<'py>(&self, py: Python<'py>, value: Value) -> PyResult<Bound<'py, PyAny>> {
        Ok(match value {
            Value::Null => py.None().into_bound(py),
            Value::Bool(b) => PyBool::new(py, b).to_owned().into_any(),
            // Fusion takes no float for an int, but an int for a float: whole numbers cross as one.
            Value::Num(n) if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 => {
                PyInt::new(py, n as i64).into_any()
            }
            Value::Num(n) => PyFloat::new(py, n).into_any(),
            Value::Str(text) => PyString::new(py, &text).into_any(),
            Value::Bytes(bytes) => PyBytes::new(py, &bytes).into_any(),
            Value::List(list) => {
                let out = PyList::empty(py);
                for item in list {
                    out.append(self.make_value(py, item)?)?;
                }
                out.into_any()
            }
            Value::Map(map) => self.to_dict(py, map)?.into_any(),
            Value::Object(object) => {
                self.at(py, object.handle).map_err(|e| pyo3::exceptions::PyTypeError::new_err(e.message))?
            }
        })
    }

    fn to_dict<'py>(&self, py: Python<'py>, map: Vec<(String, Value)>) -> PyResult<Bound<'py, PyDict>> {
        let out = PyDict::new(py);
        for (key, item) in map {
            out.set_item(key, self.make_value(py, item)?)?;
        }
        Ok(out)
    }

    /// Does something with an object, and tells what Python raised as a script's error.
    fn with<T>(
        &self,
        handle: u32,
        what: &str,
        params: &[String],
        work: impl FnOnce(Python<'_>, Bound<'_, PyAny>) -> PyResult<T>,
    ) -> Got<T> {
        Python::attach(|py| work(py, self.at(py, handle)?).map_err(|e| raised(py, &e, what, params)))
    }
}

/// An exception as the error a script catches. `RuntimeError` is how Fusion says no; the others
/// mean that a call did not fit.
fn raised(py: Python<'_>, error: &PyErr, what: &str, params: &[String]) -> Failure {
    let kind = error.get_type(py).getattr("__name__").and_then(|n| n.extract::<String>()).unwrap_or_default();
    let text = error.value(py).str().and_then(|t| t.extract::<String>()).unwrap_or_else(|_| kind.clone());
    let misfit = ["TypeError", "ValueError", "OverflowError", "NotImplementedError"].contains(&kind.as_str());
    let failure = Failure::new(if misfit { "TYPE_ERROR" } else { "FUSION_ERROR" }, format!("{what}: {text}"));
    let failure = failure.member(what);
    if misfit && !params.is_empty() { failure.hint(format!("It takes ({}).", params.join(", "))) } else { failure }
}

/// Whether a value is one of the plain sequences Fusion returns where it has no collection class,
/// such as `allJoints`. They have a length and an index and nothing else of the API's, so scripts
/// get them as arrays.
fn is_vector(value: &Bound<'_, PyAny>) -> bool {
    let class = value.get_type();
    let has = |name: &str| class.hasattr(name).unwrap_or(false);
    reflect::is_api(&class) && !has("classType") && has("__len__") && has("__getitem__")
}

impl Host for Fusion {
    fn name(&self) -> &'static str {
        "Fusion"
    }

    fn namespaces(&self) -> Vec<(String, Object)> {
        Python::attach(|py| {
            let modules = self.modules.iter();
            modules
                .filter_map(|(name, m)| Some((name.clone(), self.register(m.bind(py), Kind::Module).ok()?)))
                .collect()
        })
    }

    fn roots(&self) -> Got<Vec<(String, Value)>> {
        Python::attach(|py| {
            let roots = self.roots.iter();
            roots
                .map(|(name, root)| Ok((name.clone(), self.read_value(root.bind(py))?)))
                .collect::<PyResult<_>>()
                .map_err(|e| raised(py, &e, "Fusion", &[]))
        })
    }

    fn class(&self, class: u32) -> Option<Arc<Class>> {
        self.state().classes.get(class as usize).cloned()
    }

    fn class_of(&self, handle: u32) -> Option<u32> {
        self.state().objects.get(handle as usize).map(|(_, class)| *class)
    }

    fn objects(&self) -> usize {
        self.state().objects.len()
    }

    fn get(&self, handle: u32, class: &Class, prop: &Prop) -> Got {
        let what = format!("{}.{}", class.qualified(), prop.name);
        self.with(handle, &what, &[], |_, object| self.read_value(&object.getattr(prop.name.as_str())?))
    }

    fn set(&self, handle: u32, class: &Class, prop: &Prop, value: Value) -> Got<()> {
        let what = format!("{}.{}", class.qualified(), prop.name);
        self.with(handle, &what, &[], |py, object| object.setattr(prop.name.as_str(), self.make_value(py, value)?))
    }

    fn call(&self, handle: u32, class: &Class, method: &Method, args: Vec<Value>, named: Vec<(String, Value)>) -> Got {
        let what = format!("{}.{}", class.qualified(), method.name);
        self.with(handle, &what, &method.params, |py, object| {
            let args = args.into_iter().map(|arg| self.make_value(py, arg)).collect::<PyResult<Vec<_>>>()?;
            let named = if named.is_empty() { None } else { Some(self.to_dict(py, named)?) };
            let result = object.getattr(method.name.as_str())?.call(PyTuple::new(py, args)?, named.as_ref())?;
            self.read_value(&result)
        })
    }

    fn member(&self, handle: u32, name: &str) -> Got<Option<Object>> {
        if !reflect::is_public(name) {
            return Ok(None);
        }
        self.with(handle, name, &[], |_, module| {
            let class = module.getattr(name).ok().and_then(|found| found.cast_into::<PyType>().ok());
            class.filter(reflect::is_api).map(|class| self.register(class.as_any(), Kind::Class)).transpose()
        })
    }

    /// Fusion makes a new Python object each time it is asked for one, and compares them by what
    /// they stand for.
    fn same(&self, a: u32, b: u32) -> bool {
        Python::attach(|py| matches!((self.at(py, a), self.at(py, b)), (Ok(a), Ok(b)) if a.eq(&b).unwrap_or(false)))
    }

    fn describe(&self, target: &str, limit: usize) -> Got {
        Python::attach(|py| {
            let modules: Vec<_> = self.modules.iter().map(|(name, m)| (name.as_str(), m.bind(py).clone())).collect();
            let found =
                self.reflector.describe(&modules, target, limit).map_err(|e| raised(py, &e, "describe", &[]))?;
            if found == json!({ "count": 0, "matches": [] }) {
                let message = format!("Nothing in Fusion's API is named like '{target}'.");
                return Err(Failure::new("NO_MEMBER", message).hint("Try a shorter word."));
            }
            Ok(Value::from(&found))
        })
    }

    fn missing(&self, class: &Class) -> String {
        format!("`ma fusion describe {}` lists what there is.", class.name)
    }

    fn service(&self, name: &str, _: &[Value]) -> Got {
        match name {
            // A picture is of what is on the screen, and the script sees to that.
            "show" => Ok(false.into()),
            // Fusion has this for sketches, as a preview that programs are not to use.
            "dxf" => Ok(false.into()),
            // It tells how long a thread is, but not where it is.
            "threads" => Ok(Value::Null),
            // Lets Fusion's own work go on, which waits for its event loop to turn.
            "pump" => Python::attach(|py| {
                let turned = py.import("adsk").and_then(|adsk| adsk.call_method0("doEvents"));
                turned.map_err(|e| raised(py, &e, "adsk.doEvents", &[]))?;
                py.detach(|| std::thread::sleep(Duration::from_millis(2)));
                Ok(Value::Null)
            }),
            _ => Err(Failure::new("INTERNAL", format!("Fusion has no service '{name}'."))),
        }
    }
}
