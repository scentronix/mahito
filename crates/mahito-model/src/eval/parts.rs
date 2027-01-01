//! Patterns of components: each copy is one more placement of the same one. It is no feature of its own, but goes
//! by the pattern, what it is a copy of and its place there: `f4:f2:1,0`.

use super::*;

impl Model {
    /// The copies that a pattern has placed, in the order it placed them: at each place one of every original.
    pub fn copied_parts(&self, pattern: &Feature) -> Vec<String> {
        let sources = pattern.what.repeated_parts();
        let Some(step) = self.now().filter(|_| !sources.is_empty()) else { return Vec::new() };
        let mut out: Vec<(usize, usize, &String)> = Vec::new();
        for (nth, source) in sources.iter().enumerate() {
            let own = |id: &&String| made_by(&pattern.id, id) && id.split(':').nth(1) == Some(source);
            let mut own: Vec<_> = step.places.keys().filter(own).collect();
            own.sort_by_key(|id| self.doc.numbers.get(*id));
            out.extend(own.into_iter().enumerate().map(|(place, id)| (place, nth, id)));
        }
        out.sort();
        out.into_iter().map(|(_, _, id)| id.clone()).collect()
    }

    /// Whether it is an occurrence, or a copy that is there now.
    pub fn has_occurrence(&self, id: &str) -> bool {
        let here = || self.now().is_some_and(|step| step.places.contains_key(id));
        self.doc.occurrence(id).is_some() && (self.doc.feature(id).is_some() || here())
    }
}

impl Work<'_> {
    pub(super) fn copy_parts(&mut self, ids: &[String], moves: &[Frame]) -> Result<()> {
        let mut originals = Vec::new();
        for id in ids {
            let place = *self.step.places.get(id).ok_or_else(|| self.nothing_to_repeat(id))?;
            let Some(What::Occurrence(o)) = self.model.doc.feature(id).map(|f| &f.what) else {
                return Err(ModelError::model("Only an occurrence can be repeated as one."));
            };
            if o.placed.is_some() {
                let name = self.model.doc.occurrence_name(id).unwrap_or_default();
                return Err(ModelError::needs_fusion(&format!(
                    "Repeating {name}, which was moved after it was placed,"
                )));
            }
            originals.push((id, place, o.places.clone()));
        }
        // Fusion numbers them place by place, and at each in the order they were picked in.
        for (nth, (by, [i, j])) in moves.iter().zip(&self.places).enumerate() {
            if self.left_out.contains(&nth) {
                continue;
            }
            for (id, place, component) in &originals {
                let copy = format!("{}:{id}:{i},{j}", self.feature);
                self.step.places.insert(copy.clone(), by.then(place));
                // One that goes and comes back has the number it had.
                if !self.model.doc.numbers.contains_key(&copy) {
                    let number = self.model.doc.next_number(component);
                    self.model.doc.numbers.insert(copy, number);
                }
            }
        }
        Ok(())
    }
}
