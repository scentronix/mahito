//! What bodies are made of, as far as their mass goes: a name and a density.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::doc::Document;

/// What a body is made of when nothing is said. A document does not write it down.
pub const STEEL: &str = "Steel";
/// In kg/m³. EN 1993-1-2: the unit mass of steel.
pub const STEEL_DENSITY: f64 = 7850.0;

/// The materials every document can take one from, with kg/m³. Where a source gives a range, it is the
/// value usual in it. A wood goes by the strength class that it is mostly sorted into.
pub const COMMON: [(&str, f64); 33] = [
    (STEEL, STEEL_DENSITY),
    ("Stainless steel 304", 7900.0), // EN 10088-1, 1.4301; Swiss Steel, data sheet 1.4301
    ("Stainless steel 316", 8000.0), // EN 10088-1, 1.4404; Swiss Steel, data sheet 1.4404
    ("Cast iron", 7200.0),           // EN 1561, EN-GJL-250
    ("Aluminium", 2700.0),           // EN 1991-1-1, table A.4: 27 kN/m³; NIST, X-ray mass coefficients, table 1: 2699
    ("Aluminium 7075", 2810.0),      // Aluminum Association, nominal densities of wrought alloys
    ("Copper", 8960.0),              // NIST, X-ray mass coefficients, table 1
    ("Brass", 8470.0),               // CuZn39Pb3, CW614N: data sheets of the makers of bars
    ("Bronze CuSn8", 8800.0),        // CW453K: data sheets of the makers of strips
    ("Titanium grade 5", 4430.0),    // Ti-6Al-4V: MIL-HDBK-5J, 0.160 lb/in³
    ("Magnesium AZ31", 1770.0),      // Engineering ToolBox, metals and alloys, densities: AZ31B
    ("Zamak 5", 6700.0),             // EN 1774, ZnAl4Cu1: data sheets of the makers of the alloy
    ("Lead", 11350.0),               // NIST, X-ray mass coefficients, table 1
    ("PLA", 1240.0),                 // Prusament PLA, technical data sheet, ISO 1183
    ("PETG", 1270.0),                // Prusament PETG V0, technical data sheet, ISO 1183
    ("ABS", 1050.0),                 // Induflex, table of technical plastics
    ("ASA", 1070.0),                 // BASF Luran S 797S, product information, ISO 1183
    ("TPU 95A", 1250.0),             // Prusament TPU 95A, technical data sheet, ISO 1183
    ("Polycarbonate", 1200.0),       // Makers' data sheets, unfilled, ISO 1183: 1200 to 1220
    ("Nylon PA6", 1140.0),           // Makers' data sheets, unfilled and dry, ISO 1183: 1130 to 1150
    ("Nylon PA12", 1010.0),          // Makers' data sheets, unfilled, ISO 1183
    ("POM", 1410.0),                 // Induflex, table of technical plastics: the copolymer
    ("Polyethylene HDPE", 950.0),    // Induflex, table of technical plastics: PE-HD 300 and 500
    ("Polypropylene", 905.0),        // Borealis HF136MO, a homopolymer, product data sheet, ISO 1183-1
    ("PEEK", 1310.0),                // Induflex, table of technical plastics
    ("PVC", 1440.0),                 // Röchling Trovidur PVC-U, sheets, technical data sheets, ISO 1183-1
    ("Acrylic", 1190.0),             // NIST, X-ray mass coefficients, table 2: polymethyl methacrylate
    ("Spruce", 420.0),               // EN 1991-1-1, table A.3: 4.2 kN/m³ for C24
    ("Oak", 640.0),                  // EN 1991-1-1, table A.3: 6.4 kN/m³ for D30
    ("Birch plywood", 700.0),        // EN 1991-1-1, table A.3: 7 kN/m³
    ("MDF", 800.0),                  // EN 1991-1-1, table A.3: 8 kN/m³
    ("Glass", 2500.0),               // EN 1991-1-1, table A.5: 25 kN/m³, in sheets
    ("Concrete", 2400.0),            // EN 1991-1-1, table A.1: 24 kN/m³, normal weight
];

/// The density a material of the list above has.
pub fn common(name: &str) -> Option<f64> {
    COMMON.iter().find(|(n, _)| *n == name).map(|(_, density)| *density)
}

/// One of a document's materials.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    pub name: String,
    /// In kg/m³. A document says it with its unit: `1240 kg/m^3`.
    #[serde(serialize_with = "with_unit", deserialize_with = "without_unit")]
    pub density: f64,
}

fn with_unit<S: Serializer>(density: &f64, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(&format!("{density} kg/m^3"))
}

fn without_unit<'de, D: Deserializer<'de>>(from: D) -> Result<f64, D::Error> {
    let text = String::deserialize(from)?;
    let value = |unit: &str| text.strip_suffix(unit)?.trim().parse::<f64>().ok();
    let density = value("kg/m^3").or_else(|| Some(value("g/cm^3")? * 1000.0));
    density.filter(|d| possible(*d)).ok_or_else(|| {
        serde::de::Error::custom(format!("'{text}' is no density. It is more than 0 and has a unit, as '1240 kg/m^3'"))
    })
}

/// Whether something can be this dense.
fn possible(density: f64) -> bool {
    density.is_finite() && density > 0.0
}

impl Document {
    /// What a body is made of.
    pub fn material_of(&self, body: &str) -> &str {
        self.made_of.get(body).map_or(STEEL, String::as_str)
    }

    /// What a new body in a component will be made of.
    pub fn material_in(&self, component: &str) -> &str {
        self.component(component).and_then(|c| c.material.as_deref()).unwrap_or(STEEL)
    }

