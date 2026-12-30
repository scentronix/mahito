//! What a program has to offer for scripts to work on it: objects of named classes, with
//! properties to read and write and methods to call.
//!
//! Mahito has two such programs, its own modeller and Fusion. The engine checks what a script
//! may do before it asks a host for anything, so a host only has to do as it is told.

use std::sync::Arc;

use serde_json::{Value as Json, json};

use crate::policy;

/// A value on its way between a script and a host.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Bytes(Vec<u8>),
    List(Vec<Value>),
    Map(Vec<(String, Value)>),
    Object(Object),
}

/// An object of the host's: which one, and its class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Object {
    pub handle: u32,
    pub class: u32,
}

impl From<&Json> for Value {
    fn from(json: &Json) -> Value {
        match json {
            Json::Null => Value::Null,
            Json::Bool(b) => Value::Bool(*b),
            Json::Number(n) => Value::Num(n.as_f64().unwrap_or(f64::NAN)),
            Json::String(s) => Value::Str(s.clone()),
            Json::Array(list) => Value::List(list.iter().map(Value::from).collect()),
            Json::Object(map) => Value::Map(map.iter().map(|(k, v)| (k.clone(), v.into())).collect()),
        }
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Value {
        Value::Str(text.to_owned())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Value {
        Value::Str(text)
    }
}

impl From<f64> for Value {
    fn from(n: f64) -> Value {
        Value::Num(n)
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Bool(b)
    }
}

/// Why something a script asked for did not happen.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
    /// The member involved: `adsk.fusion.Sketches.add`.
    pub member: Option<String>,
    /// The capability that would have allowed it.
    pub capability: Option<&'static str>,
    pub hint: Option<String>,
}

impl Failure {
    pub fn new(code: &'static str, message: impl Into<String>) -> Failure {
        Failure { code, message: message.into(), member: None, capability: None, hint: None }
    }

    pub fn member(mut self, member: impl Into<String>) -> Failure {
        self.member = Some(member.into());
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Failure {
        self.hint = Some(hint.into());
        self
    }

    pub fn to_json(&self) -> Json {
        let mut out = json!({ "code": self.code, "message": self.message });
        for (key, value) in
            [("member", self.member.as_deref()), ("capability", self.capability), ("hint", self.hint.as_deref())]
        {
            if let Some(value) = value {
                out[key] = json!(value);
            }
        }
        out
    }
}

/// What an object in a script stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Instance,
    /// A class itself: its static methods and constants.
    Class,
    /// A module, such as `adsk.fusion`: its classes, looked up by name.
    Module,
}

#[derive(Clone, Debug)]
pub struct Prop {
    pub name: String,
    pub readonly: bool,
}

#[derive(Clone, Debug)]
pub struct Method {
    pub name: String,
    pub params: Vec<String>,
}

/// The shape of a class.
#[derive(Clone, Debug)]
pub struct Class {
    pub kind: Kind,
    /// `adsk.fusion`.
    pub module: String,
    /// `Sketch`; empty for a module.
    pub name: String,
    pub props: Vec<Prop>,
    pub methods: Vec<Method>,
    pub consts: Vec<(String, f64)>,
    pub is_event: bool,
    /// The class and what it inherits from, nearest first. A rule about `Document` has to hold
    /// for `FusionDocument`, which is what scripts actually get.
    pub lineage: Vec<String>,
}

impl Class {
    pub fn new(kind: Kind, module: impl Into<String>, name: impl Into<String>) -> Class {
        let name = name.into();
        Class {
            kind,
            module: module.into(),
            lineage: if name.is_empty() { Vec::new() } else { vec![name.clone()] },
            name,
            props: Vec::new(),
            methods: Vec::new(),
            consts: Vec::new(),
            is_event: false,
        }
    }

    pub fn qualified(&self) -> String {
        if self.name.is_empty() { self.module.clone() } else { format!("{}.{}", self.module, self.name) }
    }

    fn has_method(&self, name: &str) -> bool {
        self.kind == Kind::Instance && self.methods.iter().any(|m| m.name == name)
    }

    pub fn is_collection(&self) -> bool {
        self.has_method("item") && self.props.iter().any(|p| p.name == "count")
    }

    /// What the prelude builds a prototype from. Members are known by their position.
    pub(crate) fn to_json(&self) -> Json {
        json!({
            "name": self.qualified(),
            "module": self.kind == Kind::Module,
            "props": self.props.iter().map(|p| &p.name).collect::<Vec<_>>(),
            "methods": self.methods.iter().map(|m| &m.name).collect::<Vec<_>>(),
            "consts": self.consts.iter().map(|(name, value)| json!([name, value])).collect::<Vec<_>>(),
            "collection": self.is_collection(),
            "byName": self.has_method("itemByName"),
        })
    }

    /// What `ma.describe(object)` answers.
    pub fn members(&self) -> Json {
        json!({
            "type": self.qualified(),
            "properties": self.props.iter()
                .map(|p| if p.readonly { format!("{} (read-only)", p.name) } else { p.name.clone() })
                .collect::<Vec<_>>(),
            "methods": self.methods.iter()
                .map(|m| format!("{}({})", m.name, m.params.join(", ")))
                .collect::<Vec<_>>(),
            "constants": self.consts.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>(),
        })
    }
}

impl Method {
    /// Whether the argument in this position is a file path.
    pub(crate) fn takes_path(&self, index: usize) -> bool {
        self.params.get(index).is_some_and(|name| policy::is_path_name(name))
    }
}

type Got = Result<Value, Failure>;

/// A program scripts work on.
pub trait Host: Send + Sync {
    /// The program's name, as error messages use it.
    fn name(&self) -> &'static str;

    /// The modules under the script's `adsk`, by name.
    fn namespaces(&self) -> Vec<(String, Object)>;

    /// The names a script starts from (`design`, `root`, ...) and what they stand for.
    fn roots(&self) -> Result<Vec<(String, Value)>, Failure>;

    fn class(&self, class: u32) -> Option<Arc<Class>>;
    /// The class of an object the host handed out.
    fn class_of(&self, handle: u32) -> Option<u32>;
    /// How many objects it has handed out.
    fn objects(&self) -> usize;

    fn get(&self, handle: u32, class: &Class, prop: &Prop) -> Got;
    fn set(&self, handle: u32, class: &Class, prop: &Prop, value: Value) -> Result<(), Failure>;
    fn call(&self, handle: u32, class: &Class, method: &Method, args: Vec<Value>, named: Vec<(String, Value)>) -> Got;
    /// A class of a module, by name.
    fn member(&self, handle: u32, name: &str) -> Result<Option<Object>, Failure>;
    /// Whether two objects are the same thing.
    fn same(&self, a: u32, b: u32) -> bool;

    /// Looks something up in the API's documentation.
    fn describe(&self, target: &str, limit: usize) -> Got;

    /// What to tell someone who asked for a member the class does not have.
    fn missing(&self, class: &Class) -> String;

    /// Something only Mahito's own built-in scripts may ask for.
    fn service(&self, name: &str, args: &[Value]) -> Got {
        let _ = args;
        Err(Failure::new("INTERNAL", format!("{} has no service '{name}'.", self.name())))
    }
}
