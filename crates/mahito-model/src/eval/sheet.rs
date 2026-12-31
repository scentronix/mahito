//! Sheet metal. What Fusion makes of each feature was measured; see `docs/design.md`.

use mahito_kernel::{V3, prism};

use super::*;
use crate::sheet::{Base, Length, Rule, Sheet, Side};
use bends::NEAR;

mod bends;
mod contour;
mod edge_flange;
mod flat;
mod hem;
mod unfold;

pub use flat::{BendLine, FlatPattern};
pub(crate) use unfold::Unrolled;
pub use unfold::bends;

impl Work<'_> {
    pub(super) fn sheet(&mut self, s: &mut Sheet) -> Result<()> {
        let made = match s {
            Sheet::Base(b) => self.base(b),
            Sheet::Edge(f) => self.edge_flange(f),
            Sheet::Contour(c) => self.contour(c),
            Sheet::Hem(h) => self.hem(h),
            Sheet::Unfold(u) => self.unfold(u),
            Sheet::Refold(r) => self.refold(r),
        };
        made.map_err(|e| if e.code == "NEEDS_FUSION" { e.way(Way::OtherSheet) } else { e })
    }

    /// The sheet metal rule this feature goes by.
    fn rule(&self) -> Result<Rule> {
        let rule = self.model.doc.rule(&self.component).cloned();
        rule.ok_or_else(|| ModelError::model("The component has no sheet metal rule that says how thick a sheet is."))
    }

    fn measure(&self, rule: &Rule, of: Length) -> f64 {
        self.model.values.get(&rule.key(of)).map_or(0.0, |(v, _)| *v)
    }

    /// The radius inside its bends: the rule's, or one of its own.
    fn bend_radius(&self, rule: &Rule, own: Option<&Quantity>) -> Result<f64> {
        let r = own.map_or_else(|| self.measure(rule, Length::Radius), |r| self.value(r));
        if r < NEAR { Err(ModelError::model("The radius of a bend has to be above zero.")) } else { Ok(r) }
    }

    fn base(&mut self, b: &mut Base) -> Result<()> {
        let rule = self.rule()?;
        let (from, to) = b.side.of(self.measure(&rule, Length::Thickness));
        let (plane, profiles) = self.profiles(&mut b.profiles)?;
        if self.model.meant(&b.profiles)?.iter().any(|(found, _)| found.iter().any(Found::is_free)) {
            return Err(ModelError::needs_fusion("A base flange from a profile with an ellipse or a spline round it"));
        }
        let [profile] = <[_; 1]>::try_from(profiles)
            .map_err(|_| ModelError::needs_fusion("One base flange from profiles that do not touch each other"))?;
        let profile = self.owned(profile, true);
        let settled = |up| Ways::Settled(self.settled(&b.profiles, &plane, &profile, up, "start"));
        let sheet = if b.side == Side::Two {
            // Down from the sketch, as an extrusion.
            let ends = self.ends([1, 1], settled(false), plane.y);
            let (behind, profile) = backwards(&plane, &profile);
            prism(&mut self.model.registry, &behind, &profile, 0.0, to - from, 0.0, &ends)?
        } else {
            let ends = self.ends([-1, 1], if b.side == Side::One { settled(true) } else { Ways::RANKS }, plane.y);
            prism(&mut self.model.registry, &plane, &profile, from, to, 0.0, &ends)?
        };
        self.operate(&Arc::new(sheet), Operation::New, None).map(|_| ())
    }
}