    /// The density of one of the document's materials, in kg/m³.
    pub fn density(&self, material: &str) -> Option<f64> {
        let own = self.materials.iter().find(|m| m.name == material).map(|m| m.density);
        own.or_else(|| (material == STEEL).then_some(STEEL_DENSITY))
    }

    /// The document's materials. Steel is always the first.
    pub fn all_materials(&self) -> Vec<Material> {
        let steel = Material { name: STEEL.to_owned(), density: self.density(STEEL).unwrap_or(STEEL_DENSITY) };
        std::iter::once(steel).chain(self.materials.iter().filter(|m| m.name != STEEL).cloned()).collect()
    }

    /// Whether a body, or what comes next in a component, is made of it.
    pub fn is_used(&self, material: &str) -> bool {
        self.bodies.keys().any(|b| self.material_of(b) == material)
            || self.components.iter().any(|c| self.material_in(&c.id) == material)
    }

    /// Adds a material. The errors say what is wrong with it.
    pub fn add_material(&mut self, name: &str, density: f64) -> Result<(), String> {
        self.check_name(name)?;
        self.set_density(name, density)
    }

    pub fn set_density(&mut self, material: &str, density: f64) -> Result<(), String> {
        if !possible(density) {
            return Err(format!("A density of {density} kg/m³ is not possible: it has to be more than 0."));
        }
        match self.materials.iter_mut().find(|m| m.name == material) {
            Some(m) => m.density = density,
            None => self.materials.push(Material { name: material.to_owned(), density }),
        }
        self.drop_steel();
        Ok(())
    }

    /// Steel is there without being written down, unless somebody gave it another density.
    pub(crate) fn drop_steel(&mut self) {
        self.materials.retain(|m| m.name != STEEL || m.density != STEEL_DENSITY);
    }

    pub fn rename_material(&mut self, from: &str, to: &str) -> Result<(), String> {
        if from == to {
            return Ok(());
        }
        self.check_name(to)?;
        let given = self.components.iter_mut().filter_map(|c| c.material.as_mut()).chain(self.made_of.values_mut());
        for name in given.chain(self.materials.iter_mut().map(|m| &mut m.name)).filter(|name| *name == from) {
            to.clone_into(name);
        }
        Ok(())
    }

    fn check_name(&self, name: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("A material needs a name.".into());
        }
        match self.density(name) {
            Some(_) => Err(format!("There is a material '{name}' in the design already.")),
            None => Ok(()),
        }
    }

    /// Makes a body of one of the document's materials.
    pub fn make_of(&mut self, body: &str, material: &str) {
        if material == STEEL {
            self.made_of.remove(body);
        } else {
            self.made_of.insert(body.to_owned(), material.to_owned());
        }
    }

    /// Has what comes next in a component made of one of the document's materials.
    pub fn make_in(&mut self, component: &str, material: &str) {
        if let Some(c) = self.components.iter_mut().find(|c| c.id == component) {
            c.material = Some(material.to_owned()).filter(|m| m != STEEL);
        }
    }

    /// The first thing in a document that is made of a material it does not have.
    pub(crate) fn unknown_material(&self) -> Option<&String> {
        let given: BTreeMap<_, _> =
            self.components.iter().filter_map(|c| Some((&c.id, c.material.as_ref()?))).collect();
        self.made_of.iter().chain(given).map(|(_, material)| material).find(|name| self.density(name).is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::Units;

    #[test]
    fn the_list_has_every_name_once() {
        for (i, (name, density)) in COMMON.iter().enumerate() {
            assert!(COMMON[..i].iter().all(|(other, _)| other != name), "{name} is there twice");
            assert!((100.0..20_000.0).contains(density), "{name}: {density} is not in kg/m³");
        }
        // What a body weighed before there were materials, to the last bit.
        assert_eq!((STEEL_DENSITY / 1e6).to_bits(), 0.00785_f64.to_bits());
    }

    #[test]
    fn a_document_says_a_density_with_its_unit() {
        let mut doc = Document::new("it", Units::Millimetres);
        assert_eq!(doc.format(), 1);
        doc.add_material("Resin", 1180.5).unwrap();
        let text = doc.to_json();
        assert!(text.contains("\"mahito\": 5") && text.contains("\"density\": \"1180.5 kg/m^3\""), "{text}");
        assert_eq!(Document::from_json(&text).unwrap().density("Resin"), Some(1180.5));
        let read = |density: &str| Document::from_json(&text.replace("1180.5 kg/m^3", density));
        assert_eq!(read("1.25 g/cm^3").unwrap().density("Resin"), Some(1250.0));
        for wrong in ["1180", "0 kg/m^3", "-1 kg/m^3", "NaN kg/m^3", "kg/m^3"] {
            assert!(read(wrong).unwrap_err().contains("is no density"), "{wrong}");
        }
        doc.make_of("f1:0", "Resin");
        let lost = doc.to_json().replace("\"name\": \"Resin\"", "\"name\": \"Other\"");
        assert!(Document::from_json(&lost).unwrap_err().contains("'Resin'"));
    }

    #[test]
    fn steel_is_only_written_down_when_it_is_another() {
        let mut doc = Document::new("it", Units::Millimetres);
        doc.set_density(STEEL, 7800.0).unwrap();
        assert_eq!((doc.density(STEEL), doc.format()), (Some(7800.0), 5));
        doc.set_density(STEEL, STEEL_DENSITY).unwrap();
        assert_eq!((doc.density(STEEL), doc.format()), (Some(STEEL_DENSITY), 1));
    }
}
