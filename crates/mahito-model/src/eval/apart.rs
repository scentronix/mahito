//! Features that make a component of their own, for what they make to be in.

use super::*;
use crate::doc::Component;

impl Document {
    /// A component in another, that nothing places yet. Returns its id.
    pub fn new_component(&mut self, parent: &str) -> String {
        // In a document from `ma pull` the ids can be ahead of the numbers in the names.
        let (n, id) = loop {
            let n = self.count("Component");
            let id = format!("c{n}");
            if self.component(&id).is_none() {
                break (n, id);
            }
        };
        let name = self.free_component_name(&format!("Component{n}"), &id);
        // What comes in it will be of the same as in the component it is made in.
        let material = self.component(parent).and_then(|c| c.material.clone());
        self.components.push(Component { id: id.clone(), name, material, rule: None });
        id
    }
}

impl Model {
    /// Adds a feature in a new component, which it puts in the feature's `home`. Fusion makes two steps of it: the
    /// placement, which stays when the feature is deleted, and the feature. Returns the id of the feature.
    pub(super) fn add_apart(&mut self, home: &str, what: What) -> Result<String> {
        self.append(|doc| {
            let first = !doc.timeline.iter().any(|f| f.component == home && matches!(f.what, What::Occurrence(_)));
            let places = doc.new_component(home);
            let place = Occurrence {
                places: places.clone(),
                number: 1,
                transform: Frame::WORLD.matrix(),
                placed: None,
                grounded: first,
                pins: Vec::new(),
            };
            doc.append(home, What::Occurrence(place));
            Ok(doc.append(&places, what))
        })
    }
}
