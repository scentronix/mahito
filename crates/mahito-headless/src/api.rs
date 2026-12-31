//! The classes the headless host has, read from `api.txt`.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use mahito_script::{Class, Kind, Method, Prop};

pub struct Api {
    classes: Vec<Arc<Class>>,
    names: HashMap<(Kind, String), u32>,
}

/// The table, read once.
pub fn api() -> &'static Api {
    static API: OnceLock<Api> = OnceLock::new();
    API.get_or_init(|| Api::parse(include_str!("api.txt")))
}

impl Api {
    pub fn class(&self, id: u32) -> Option<&Arc<Class>> {
        self.classes.get(id as usize)
    }

    /// The class called `fusion.Sketch`, as its objects or as itself.
    pub fn find(&self, kind: Kind, name: &str) -> Option<u32> {
        self.names.get(&(kind, name.to_owned())).copied()
    }

    /// Every class, as its objects and as itself, and every enumeration.
    pub fn classes(&self) -> impl Iterator<Item = &Arc<Class>> {
        self.classes.iter().filter(|c| c.kind != Kind::Module)
    }

    fn add(&mut self, key: String, class: Class) {
        self.names.insert((class.kind, key), self.classes.len() as u32);
        self.classes.push(Arc::new(class));
    }

    fn parse(text: &str) -> Api {
        let mut api = Api { classes: Vec::new(), names: HashMap::new() };
        for name in ["core", "fusion"] {
            api.add(name.to_owned(), Class::new(Kind::Module, format!("adsk.{name}"), ""));
        }
        let mut lines = text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).peekable();
        while let Some(head) = lines.next() {
            let mut words = head.split_whitespace();
            let first = words.next().unwrap_or_default();
            if first == "enum" {
                let key = words.next().unwrap_or_default();
                let mut class = blank(Kind::Class, key);
                // Counted from 0, but for those that say their number.
                let told =
                    |name: &str| name.split_once('=').and_then(|(name, n)| Some((name.to_owned(), n.parse().ok()?)));
                class.consts =
                    words.enumerate().map(|(i, name)| told(name).unwrap_or((name.to_owned(), i as f64))).collect();
                api.add(key.to_owned(), class);
                continue;
            }
            let (mut own, mut statics) = (blank(Kind::Instance, first), blank(Kind::Class, first));
            if let Some(parent) = words.nth(1) {
                let known = |kind| ["core", "fusion"].iter().find_map(|m| api.find(kind, &format!("{m}.{parent}")));
                if let Some(parent) = known(Kind::Instance).and_then(|id| api.class(id)) {
                    own.lineage.extend(parent.lineage.iter().cloned());
                    own.props.extend(parent.props.iter().cloned());
                    own.methods.extend(parent.methods.iter().cloned());
                }
            }
            statics.lineage.clone_from(&own.lineage);
            statics.methods.push(Method { name: "cast".into(), params: vec!["arg".into()] });
            statics.methods.push(Method { name: "classType".into(), params: Vec::new() });
            while let Some(line) = lines.next_if(|l| l.starts_with(' ')) {
                for word in line.split_whitespace() {
                    let (is_static, word) = word.strip_prefix('!').map_or((false, word), |w| (true, w));
                    if let Some((name, params)) = word.strip_suffix(')').and_then(|w| w.split_once('(')) {
                        let params = params.split(',').filter(|p| !p.is_empty()).map(str::to_owned).collect();
                        let to = if is_static { &mut statics } else { &mut own };
                        to.methods.push(Method { name: name.to_owned(), params });
                    } else {
                        let name = word.trim_end_matches('=');
                        own.props.retain(|p| p.name != name);
                        own.props.push(Prop { name: name.to_owned(), readonly: name.len() == word.len() });
                    }
                }
            }
            api.add(first.to_owned(), own);
            api.add(first.to_owned(), statics);
        }
        api
    }
}

fn blank(kind: Kind, key: &str) -> Class {
    let (module, name) = key.split_once('.').unwrap_or(("core", key));
    Class::new(kind, format!("adsk.{module}"), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_inherit_and_enums_count() {
        let get = |kind, name| api().class(api().find(kind, name).unwrap()).unwrap().clone();
        let line = get(Kind::Instance, "fusion.SketchLine");
        assert_eq!(line.lineage, ["SketchLine", "SketchCurve", "SketchEntity", "Base"]);
        assert!(line.props.iter().any(|p| p.name == "isConstruction" && !p.readonly));
        assert!(line.methods.iter().any(|m| m.name == "deleteMe"));
        let point = get(Kind::Class, "core.Point3D");
        assert_eq!(point.methods.iter().find(|m| m.name == "create").unwrap().params, ["x", "y", "z"]);
        let ops = get(Kind::Class, "fusion.FeatureOperations");
        assert_eq!(ops.consts[3], ("NewBodyFeatureOperation".to_owned(), 3.0));
    }
}
