//! Hems: what they are made from, before and after they are added.

use mahito_model::sheet::{Hem, HemShape, Sheet};
use mahito_model::units::Kind;
use mahito_script::{Failure, Value};

use super::flanges::POSITIONS;
use super::{Of, number};
use crate::{Args, Got, Obj, State};

/// The class of the definition a hem has, and its number in `HemFeatureDefinitionTypes`.
pub(super) fn definition(hem: &Hem) -> (&'static str, f64) {
    match hem.shape {
        HemShape::Flat { .. } => ("fusion.FlatHemFeatureDefinition", 1.0),
        HemShape::Open { .. } => ("fusion.OpenHemFeatureDefinition", 2.0),
        HemShape::Rolled { .. } => ("fusion.RolledHemFeatureDefinition", 3.0),
        HemShape::Teardrop { .. } => ("fusion.TeardropHemFeatureDefinition", 4.0),
        HemShape::Rope { .. } => ("fusion.RopeHemFeatureDefinition", 5.0),
        HemShape::Double { .. } => ("fusion.DoubleHemFeatureDefinition", 6.0),
    }
}

impl State {
    pub(super) fn get_hem(&mut self, of: &Of, sheet: &Sheet, hem: &Hem, prop: &str) -> Got<Option<Value>> {
        Ok(Some(match prop {
            "hemEdge" => self.edge_there(of, &hem.edge),
            "isFlipped" => hem.flipped.into(),
            "bendPositionType" => number(&POSITIONS, &Some(hem.position)),
            _ => {
                // `gap` is the dimension with the role `HemGap`.
                let mut found = None;
                sheet.iter(&mut |role, _, q| {
                    if role.strip_prefix("Hem").is_some_and(|role| role.eq_ignore_ascii_case(prop)) {
                        found = Some(q);
                    }
                });
                match found {
                    Some(q) => self.told(of, q),
                    None => return Ok(None),
                }
            }
        }))
    }

    /// The methods of an input that say which hem it is to be.
    pub(super) fn set_hem(&mut self, handle: u32, name: &str, args: &Args) -> Got<Option<Value>> {
        let length = |i: usize| self.quantity(args, i, Kind::Length);
        let (shape, next) = match name {
            "setFlatHem" => (HemShape::Flat { length: length(1)? }, 2),
            "setOpenHem" => (HemShape::Open { length: length(1)?, gap: length(2)? }, 3),
            "setRolledHem" => (HemShape::Rolled { radius: length(1)?, angle: self.quantity(args, 2, Kind::Angle)? }, 3),
            "setTeardropHem" => (HemShape::Teardrop { radius: length(1)?, length: length(2)?, gap: length(3)? }, 4),
            "setRopeHem" => (HemShape::Rope { length: length(1)?, gap: length(2)?, radius: length(3)? }, 4),
            "setDoubleHem" => (HemShape::Double { gap: length(1)?, length: length(2)?, setback: length(3)? }, 4),
            _ => return Ok(None),
        };
        let flipped = args.flag(next, false);
        let position = super::flanges::position(args, next + 1)?;
        let edge = self.one_edge(args, 0, &self.sheet_home(&Of::Input(handle)))?;
        if let Some(Obj::SheetInput(input)) = self.objects.get_mut(handle as usize) {
            input.sheet = Some(Sheet::Hem(Hem { edge, shape, position, flipped }));
        }
        Ok(Some(true.into()))
    }
}

/// An input that nothing was said of yet.
pub(super) fn unsaid() -> Failure {
    Failure::new("MODEL_ERROR", "The HemFeatureInput has no hem yet.").hint(
        "Say which one: `input.setFlatHem(edge, length, isFlipped, bendPositionType)`, or another of its set methods.",
    )
}
